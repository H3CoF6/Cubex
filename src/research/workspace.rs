//! Per-game workspace sandbox shared by file tools and the Lua runtime.
use serde_json::{Map, Value, json};
use std::fs::{self, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Resource and quota limits for one research workspace.
#[derive(Clone, Copy, Debug)]
pub struct ResearchLimits {
    /// Maximum Lua execution time in milliseconds.
    pub time_ms: u64,
    /// Maximum Lua memory in bytes.
    pub memory_bytes: usize,
    /// Bounded script stdout bytes.
    pub output_bytes: usize,
    /// Bounded serialized Lua return value bytes.
    pub return_bytes: usize,
    /// Default read tool limit in bytes.
    pub read_limit: usize,
    /// Largest single read (file tool or Lua) in bytes.
    pub max_io_chunk: usize,
    /// Largest file a script or tool may read into memory.
    pub max_read_bytes: usize,
    /// Largest single file write in bytes.
    pub max_file_bytes: usize,
    /// Maximum number of workspace files outside `puzzle/`.
    pub max_files: usize,
    /// Maximum total bytes of workspace files outside `puzzle/`.
    pub max_total_bytes: usize,
    /// Maximum grep results returned in one call.
    pub max_results: usize,
    /// Maximum entries returned by one `ls` call.
    pub max_entries: usize,
}

impl Default for ResearchLimits {
    fn default() -> Self {
        Self {
            time_ms: 5_000,
            memory_bytes: 64 * 1024 * 1024,
            output_bytes: 16 * 1024,
            return_bytes: 8 * 1024,
            read_limit: 64 * 1024,
            max_io_chunk: 256 * 1024,
            max_read_bytes: 16 * 1024 * 1024,
            max_file_bytes: 4 * 1024 * 1024,
            max_files: 512,
            max_total_bytes: 32 * 1024 * 1024,
            max_results: 50,
            max_entries: 200,
        }
    }
}

pub const PUZZLE_DIR: &str = "puzzle";

#[cfg(windows)]
fn is_reparse_point(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &Metadata) -> bool {
    false
}

fn clean_error(rel: &str, action: &str, error: &std::io::Error) -> String {
    format!("{action} failed for {rel}: {}", error.kind())
}

#[derive(Clone)]
pub struct Sandbox {
    root: PathBuf,
    canonical: PathBuf,
    pub limits: ResearchLimits,
}

fn normalize_rel(rel: &str) -> Result<String, String> {
    if rel.contains('\0') {
        return Err("path contains NUL".into());
    }
    let converted = rel.replace('\\', "/");
    if converted.starts_with('/') {
        return Err("absolute paths are not allowed".into());
    }
    if converted.as_bytes().get(1) == Some(&b':') {
        return Err("drive-qualified paths are not allowed".into());
    }
    let mut parts = Vec::new();
    for part in converted.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("parent directory access is not allowed".into());
        }
        if part.contains(':') {
            return Err("drive-qualified paths are not allowed".into());
        }
        parts.push(part);
    }
    if parts.is_empty() {
        Ok(".".to_owned())
    } else {
        Ok(parts.join("/"))
    }
}

