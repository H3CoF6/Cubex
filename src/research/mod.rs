//! Research mode: exported puzzle files, a sandboxed workspace and Lua runtime.
pub mod lua;
pub mod puzzle;
pub mod workspace;

pub use workspace::{ResearchLimits, Sandbox};

use crate::Board;
use crate::agent::ToolResponse;
use puzzle::{assemble_state, build_definition, kind_of, schema_markdown};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use workspace::PUZZLE_DIR;

fn error_receipt(message: impl Into<String>) -> ToolResponse {
    ToolResponse {
        receipt: json!({"error": message.into()}),
        frame: None,
        view: None,
        changed: false,
    }
}

fn ok_receipt(receipt: Value) -> ToolResponse {
    ToolResponse {
        receipt,
        frame: None,
        view: None,
        changed: false,
    }
}

fn string_param(action: &Map<String, Value>, name: &str) -> Result<String, String> {
    action
        .get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("expected string parameter: {name}"))
}

fn optional_string(
    action: &Map<String, Value>,
    name: &str,
    default: &str,
) -> Result<String, String> {
    match action.get(name) {
        None | Some(Value::Null) => Ok(default.to_owned()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("parameter {name} must be a string")),
    }
}

fn bool_param(action: &Map<String, Value>, name: &str, default: bool) -> Result<bool, String> {
    match action.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("parameter {name} must be boolean")),
    }
}

fn usize_param(action: &Map<String, Value>, name: &str, default: usize) -> Result<usize, String> {
    match action.get(name) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| format!("parameter {name} must be a non-negative integer")),
    }
}

/// Per-game research state: immutable puzzle exports, live revision and the
/// sandboxed workspace.
pub struct ResearchSession {
    sandbox: Sandbox,
    puzzle: String,
    kind: &'static str,
    reference: Board,
    definition_id: String,
    revision: u64,
    dirty: bool,
    write_error: Option<String>,
    cancel: Option<Arc<AtomicBool>>,
    definition_text: String,
    expanded_text: String,
    solved_text: String,
}

impl ResearchSession {
    /// Create the workspace and export definition, expanded, solved, schema and
    /// current files for this game.
    pub fn new(
        run_dir: &Path,
        puzzle: &str,
        reference: Board,
        board: Board,
        limits: ResearchLimits,
        _initial_moves: &[String],
    ) -> Result<Self, String> {
        let root = run_dir.join("workspace");
        let sandbox = Sandbox::new(&root, limits)?;
        let (definition, expanded, definition_id) = build_definition(puzzle, &reference)?;
        let solved = assemble_state(puzzle, &definition_id, &reference, &reference, 0)?;
        if solved["solved"] != json!(true) {
            return Err("reference board is not solved".into());
        }
        let definition_text = pretty(&definition)?;
        let expanded_text = pretty(&expanded)?;
        let solved_text = pretty(&solved)?;
        let schema_text = schema_markdown(puzzle, kind_of(&reference));
        let mut session = Self {
            sandbox,
            puzzle: puzzle.to_owned(),
            kind: kind_of(&reference),
            reference,
            definition_id,
            revision: 0,
            dirty: true,
            write_error: None,
            cancel: None,
            definition_text,
            expanded_text,
            solved_text,
        };
        fs::create_dir_all(session.sandbox.puzzle_path(""))
            .map_err(|e| format!("cannot create puzzle/: {}", e.kind()))?;
        session.write_puzzle("definition.json", session.definition_text.clone())?;
        session.write_puzzle("expanded.json", session.expanded_text.clone())?;
        session.write_puzzle("solved.json", session.solved_text.clone())?;
        session.write_puzzle("schema.md", schema_text)?;
        session.flush(&board)?;
        Ok(session)
    }

    pub fn workspace_root(&self) -> &Path {
        self.sandbox.root()
    }

    pub fn kind(&self) -> &'static str {
        self.kind
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn definition_id(&self) -> &str {
        &self.definition_id
    }

    pub fn limits(&self) -> ResearchLimits {
        self.sandbox.limits
    }

    pub fn set_cancel(&mut self, cancel: Arc<AtomicBool>) {
        self.cancel = Some(cancel);
    }

    /// Last state persistence error, if `current.json` has not been written yet.
    pub fn write_error(&self) -> Option<&str> {
        self.write_error.as_deref()
    }

    fn write_puzzle(&self, name: &str, text: String) -> Result<(), String> {
        let rel = format!("{PUZZLE_DIR}/{name}");
        self.sandbox
            .write_atomic(&self.sandbox.puzzle_path(name), &rel, text.as_bytes())
    }

