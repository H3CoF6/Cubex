//! Sandboxed pure-computation Lua 5.4 runtime (mlua, vendored).
//!
//! Lua has no host I/O except the workspace `fs` table, no process, network,
//! environment, native modules or debug access. Each call creates a fresh Lua
//! state, so edits to workspace modules take effect on the next run.
use super::workspace::Sandbox;
use mlua::{
    Error, HookTriggers, Lua, LuaOptions, LuaSerdeExt, MultiValue, StdLib, Value as LuaValue,
    VmState,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const TIMEOUT_MARKER: &str = "__cubex_timeout__";
const CANCEL_MARKER: &str = "__cubex_cancel__";
const ERROR_LIMIT: usize = 2000;

#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    truncated: bool,
}

fn push_output(output: &Rc<RefCell<Output>>, text: &str, limit: usize) {
    let mut out = output.borrow_mut();
    let remaining = limit.saturating_sub(out.bytes.len());
    if text.len() > remaining {
        out.bytes.extend_from_slice(&text.as_bytes()[..remaining]);
        out.truncated = true;
    } else {
        out.bytes.extend_from_slice(text.as_bytes());
    }
}

fn lua_string(value: LuaValue) -> mlua::Result<String> {
    match value {
        LuaValue::String(text) => Ok(String::from_utf8_lossy(&text.as_bytes()).into_owned()),
        other => Err(Error::RuntimeError(format!(
            "expected string, got {}",
            other.type_name()
        ))),
    }
}

fn lua_bytes(value: LuaValue) -> mlua::Result<Vec<u8>> {
    match value {
        LuaValue::String(text) => Ok(text.as_bytes().to_vec()),
        other => Err(Error::RuntimeError(format!(
            "expected string, got {}",
            other.type_name()
        ))),
    }
}

fn host_error(message: String) -> Error {
    Error::RuntimeError(message)
}

fn classify(error: &Error) -> (&'static str, String) {
    match error {
        Error::SyntaxError { message, .. } => ("syntax_error", message.clone()),
        Error::MemoryError(message) => ("memory_limit", message.clone()),
        Error::RuntimeError(message) => {
            if message.contains(TIMEOUT_MARKER) {
                ("timeout", "execution time limit exceeded".into())
            } else if message.contains(CANCEL_MARKER) {
                ("cancelled", "execution cancelled".into())
            } else {
                ("runtime_error", message.clone())
            }
        }
        Error::CallbackError { cause, .. } => classify(cause),
        Error::ExternalError(cause) => ("runtime_error", cause.to_string()),
        other => ("runtime_error", other.to_string()),
    }
}

fn trim_message(text: &str) -> String {
    let clean: String = text.chars().take(ERROR_LIMIT).collect();
    clean
}

fn find_location(message: &str, rel: &str) -> (Option<String>, Option<u64>) {
    let normalized = rel.replace('\\', "/");
    if let Some(position) = message.find(&normalized) {
        let rest = &message[position + normalized.len()..];
        if let Some(rest) = rest.strip_prefix(':') {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(line) = digits.parse::<u64>() {
                return (Some(normalized), Some(line));
            }
        }
    }
    // Fall back to any `name.lua:<line>:` occurrence in the message.
    let text = message;
    for (index, _) in text.match_indices(".lua:") {
        let start = text[..index + 5]
            .rfind(|c: char| c.is_whitespace() || c == '(' || c == '\'')
            .map_or(0, |i| i + 1);
        let name = &text[start..index + 4];
        let rest = &text[index + 5..];
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(line) = digits.parse::<u64>() {
            return (Some(name.replace('\\', "/")), Some(line));
        }
    }
    (Some(normalized), None)
}