impl Sandbox {
    pub fn new(root: &Path, limits: ResearchLimits) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(|e| format!("cannot create workspace: {}", e.kind()))?;
        let canonical = fs::canonicalize(root)
            .map_err(|e| format!("cannot resolve workspace: {}", e.kind()))?;
        Ok(Self {
            root: root.to_path_buf(),
            canonical,
            limits,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a workspace-relative path, rejecting escapes and links.
    pub fn resolve(&self, rel: &str, write: bool) -> Result<(PathBuf, String), String> {
        let normalized = normalize_rel(rel)?;
        if write {
            let first = normalized.split('/').next().unwrap_or("");
            if first == PUZZLE_DIR {
                return Err("puzzle/ is read-only".into());
            }
        }
        if normalized == "." {
            return Ok((self.root.clone(), normalized));
        }
        let mut full = self.root.clone();
        let mut missing = false;
        for component in normalized.split('/') {
            full.push(component);
            if missing {
                continue;
            }
            match fs::symlink_metadata(&full) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                        return Err(format!("{normalized}: links are not allowed"));
                    }
                    let resolved = fs::canonicalize(&full)
                        .map_err(|e| clean_error(&normalized, "resolve", &e))?;
                    if !resolved.starts_with(&self.canonical) {
                        return Err(format!("{normalized}: path escapes the workspace"));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing = true,
                Err(error) => return Err(clean_error(&normalized, "stat", &error)),
            }
        }
        Ok((full, normalized))
    }

    /// Host-only path inside `puzzle/` for read-only exports.
    pub fn puzzle_path(&self, name: &str) -> PathBuf {
        self.root.join(PUZZLE_DIR).join(name)
    }

    fn existing_bytes(&self, path: &Path) -> u64 {
        fs::symlink_metadata(path)
            .map(|meta| if meta.is_file() { meta.len() } else { 0 })
            .unwrap_or(0)
    }

    /// Count user files outside `puzzle/` and their total size.
    fn usage(&self) -> (usize, u64) {
        fn walk(dir: &Path, files: &mut usize, total: &mut u64) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                    continue;
                }
                if meta.is_dir() {
                    walk(&path, files, total);
                } else if meta.is_file() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with(".tmp-") {
                        continue;
                    }
                    *files += 1;
                    *total += meta.len();
                }
            }
        }
        let mut files = 0usize;
        let mut total = 0u64;
        let puzzle = self.root.join(PUZZLE_DIR);
        for entry in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let path = entry.path();
            if path == puzzle {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                continue;
            }
            if meta.is_dir() {
                walk(&path, &mut files, &mut total);
            } else if meta.is_file() {
                files += 1;
                total += meta.len();
            }
        }
        (files, total)
    }

    fn check_quota(&self, target: &Path, rel: &str, new_size: u64) -> Result<(), String> {
        if new_size > self.limits.max_file_bytes as u64 {
            return Err(format!(
                "{rel}: file exceeds {} bytes",
                self.limits.max_file_bytes
            ));
        }
        let (files, total) = self.usage();
        let old = self.existing_bytes(target);
        let adds_file = if target.exists() { 0 } else { 1 };
        if files + adds_file > self.limits.max_files {
            return Err(format!(
                "{rel}: workspace file quota exceeded ({})",
                self.limits.max_files
            ));
        }
        let projected = total.saturating_sub(old).saturating_add(new_size);
        if projected > self.limits.max_total_bytes as u64 {
            return Err(format!(
                "{rel}: workspace size quota exceeded ({})",
                self.limits.max_total_bytes
            ));
        }
        Ok(())
    }

    /// Write bytes atomically through a temporary file in the same directory.
    pub fn write_atomic(&self, path: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let Some(parent) = path.parent() else {
            return Err(format!("{rel}: invalid target"));
        };
        fs::create_dir_all(parent).map_err(|e| clean_error(rel, "mkdir", &e))?;
        if path.is_dir() {
            return Err(format!("{rel}: target is a directory"));
        }
        let temp = parent.join(format!(
            ".tmp-{}-{:08x}",
            std::process::id(),
            fastrand::u32(..)
        ));
        fs::write(&temp, bytes).map_err(|e| clean_error(rel, "write", &e))?;
        if let Err(error) = fs::rename(&temp, path) {
            let retry = if path.is_file() && fs::remove_file(path).is_ok() {
                fs::rename(&temp, path)
            } else {
                Err(error)
            };
            if let Err(error) = retry {
                let _ = fs::remove_file(&temp);
                return Err(format!("{rel}: {}", error.kind()));
            }
        }
        Ok(())
    }

    pub fn write_user_file(&self, rel: &str, content: &str, append: bool) -> Result<Value, String> {
        self.write_user_bytes(rel, content.as_bytes(), append)
    }

    pub fn write_user_bytes(
        &self,
        rel: &str,
        content: &[u8],
        append: bool,
    ) -> Result<Value, String> {
        let (path, normalized) = self.resolve(rel, true)?;
        if normalized == "." {
            return Err("invalid file path".into());
        }
        if path.is_dir() {
            return Err(format!("{normalized}: target is a directory"));
        }
        if append {
            let old = if path.is_file() {
                fs::read(&path).map_err(|e| clean_error(&normalized, "read", &e))?
            } else {
                Vec::new()
            };
            let mut next = old;
            next.extend_from_slice(content);
            let size = next.len() as u64;
            self.check_quota(&path, &normalized, size)?;
            self.write_atomic(&path, &normalized, &next)?;
            return Ok(json!({"path": normalized, "bytes": size, "appended": true}));
        }
        let size = content.len() as u64;
        self.check_quota(&path, &normalized, size)?;
        self.write_atomic(&path, &normalized, content)?;
        Ok(json!({"path": normalized, "bytes": size, "appended": false}))
    }

    pub fn read_raw(&self, rel: &str) -> Result<(Vec<u8>, String), String> {
        let (path, normalized) = self.resolve(rel, false)?;
        if normalized == "." {
            return Err("path is the workspace root".into());
        }
        let meta = fs::metadata(&path).map_err(|e| clean_error(&normalized, "stat", &e))?;
        if meta.is_dir() {
            return Err(format!("{normalized}: path is a directory"));
        }
        if meta.len() > self.limits.max_read_bytes as u64 {
            return Err(format!(
                "{normalized}: file exceeds read limit ({} bytes)",
                self.limits.max_read_bytes
            ));
        }
        let bytes = fs::read(&path).map_err(|e| clean_error(&normalized, "read", &e))?;
        Ok((bytes, normalized))
    }

    pub fn read_text(&self, rel: &str, offset: u64, limit: usize) -> Result<Value, String> {
        let (path, normalized) = self.resolve(rel, false)?;
        if normalized == "." {
            return Err("path is the workspace root".into());
        }
        let meta = fs::metadata(&path).map_err(|e| clean_error(&normalized, "stat", &e))?;
        if meta.is_dir() {
            return Err(format!("{normalized}: path is a directory"));
        }
        let size = meta.len();
        let limit = limit.clamp(1, self.limits.max_io_chunk);
        if offset >= size {
            return Ok(json!({
                "path": normalized, "offset": offset, "size": size,
                "content": "", "next": size, "truncated": false
            }));
        }
        let mut file = fs::File::open(&path).map_err(|e| clean_error(&normalized, "open", &e))?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| clean_error(&normalized, "seek", &e))?;
        let want = limit.min((size - offset) as usize);
        let mut buffer = vec![0u8; want];
        let mut read = 0usize;
        while read < want {
            let n = file
                .read(&mut buffer[read..])
                .map_err(|e| clean_error(&normalized, "read", &e))?;
            if n == 0 {
                break;
            }
            read += n;
        }
        buffer.truncate(read);
        let (content, valid) = decode_text(&buffer, offset, &normalized)?;
        let next = offset + valid as u64;
        Ok(json!({
            "path": normalized, "offset": offset, "size": size,
            "content": content, "next": next, "truncated": next < size
        }))
    }

    pub fn head_text(&self, rel: &str, limit: usize) -> Result<Value, String> {
        self.read_text(rel, 0, limit)
    }

    pub fn tail_text(&self, rel: &str, limit: usize) -> Result<Value, String> {
        let (path, normalized) = self.resolve(rel, false)?;
        if normalized == "." {
            return Err("path is the workspace root".into());
        }
        let meta = fs::metadata(&path).map_err(|e| clean_error(&normalized, "stat", &e))?;
        if meta.is_dir() {
            return Err(format!("{normalized}: path is a directory"));
        }
        let size = meta.len();
        let limit = limit.clamp(1, self.limits.max_io_chunk) as u64;
        let start = size.saturating_sub(limit);
        let mut file = fs::File::open(&path).map_err(|e| clean_error(&normalized, "open", &e))?;
        file.seek(SeekFrom::Start(start))
            .map_err(|e| clean_error(&normalized, "seek", &e))?;
        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer)
            .map_err(|e| clean_error(&normalized, "read", &e))?;
        let (trimmed, offset) = trim_to_text_start(&buffer, start);
        let (content, _) = decode_text(trimmed, offset, &normalized)?;
        Ok(json!({
            "path": normalized, "offset": offset, "size": size,
            "content": content, "truncated": offset > 0
        }))
    }

    pub fn list(&self, rel: &str) -> Result<Value, String> {
        let (path, normalized) = self.resolve(rel, false)?;
        let meta = fs::metadata(&path).map_err(|e| clean_error(&normalized, "stat", &e))?;
        if !meta.is_dir() {
            return Err(format!("{normalized}: not a directory"));
        }
        let mut entries: Vec<(String, Value)> = Vec::new();
        for entry in fs::read_dir(&path).map_err(|e| clean_error(&normalized, "ls", &e))? {
            let entry = entry.map_err(|e| clean_error(&normalized, "ls", &e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".tmp-") {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() || is_reparse_point(&meta) {
                entries.push((name.clone(), json!({"name": name, "type": "link"})));
                continue;
            }
            let kind = if meta.is_dir() { "dir" } else { "file" };
            let size = if meta.is_file() { meta.len() } else { 0 };
            entries.push((
                name.clone(),
                json!({"name": name, "type": kind, "size": size}),
            ));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let truncated = entries.len() > self.limits.max_entries;
        entries.truncate(self.limits.max_entries);
        Ok(json!({
            "path": normalized,
            "entries": entries.into_iter().map(|(_, value)| value).collect::<Vec<_>>(),
            "truncated": truncated,
        }))
    }

    pub fn mkdir(&self, rel: &str) -> Result<Value, String> {
        let (path, normalized) = self.resolve(rel, true)?;
        if normalized == "." {
            return Ok(json!({"path": ".", "created": false}));
        }
        fs::create_dir_all(&path).map_err(|e| clean_error(&normalized, "mkdir", &e))?;
        Ok(json!({"path": normalized, "created": true}))
    }

    pub fn edit(
        &self,
        rel: &str,
        old: &str,
        new: &str,
        replace_all: bool,
    ) -> Result<Value, String> {
        if old.is_empty() {
            return Err("old text must not be empty".into());
        }
        let (path, normalized) = self.resolve(rel, true)?;
        if normalized == "." || path.is_dir() {
            return Err(format!("{normalized}: not a file"));
        }
        let bytes = fs::read(&path).map_err(|e| clean_error(&normalized, "read", &e))?;
        let (text, _) = decode_text(&bytes, 0, &normalized)?;
        let count = text.matches(old).count();
        if count == 0 {
            return Err(format!("{normalized}: old text not found"));
        }
        if count > 1 && !replace_all {
            return Err(format!(
                "{normalized}: old text matched {count} times; provide more context or set replace_all"
            ));
        }
        let next = if replace_all {
            text.replace(old, new)
        } else {
            text.replacen(old, new, 1)
        };
        self.check_quota(&path, &normalized, next.len() as u64)?;
        self.write_atomic(&path, &normalized, next.as_bytes())?;
        Ok(json!({"path": normalized, "replaced": count, "bytes": next.len()}))
    }

    pub fn json_read(&self, rel: &str, pointer: &str) -> Result<Value, String> {
        let (bytes, normalized) = self.read_raw(rel)?;
        let (text, _) = decode_text(&bytes, 0, &normalized)?;
        let root: Value =
            serde_json::from_str(&text).map_err(|e| format!("{normalized}: invalid JSON: {e}"))?;
        let current = resolve_json_pointer(&root, pointer)?;
        let encoded = serde_json::to_string(current).map_err(|e| e.to_string())?;
        let bytes = encoded.len();
        if bytes <= 16 * 1024 {
            Ok(json!({"path": normalized, "pointer": pointer, "bytes": bytes, "value": current}))
        } else {
            Ok(json!({
                "path": normalized,
                "pointer": pointer,
                "bytes": bytes,
                "truncated": true,
                "preview": encoded.chars().take(512).collect::<String>(),
                "hint": "value is larger than the tool receipt limit; use json_browse on this pointer, read a smaller pointer, or process it with Lua"
            }))
        }
    }

    /// Summarize one level of a JSON value so callers can discover keys,
    /// pointers and shapes without loading a whole document into context.
    pub fn json_browse(
        &self,
        rel: &str,
        pointer: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Value, String> {
        const MAX_LIMIT: usize = 100;
        // Leave room inside the agent's 6000-byte per-receipt feedback budget.
        const BUDGET: usize = 5_200;
        let (bytes, normalized) = self.read_raw(rel)?;
        let (text, _) = decode_text(&bytes, 0, &normalized)?;
        let root: Value =
            serde_json::from_str(&text).map_err(|e| format!("{normalized}: invalid JSON: {e}"))?;
        let node = resolve_json_pointer(&root, pointer)?;
        let limit = limit.clamp(1, MAX_LIMIT);
        let node_bytes = json_byte_len(node);
        let mut result = json!({
            "path": normalized,
            "pointer": pointer,
            "type": json_type_name(node),
            "bytes": node_bytes,
        });
        let mut entries = Vec::new();
        let mut used = serde_json::to_string(&result).map(|s| s.len()).unwrap_or(0) + 256;
        match node {
            Value::Object(map) => {
                let total = map.len();
                let start = offset.min(total);
                for (key, value) in map.iter().skip(start) {
                    if entries.len() >= limit {
                        break;
                    }
                    let entry = json_browse_entry(
                        Some(key),
                        None,
                        json_child_pointer(pointer, &json_pointer_token(key)),
                        value,
                    );
                    let entry_len = serde_json::to_string(&entry).map(|s| s.len()).unwrap_or(0) + 1;
                    if !entries.is_empty() && used + entry_len > BUDGET {
                        break;
                    }
                    used += entry_len;
                    entries.push(entry);
                }
                let end = start + entries.len();
                let truncated = end < total;
                result["count"] = json!(total);
                result["offset"] = json!(start);
                result["limit"] = json!(limit);
                result["truncated"] = json!(truncated);
                if truncated {
                    result["next"] = json!(end);
                }
                result["entries"] = Value::Array(entries);
            }
            Value::Array(items) => {
                let total = items.len();
                let start = offset.min(total);
                for (index, value) in items.iter().enumerate().skip(start) {
                    if entries.len() >= limit {
                        break;
                    }
                    let entry = json_browse_entry(
                        None,
                        Some(index),
                        json_child_pointer(pointer, &index.to_string()),
                        value,
                    );
                    let entry_len = serde_json::to_string(&entry).map(|s| s.len()).unwrap_or(0) + 1;
                    if !entries.is_empty() && used + entry_len > BUDGET {
                        break;
                    }
                    used += entry_len;
                    entries.push(entry);
                }
                let end = start + entries.len();
                let truncated = end < total;
                result["count"] = json!(total);
                result["offset"] = json!(start);
                result["limit"] = json!(limit);
                result["truncated"] = json!(truncated);
                if truncated {
                    result["next"] = json!(end);
                }
                result["entries"] = Value::Array(entries);
            }
            _ => {
                if node_bytes <= 512 {
                    result["value"] = node.clone();
                } else {
                    let encoded = serde_json::to_string(node).map_err(|e| e.to_string())?;
                    result["truncated"] = json!(true);
                    result["preview"] = Value::String(encoded.chars().take(512).collect());
                }
            }
        }
        Ok(result)
    }

    pub fn grep(&self, pattern: &str, rel: &str, max_results: usize) -> Result<Value, String> {
        if pattern.is_empty() {
            return Err("pattern must not be empty".into());
        }
        let (start, normalized) = self.resolve(rel, false)?;
        let meta = fs::metadata(&start).map_err(|e| clean_error(&normalized, "stat", &e))?;
        let max_results = max_results.clamp(1, self.limits.max_results);
        let mut files = Vec::new();
        if meta.is_dir() {
            collect_files(&self.root, &start, &mut files);
        } else {
            files.push((normalized.clone(), start));
        }
        files.sort();
        let mut matches = Vec::new();
        let mut truncated = false;
        let mut skipped_large = 0usize;
        'outer: for (display, path) in files {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.len() > self.limits.max_read_bytes as u64 {
                skipped_large += 1;
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            for (line_index, line) in text.split('\n').enumerate() {
                let line = line.strip_suffix('\r').unwrap_or(line);
                let mut from = 0usize;
                while let Some(position) = line[from..].find(pattern) {
                    let at = from + position;
                    let snippet = snippet(line, at, pattern.len());
                    matches.push(json!({
                        "path": display,
                        "line": line_index + 1,
                        "column": line[..at].chars().count() + 1,
                        "text": snippet,
                    }));
                    if matches.len() >= max_results {
                        truncated = true;
                        break 'outer;
                    }
                    from = at + pattern.len().max(1);
                    if from > line.len() {
                        break;
                    }
                }
            }
        }
        Ok(json!({
            "pattern": pattern,
            "path": normalized,
            "matches": matches,
            "truncated": truncated,
            "skipped_large_files": skipped_large,
        }))
    }
}

fn resolve_json_pointer<'a>(root: &'a Value, pointer: &str) -> Result<&'a Value, String> {
    let mut current = root;
    if pointer.is_empty() {
        return Ok(current);
    }
    if !pointer.starts_with('/') {
        return Err("JSON pointer must start with /".into());
    }
    for raw in pointer[1..].split('/') {
        let token = raw.replace("~1", "/").replace("~0", "~");
        current = match current {
            Value::Object(map) => map
                .get(&token)
                .ok_or_else(|| format!("pointer not found: {pointer}"))?,
            Value::Array(items) => {
                let index: usize = token
                    .parse()
                    .map_err(|_| format!("pointer not found: {pointer}"))?;
                items
                    .get(index)
                    .ok_or_else(|| format!("pointer not found: {pointer}"))?
            }
            _ => return Err(format!("pointer not found: {pointer}")),
        };
    }
    Ok(current)
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn json_byte_len(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|text| text.len())
        .unwrap_or(0)
}