    /// Export the live board to `puzzle/current.json`.
    fn flush(&mut self, board: &Board) -> Result<(), String> {
        if !self.dirty && self.write_error.is_none() {
            return Ok(());
        }
        let current = assemble_state(
            &self.puzzle,
            &self.definition_id,
            &self.reference,
            board,
            self.revision,
        )?;
        let text = pretty(&current)?;
        match self.write_puzzle("current.json", text) {
            Ok(()) => {
                self.dirty = false;
                self.write_error = None;
                Ok(())
            }
            Err(message) => {
                let message = format!("state export failed: {message}");
                self.write_error = Some(message.clone());
                Err(message)
            }
        }
    }

    fn sync(&mut self, board: &Board) -> Result<(), String> {
        if self.dirty || self.write_error.is_some() {
            self.flush(board)?;
        }
        Ok(())
    }

    /// Advance the revision after applied twists and persist the new state.
    /// The true move stays applied; a persistence failure is returned to the
    /// caller and retried on the next read or move.
    pub fn note_board_change(
        &mut self,
        board: &Board,
        applied_moves: &[String],
    ) -> Result<(), String> {
        if applied_moves.is_empty() {
            return Ok(());
        }
        self.revision += applied_moves.len() as u64;
        self.dirty = true;
        self.flush(board)
    }

    /// Dispatch one research tool call.
    pub fn apply(&mut self, action: &Map<String, Value>, board: &Board) -> ToolResponse {
        let op = action
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let result = self.dispatch(&op, action, board);
        match result {
            Ok(receipt) => ok_receipt(receipt),
            Err(message) => error_receipt(message),
        }
    }

    fn dispatch(
        &mut self,
        op: &str,
        action: &Map<String, Value>,
        board: &Board,
    ) -> Result<Value, String> {
        self.sync(board)?;
        let limits = self.sandbox.limits;
        match op {
            "ls" => {
                let path = optional_string(action, "path", ".")?;
                self.sandbox.list(&path)
            }
            "mkdir" => {
                let path = string_param(action, "path")?;
                self.sandbox.mkdir(&path)
            }
            "read" => {
                let path = string_param(action, "path")?;
                let offset = usize_param(action, "offset", 0)? as u64;
                let limit = usize_param(action, "limit", limits.read_limit)?;
                self.sandbox.read_text(&path, offset, limit)
            }
            "head" => {
                let path = string_param(action, "path")?;
                let limit = usize_param(action, "limit", 4096.min(limits.max_io_chunk))?;
                self.sandbox.head_text(&path, limit)
            }
            "tail" => {
                let path = string_param(action, "path")?;
                let limit = usize_param(action, "limit", 4096.min(limits.max_io_chunk))?;
                self.sandbox.tail_text(&path, limit)
            }
            "write" => {
                let path = string_param(action, "path")?;
                let content = string_param(action, "content")?;
                let append = bool_param(action, "append", false)?;
                self.sandbox.write_user_file(&path, &content, append)
            }
            "edit" => {
                let path = string_param(action, "path")?;
                let old = string_param(action, "old")?;
                let new = string_param(action, "new")?;
                let replace_all = bool_param(action, "replace_all", false)?;
                self.sandbox.edit(&path, &old, &new, replace_all)
            }
            "grep" => {
                let pattern = string_param(action, "pattern")?;
                let path = optional_string(action, "path", ".")?;
                let max_results = usize_param(action, "max_results", limits.max_results)?;
                self.sandbox.grep(&pattern, &path, max_results)
            }
            "json_read" => {
                let path = string_param(action, "path")?;
                let pointer = optional_string(action, "pointer", "")?;
                self.sandbox.json_read(&path, &pointer)
            }
            "json_browse" => {
                let path = string_param(action, "path")?;
                let pointer = optional_string(action, "pointer", "")?;
                let offset = usize_param(action, "offset", 0)?;
                let limit = usize_param(action, "limit", 40)?;
                self.sandbox.json_browse(&path, &pointer, offset, limit)
            }
            "lua" => {
                let file = string_param(action, "file")?;
                let args = match action.get("args") {
                    None | Some(Value::Null) => None,
                    Some(Value::Array(items)) => Some(
                        items
                            .iter()
                            .map(|item| match item {
                                Value::String(text) => Ok(text.clone()),
                                other => Ok(other.to_string()),
                            })
                            .collect::<Result<Vec<String>, String>>()?,
                    ),
                    Some(_) => return Err("parameter args must be an array".into()),
                };
                let (bytes, rel) = self.sandbox.read_raw(&file)?;
                let source = String::from_utf8(bytes)
                    .map_err(|_| format!("{rel}: script is not valid UTF-8"))?;
                Ok(lua::run_lua(
                    &self.sandbox,
                    &source,
                    &rel,
                    args.as_deref(),
                    self.cancel.clone(),
                ))
            }
            "lua_eval" => {
                let code = string_param(action, "code")?;
                Ok(lua::run_lua(
                    &self.sandbox,
                    &code,
                    "eval",
                    None,
                    self.cancel.clone(),
                ))
            }
            _ => Err("unknown operation".into()),
        }
    }
}

fn pretty(value: &Value) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}