/// Run one Lua script or expression and return a bounded receipt.
pub fn run_lua(
    sandbox: &Sandbox,
    source: &str,
    rel: &str,
    args: Option<&[String]>,
    cancel: Option<Arc<AtomicBool>>,
) -> Value {
    let limits = sandbox.limits;
    let start = Instant::now();
    let deadline = start + Duration::from_millis(limits.time_ms);
    let output = Rc::new(RefCell::new(Output::default()));
    let cancelled = |flag: &Option<Arc<AtomicBool>>| {
        flag.as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    };
    if cancelled(&cancel) {
        return json!({
            "error": "execution cancelled",
            "kind": "cancelled",
            "file": rel,
            "elapsed_seconds": elapsed(start),
        });
    }
    if start >= deadline {
        return json!({
            "error": "execution time limit exceeded",
            "kind": "timeout",
            "file": rel,
            "elapsed_seconds": elapsed(start),
        });
    }
    let libs = StdLib::MATH | StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::COROUTINE;
    let lua = match Lua::new_with(libs, LuaOptions::default()) {
        Ok(lua) => lua,
        Err(error) => {
            return json!({"error": trim_message(&error.to_string()), "kind": "runtime_error", "file": rel});
        }
    };
    if let Err(error) = lua.set_memory_limit(limits.memory_bytes) {
        return json!({"error": format!("memory limit unavailable: {error}"), "kind": "runtime_error", "file": rel});
    }
    // Remove file/process-capable base helpers.
    let globals = lua.globals();
    for name in [
        "dofile", "loadfile", "os", "io", "package", "debug", "require",
    ] {
        let _ = globals.set(name, LuaValue::Nil);
    }
    // Hooks for time limit and cancellation.
    let hook_cancel = cancel.clone();
    let hook_result = lua.set_hook(
        HookTriggers::new().every_nth_instruction(2_000),
        move |_lua, _debug| {
            if cancelled(&hook_cancel) {
                return Err(Error::RuntimeError(CANCEL_MARKER.into()));
            }
            if Instant::now() >= deadline {
                return Err(Error::RuntimeError(TIMEOUT_MARKER.into()));
            }
            Ok(VmState::Continue)
        },
    );
    if let Err(error) = hook_result {
        return json!({"error": trim_message(&error.to_string()), "kind": "runtime_error", "file": rel});
    }

    if let Err(error) = install_api(&lua, sandbox, &output) {
        return json!({"error": trim_message(&error.to_string()), "kind": "runtime_error", "file": rel});
    }

    if let Some(args) = args {
        let table = match lua.create_table() {
            Ok(table) => table,
            Err(error) => {
                return json!({"error": trim_message(&error.to_string()), "kind": "runtime_error", "file": rel});
            }
        };
        for (index, arg) in args.iter().enumerate() {
            if let Err(error) = table.set(index + 1, arg.as_str()) {
                return json!({"error": trim_message(&error.to_string()), "kind": "runtime_error", "file": rel});
            }
        }
        let _ = globals.set("arg", table);
    }

    let chunk_name = format!("@{rel}");
    let chunk = match lua.load(source).set_name(&chunk_name).into_function() {
        Ok(function) => function,
        Err(error) => {
            let (kind, message) = classify(&error);
            let (file, line) = find_location(&message, rel);
            let output = output.borrow().clone_text();
            let mut receipt = json!({
                "error": trim_message(&message),
                "kind": kind,
                "file": file,
                "elapsed_seconds": elapsed(start),
                "output": output.0,
                "truncated_output": output.1,
            });
            if let Some(line) = line {
                receipt["line"] = json!(line);
            }
            return receipt;
        }
    };
    let outcome = chunk.call::<MultiValue>(());
    let output = output.borrow().clone_text();
    match outcome {
        Err(error) => {
            let (kind, message) = classify(&error);
            let (file, line) = find_location(&message, rel);
            let mut receipt = json!({
                "error": trim_message(&message),
                "kind": kind,
                "file": file,
                "elapsed_seconds": elapsed(start),
                "output": output.0,
                "truncated_output": output.1,
            });
            if let Some(line) = line {
                receipt["line"] = json!(line);
            }
            receipt
        }
        Ok(values) => {
            let mut returns: Vec<Value> = Vec::new();
            let mut total = 0usize;
            let mut truncated = false;
            for value in values {
                let encoded = match lua.from_value::<Value>(value.clone()) {
                    Ok(encoded) => encoded,
                    Err(_) => json!(value.to_string().unwrap_or_default()),
                };
                let size = serde_json::to_string(&encoded)
                    .map(|s| s.len())
                    .unwrap_or(0);
                if total + size > limits.return_bytes {
                    truncated = true;
                    if returns.is_empty() {
                        let text = serde_json::to_string(&encoded).unwrap_or_default();
                        returns.push(json!(text.chars().take(512).collect::<String>()));
                    }
                    break;
                }
                total += size;
                returns.push(encoded);
            }
            json!({
                "ok": true,
                "output": output.0,
                "truncated_output": output.1,
                "returns": returns,
                "truncated_return": truncated,
                "elapsed_seconds": elapsed(start),
            })
        }
    }
}