fn json_pointer_token(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn json_child_pointer(pointer: &str, token: &str) -> String {
    if pointer.is_empty() {
        format!("/{token}")
    } else {
        format!("{pointer}/{token}")
    }
}

fn json_browse_entry(
    key: Option<&str>,
    index: Option<usize>,
    pointer: String,
    value: &Value,
) -> Value {
    let mut entry = Map::new();
    if let Some(key) = key {
        entry.insert("key".into(), Value::String(key.to_owned()));
    }
    if let Some(index) = index {
        entry.insert("index".into(), json!(index));
    }
    entry.insert("pointer".into(), Value::String(pointer));
    entry.insert("type".into(), json!(json_type_name(value)));
    match value {
        Value::Object(map) => {
            entry.insert("count".into(), json!(map.len()));
            entry.insert("bytes".into(), json!(json_byte_len(value)));
        }
        Value::Array(items) => {
            entry.insert("count".into(), json!(items.len()));
            entry.insert("bytes".into(), json!(json_byte_len(value)));
        }
        Value::String(text) => {
            entry.insert("bytes".into(), json!(json_byte_len(value)));
            if text.chars().count() <= 80 {
                entry.insert("value".into(), value.clone());
            } else {
                entry.insert(
                    "preview".into(),
                    Value::String(text.chars().take(80).collect()),
                );
                entry.insert("truncated".into(), json!(true));
            }
        }
        _ => {
            entry.insert("value".into(), value.clone());
        }
    }
    Value::Object(entry)
}

fn snippet(line: &str, at: usize, len: usize) -> String {
    let before = 60usize;
    let after = 120usize;
    let start = line[..at]
        .char_indices()
        .rev()
        .take(before)
        .last()
        .map_or(at, |(index, _)| index);
    let end = line[at + len..]
        .char_indices()
        .take(after)
        .last()
        .map_or(line.len(), |(index, _)| at + len + index);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.push_str(&line[start..end]);
    if end < line.len() {
        out.push('…');
    }
    out
}

fn collect_files(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || is_reparse_point(&meta) {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(".tmp-") {
            continue;
        }
        if meta.is_dir() {
            collect_files(root, &path, files);
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            files.push((rel, path));
        }
    }
}

fn trim_to_text_start(bytes: &[u8], base: u64) -> (&[u8], u64) {
    // Skip UTF-8 continuation bytes at the start of a tail chunk.
    let mut skip = 0usize;
    while skip < bytes.len() && skip < 4 && (bytes[skip] & 0xC0) == 0x80 {
        skip += 1;
    }
    (&bytes[skip..], base + skip as u64)
}

/// Decode UTF-8, trimming one incomplete sequence at the chunk end.
/// Returns the text and the number of consumed bytes.
pub fn decode_text(bytes: &[u8], offset: u64, rel: &str) -> Result<(String, usize), String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok((text.to_owned(), bytes.len())),
        Err(error) => {
            let valid = error.valid_up_to();
            if error.error_len().is_none() && valid > 0 {
                let text = std::str::from_utf8(&bytes[..valid])
                    .map_err(|_| format!("{rel}: invalid UTF-8"))?;
                return Ok((text.to_owned(), valid));
            }
            Err(format!(
                "{rel}: invalid UTF-8 at byte {}",
                offset + valid as u64
            ))
        }
    }
}