impl Output {
    fn clone_text(&self) -> (String, bool) {
        (
            String::from_utf8_lossy(&self.bytes).into_owned(),
            self.truncated,
        )
    }
}

fn elapsed(start: Instant) -> f64 {
    let seconds = start.elapsed().as_secs_f64();
    (seconds * 1000.0).round() / 1000.0
}

fn install_api(lua: &Lua, sandbox: &Sandbox, output: &Rc<RefCell<Output>>) -> mlua::Result<()> {
    let globals = lua.globals();
    let limits = sandbox.limits;

    // print
    {
        let output = output.clone();
        let print = lua.create_function(move |_lua, values: MultiValue| {
            let mut line = String::new();
            for (index, value) in values.into_iter().enumerate() {
                if index > 0 {
                    line.push('\t');
                }
                line.push_str(&value.to_string().unwrap_or_default());
            }
            line.push('\n');
            push_output(&output, &line, limits.output_bytes);
            Ok(())
        })?;
        globals.set("print", print)?;
    }

    // json
    let json_table = lua.create_table()?;
    json_table.set("null", LuaValue::NULL)?;
    json_table.set(
        "encode",
        lua.create_function(|lua, value: LuaValue| {
            let rust: Value = lua
                .from_value(value)
                .map_err(|e| Error::RuntimeError(format!("json.encode: {e}")))?;
            serde_json::to_string(&rust)
                .map_err(|e| Error::RuntimeError(format!("json.encode: {e}")))
        })?,
    )?;
    json_table.set(
        "decode",
        lua.create_function(|lua, text: String| {
            let rust: Value = serde_json::from_str(&text)
                .map_err(|e| Error::RuntimeError(format!("json.decode: {e}")))?;
            lua.to_value(&rust)
                .map_err(|e| Error::RuntimeError(format!("json.decode: {e}")))
        })?,
    )?;
    json_table.set(
        "array",
        lua.create_function(|lua, ()| {
            let table = lua.create_table()?;
            table.set_metatable(Some(lua.array_metatable()))?;
            Ok(table)
        })?,
    )?;
    globals.set("json", json_table)?;

    // fs
    let fs_table = lua.create_table()?;
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "read",
            lua.create_function(move |_lua, path: String| {
                let (bytes, rel) = sandbox.read_raw(&path).map_err(host_error)?;
                String::from_utf8(bytes)
                    .map_err(|_| host_error(format!("{rel}: file is not valid UTF-8")))
            })?,
        )?;
    }
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "read_bytes",
            lua.create_function(move |lua, path: String| {
                let (bytes, _) = sandbox.read_raw(&path).map_err(host_error)?;
                Ok(lua.create_string(&bytes)?)
            })?,
        )?;
    }
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "write",
            lua.create_function(move |_lua, (path, value): (String, LuaValue)| {
                let bytes = lua_bytes(value)?;
                sandbox
                    .write_user_bytes(&path, &bytes, false)
                    .map_err(host_error)?;
                Ok(())
            })?,
        )?;
    }
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "write_bytes",
            lua.create_function(move |_lua, (path, value): (String, LuaValue)| {
                let bytes = lua_bytes(value)?;
                sandbox
                    .write_user_bytes(&path, &bytes, false)
                    .map_err(host_error)?;
                Ok(())
            })?,
        )?;
    }
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "append",
            lua.create_function(move |_lua, (path, value): (String, LuaValue)| {
                let bytes = lua_bytes(value)?;
                sandbox
                    .write_user_bytes(&path, &bytes, true)
                    .map_err(host_error)?;
                Ok(())
            })?,
        )?;
    }
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "exists",
            lua.create_function(
                move |_lua, path: String| match sandbox.resolve(&path, false) {
                    Ok((full, _)) => Ok(full.exists()),
                    Err(error) => Err(host_error(error)),
                },
            )?,
        )?;
    }
    {
        let sandbox = sandbox.clone();
        fs_table.set(
            "list",
            lua.create_function(move |lua, path: String| {
                let listing = sandbox.list(&path).map_err(host_error)?;
                let names: Vec<Value> = listing["entries"]
                    .as_array()
                    .map(|entries| entries.to_vec())
                    .unwrap_or_default();
                let array = Value::Array(names);
                lua.to_value(&array)
                    .map_err(|e| Error::RuntimeError(format!("fs.list: {e}")))
            })?,
        )?;
    }
    globals.set("fs", fs_table)?;

    // require for workspace Lua modules.
    {
        let sandbox = sandbox.clone();
        let loaded = lua.create_table()?;
        let require = lua.create_function(move |lua, name: String| {
            let candidates = module_candidates(&name)?;
            if let Ok(cached) = loaded.get::<LuaValue>(name.as_str()) {
                if !cached.is_nil() {
                    return Ok(cached);
                }
            }
            for candidate in candidates {
                let Ok((full, rel)) = sandbox.resolve(&candidate, false) else {
                    continue;
                };
                let Ok(meta) = std::fs::metadata(&full) else {
                    continue;
                };
                if !meta.is_file() {
                    continue;
                }
                if meta.len() > sandbox.limits.max_read_bytes as u64 {
                    return Err(host_error(format!("{rel}: module exceeds read limit")));
                }
                let bytes =
                    std::fs::read(&full).map_err(|e| host_error(format!("{rel}: {}", e.kind())))?;
                let source = String::from_utf8(bytes)
                    .map_err(|_| host_error(format!("{rel}: module is not valid UTF-8")))?;
                let chunk_name = format!("@{rel}");
                let value: LuaValue = lua
                    .load(&source)
                    .set_name(&chunk_name)
                    .eval()
                    .map_err(|e| host_error(format!("{rel}: {e}")))?;
                let value = if value.is_nil() {
                    LuaValue::Boolean(true)
                } else {
                    value
                };
                loaded.set(name.as_str(), value.clone())?;
                return Ok(value);
            }
            Err(host_error(format!(
                "module '{name}' not found in workspace"
            )))
        })?;
        globals.set("require", require)?;
    }
    // Silence unused helper warning for string conversion in strict builds.
    let _ = lua_string;
    Ok(())
}

fn module_candidates(name: &str) -> mlua::Result<Vec<String>> {
    if name.is_empty()
        || name.contains("..")
        || name.contains(':')
        || name.starts_with('/')
        || name.contains('\\')
    {
        return Err(host_error(format!("invalid module name: {name}")));
    }
    let path = name.replace('.', "/");
    if path.split('/').any(|part| part.is_empty() || part == "..") {
        return Err(host_error(format!("invalid module name: {name}")));
    }
    Ok(vec![format!("{path}.lua"), format!("{path}/init.lua")])
}
