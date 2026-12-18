//! MCP (Model Context Protocol) server for the live desktop simulator.
//!
//! The desktop app starts a small local HTTP server when enabled in Settings.
//! It exposes the exact same tool registry and execution path as the internal
//! headless player agent, so external coding agents can test tool ergonomics
//! and state understanding against the real simulator.
use crate::Board;
use crate::agent::{Notebook, ToolResponse, Toolbox, tools};
use crate::observation::Table;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 3845;
pub const IMAGE_SIZE: u32 = 512;
pub const SUPPORTED_PROTOCOLS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

fn default_host() -> String {
    DEFAULT_HOST.into()
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: default_host(),
            port: default_port(),
        }
    }
}

impl McpConfig {
    pub fn endpoint(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("http://[{}]:{}/mcp", self.host, self.port)
        } else {
            format!("http://{}:{}/mcp", self.host, self.port)
        }
    }
}

pub struct McpInit {
    pub cube: usize,
    pub puzzle: String,
    pub reference: Board,
    pub board: Board,
    pub notes_path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct McpStatus {
    pub running: bool,
    pub endpoint: Option<String>,
    pub error: Option<String>,
}

pub struct McpState {
    toolbox: Toolbox,
    cube: usize,
    puzzle: String,
    size: u32,
    pending_ui: std::collections::VecDeque<(Option<String>, Board)>,
}

impl McpState {
    fn new(init: McpInit) -> Result<Self, String> {
        if let Some(parent) = init.notes_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let notes = Notebook::open(&init.notes_path, &init.puzzle, "mcp-live")?;
        let table = Table::from_boards(init.reference, init.board, IMAGE_SIZE)?;
        Ok(Self {
            toolbox: Toolbox::new(table, notes, &init.puzzle),
            cube: init.cube,
            puzzle: init.puzzle,
            size: IMAGE_SIZE,
            pending_ui: Default::default(),
        })
    }

    pub fn board(&self) -> &Board {
        self.toolbox.board()
    }

    pub fn puzzle(&self) -> &str {
        &self.puzzle
    }

    pub fn cube(&self) -> usize {
        self.cube
    }

    pub fn is_solved(&self) -> bool {
        self.toolbox.is_solved()
    }

    /// Take the latest board produced by an external tool call, if any. The
    /// UI applies it on its next frame.
    pub fn poll_ui_board(&mut self) -> Option<Board> {
        let (_, latest) = self.pending_ui.pop_back()?;
        self.pending_ui.clear();
        Some(latest)
    }

    pub fn poll_ui_turn(&mut self) -> Option<(Option<String>, Board)> {
        self.pending_ui.pop_front()
    }

    /// Mirror a locally changed simulator board into the MCP observation table.
    pub fn sync_from_ui(
        &mut self,
        cube: usize,
        puzzle: &str,
        reference: &Board,
        board: Board,
    ) -> Result<(), String> {
        if cube != self.cube || puzzle != self.puzzle {
            let table = Table::from_boards(reference.clone(), board, self.size)?;
            self.toolbox.replace_table(table);
            if puzzle != self.puzzle {
                self.toolbox.set_context(puzzle);
            }
            self.cube = cube;
            self.puzzle = puzzle.to_owned();
            self.pending_ui.clear();
        } else {
            self.toolbox.sync_board(board);
            self.pending_ui.clear();
        }
        Ok(())
    }

    fn instructions(&self) -> String {
        let mut text = String::from(
            "工具直接操作桌面当前局面。单步用 twist，批量用 sequence，默认仅文本回执。\n",
        );
        for tool in tools::list() {
            text.push_str(&tool.mcp_description());
            text.push('\n');
        }
        if self.puzzle == "3x3" {
            text.push_str(tools::CLASSIC);
        } else {
            text.push_str(&self.puzzle);
        }
        text
    }

    fn call_tool(&mut self, arguments: &Map<String, Value>, name: &str) -> ToolResponse {
        let mut action = arguments.clone();
        action.insert("op".into(), Value::String(name.to_owned()));
        if !matches!(name, "twist" | "sequence") {
            return self.toolbox.apply(&action);
        }
        let pending = &mut self.pending_ui;
        self.toolbox
            .turns(&action, name == "sequence", false, |table| {
                // Bound the animation backlog when clients outpace the UI.
                let turn = if pending.len() >= 32 {
                    pending.clear();
                    None
                } else {
                    table.last_turn().map(str::to_owned)
                };
                pending.push_back((turn, table.board().clone()));
            })
    }

    fn tools_list(&self) -> Value {
        let tools = tools::list()
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.mcp_description(),
                    "inputSchema": tool.input_schema(),
                })
            })
            .collect::<Vec<_>>();
        json!({"tools": tools})
    }

    fn resources_list(&self) -> Value {
        json!({
            "resources": [
                {
                    "uri": "cubex://agent/instructions",
                    "name": "MCP tool instructions",
                    "description": "Exact system prompt used by the internal headless cubex-agent for the current puzzle.",
                    "mimeType": "text/plain"
                },
                {
                    "uri": "cubex://puzzle/current",
                    "name": "Current live puzzle state",
                    "description": "Puzzle id, index and solved flag of the live simulator board.",
                    "mimeType": "application/json"
                }
            ]
        })
    }

    fn read_resource(&self, uri: &str) -> Result<Value, (i64, String)> {
        match uri {
            "cubex://agent/instructions" => Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "text/plain",
                    "text": self.instructions()
                }]
            })),
            "cubex://puzzle/current" => Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": serde_json::to_string(&json!({
                        "puzzle": self.puzzle,
                        "cube": self.cube,
                        "solved": self.is_solved()
                    })).unwrap_or_else(|_| "{}".into())
                }]
            })),
            _ => Err((-32602, format!("unknown resource: {uri}"))),
        }
    }
}

fn rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message.into()}
    })
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn handle_rpc(state: &mut McpState, message: &Value) -> Option<Value> {
    let object = match message.as_object() {
        Some(object) => object,
        None => return Some(rpc_error(Value::Null, -32600, "invalid request")),
    };
    let id = object.get("id").cloned();
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(rpc_error(
            id.unwrap_or(Value::Null),
            -32600,
            "jsonrpc must be \"2.0\"",
        ));
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return Some(rpc_error(
            id.unwrap_or(Value::Null),
            -32600,
            "method must be a string",
        ));
    };
    // Notifications (no id) never receive a response.
    id.as_ref()?;
    let id = id.unwrap();
    let params = object.get("params").unwrap_or(&Value::Null);
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str);
            let version = requested
                .filter(|version| SUPPORTED_PROTOCOLS.contains(version))
                .unwrap_or("2025-06-18");
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {
                    "tools": {"listChanged": false},
                    "resources": {"subscribe": false, "listChanged": false}
                },
                "serverInfo": {
                    "name": "cubex",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": state.instructions()
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(state.tools_list()),
        "tools/call" => handle_tool_call(state, params),
        "resources/list" => Ok(state.resources_list()),
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(Value::as_str)
                .ok_or((-32602, "uri must be a string".to_owned()));
            match uri.and_then(|uri| state.read_resource(uri)) {
                Ok(value) => Ok(value),
                Err((code, message)) => Err((code, message)),
            }
        }
        other => Err((-32601, format!("method not found: {other}"))),
    };
    Some(match result {
        Ok(value) => rpc_result(id, value),
        Err((code, message)) => rpc_error(id, code, message),
    })
}

fn handle_tool_call(state: &mut McpState, params: &Value) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tool name must be a string".to_owned()))?;
    if tools::find(name).is_none() {
        return Err((-32602, format!("unknown tool: {name}")));
    }
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => &Map::new(),
        Some(Value::Object(map)) => map,
        Some(_) => return Err((-32602, "arguments must be an object".to_owned())),
    };
    let response = state.call_tool(arguments, name);
    let has_error = response.has_error();
    let text =
        serde_json::to_string(&response.receipt).map_err(|error| (-32603, error.to_string()))?;
    let mut content = vec![json!({"type": "text", "text": text})];
    if let Some(image) = response.frame.map(|frame| frame.png) {
        content.push(json!({
            "type": "image",
            "data": base64::engine::general_purpose::STANDARD.encode(image),
            "mimeType": "image/png"
        }));
    }
    let mut result = json!({"content": content, "isError": has_error});
    if response.view.is_some() || matches!(name, "twist" | "sequence") {
        result["structuredContent"] = json!({
            "receipt": response.receipt,
            "view": response.view,
            "changed": response.changed
        });
    }
    Ok(result)
}

struct ActiveServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    state: Arc<Mutex<McpState>>,
}

pub struct McpRuntime {
    active: Option<ActiveServer>,
    attempted: Option<McpConfig>,
    error: Option<String>,
}

impl Default for McpRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for McpRuntime {
    fn drop(&mut self) {
        self.stop_active();
    }
}

fn local_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or("");
    let host = authority
        .strip_prefix('[')
        .and_then(|value| value.split_once(']').map(|(host, _)| host))
        .unwrap_or_else(|| authority.split(':').next().unwrap_or(""));
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

impl McpRuntime {
    pub fn new() -> Self {
        Self {
            active: None,
            attempted: None,
            error: None,
        }
    }

    pub fn needs_apply(&self, config: &McpConfig) -> bool {
        self.attempted.as_ref() != Some(config)
    }

    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    pub fn endpoint(&self) -> Option<String> {
        self.active
            .as_ref()
            .map(|active| format!("http://{}/mcp", active.addr))
    }

    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.active.as_ref().map(|active| active.addr)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn status(&self) -> McpStatus {
        McpStatus {
            running: self.is_running(),
            endpoint: self.endpoint(),
            error: self.error.clone(),
        }
    }

    pub fn shared(&self) -> Option<Arc<Mutex<McpState>>> {
        self.active.as_ref().map(|active| active.state.clone())
    }

    fn stop_active(&mut self) {
        if let Some(mut active) = self.active.take() {
            active.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = active.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// Stop any previous server and apply this configuration. The bind happens
    /// synchronously so Settings can immediately report address errors.
    pub fn start(&mut self, config: McpConfig, init: McpInit) -> Result<(), String> {
        self.stop_active();
        self.attempted = Some(config.clone());
        self.error = None;
        let state = match McpState::new(init) {
            Ok(state) => Arc::new(Mutex::new(state)),
            Err(error) => {
                self.error = Some(error.clone());
                return Err(error);
            }
        };
        let listener = match TcpListener::bind((config.host.as_str(), config.port)) {
            Ok(listener) => listener,
            Err(error) => {
                let message = format!("bind {}:{} failed: {error}", config.host, config.port);
                self.error = Some(message.clone());
                return Err(message);
            }
        };
        let addr = match listener.local_addr() {
            Ok(addr) => addr,
            Err(error) => {
                let message = error.to_string();
                self.error = Some(message.clone());
                return Err(message);
            }
        };
        if let Err(error) = listener.set_nonblocking(true) {
            let message = error.to_string();
            self.error = Some(message.clone());
            return Err(message);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = state.clone();
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("cubex-mcp".into())
            .spawn(move || accept_loop(listener, thread_state, thread_stop))
            .map_err(|error| {
                let message = error.to_string();
                self.error = Some(message.clone());
                message
            })?;
        self.active = Some(ActiveServer {
            addr,
            stop,
            thread: Some(thread),
            state,
        });
        Ok(())
    }

    pub fn mark_stopped(&mut self, config: &McpConfig) {
        self.stop_active();
        self.attempted = Some(config.clone());
        self.error = None;
    }
}

fn accept_loop(listener: TcpListener, state: Arc<Mutex<McpState>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let state = state.clone();
                let stop = stop.clone();
                let _ = std::thread::Builder::new()
                    .name("cubex-mcp-http".into())
                    .spawn(move || handle_connection(stream, state, stop));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn write_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<McpState>>, stop: Arc<AtomicBool>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    let header_end = loop {
        if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
        if data.len() > 64 * 1024 {
            write_response(&mut stream, 400, "text/plain", b"headers too large");
            return;
        }
        match stream.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => data.extend_from_slice(&buffer[..read]),
            Err(_) => return,
        }
    };
    let header_text = String::from_utf8_lossy(&data[..header_end - 4]);
    let mut lines = header_text.split("\r\n");
    let Some(request_line) = lines.next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        write_response(&mut stream, 400, "text/plain", b"bad request line");
        return;
    };
    let mut content_length = 0usize;
    let mut origin = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => {
                content_length = value.trim().parse().unwrap_or(usize::MAX);
            }
            "origin" => origin = Some(value.trim().to_owned()),
            _ => (),
        }
    }
    if content_length > 8 * 1024 * 1024 {
        write_response(&mut stream, 413, "text/plain", b"request too large");
        return;
    }
    if let Some(origin) = &origin
        && !local_origin(origin)
    {
        write_response(&mut stream, 403, "text/plain", b"origin not allowed");
        return;
    }
    let path = target.split('?').next().unwrap_or(target);
    if method == "OPTIONS" {
        write_response(&mut stream, 204, "text/plain", b"");
        return;
    }
    if method == "GET" && path == "/health" {
        let (puzzle, solved) = state
            .lock()
            .map(|guard| (guard.puzzle().to_owned(), guard.is_solved()))
            .unwrap_or_else(|_| ("unknown".into(), false));
        let body = json!({"ok": true, "service": "cubex-mcp", "puzzle": puzzle, "solved": solved});
        let body = serde_json::to_vec(&body).unwrap_or_default();
        write_response(&mut stream, 200, "application/json", &body);
        return;
    }
    if path != "/mcp" {
        write_response(&mut stream, 404, "text/plain", b"not found");
        return;
    }
    if method == "GET" {
        write_response(&mut stream, 405, "text/plain", b"use POST /mcp");
        return;
    }
    if method == "DELETE" {
        write_response(&mut stream, 204, "text/plain", b"");
        return;
    }
    if method != "POST" {
        write_response(&mut stream, 405, "text/plain", b"method not allowed");
        return;
    }
    let mut body = data[header_end..].to_vec();
    body.truncate(content_length.min(body.len()));
    while body.len() < content_length {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => body.extend_from_slice(&buffer[..read]),
            Err(_) => {
                write_response(&mut stream, 400, "text/plain", b"incomplete body");
                return;
            }
        }
    }
    let message: Value = match serde_json::from_slice(&body) {
        Ok(message) => message,
        Err(error) => {
            let response = rpc_error(Value::Null, -32700, format!("parse error: {error}"));
            let body = serde_json::to_vec(&response).unwrap_or_default();
            write_response(&mut stream, 400, "application/json", &body);
            return;
        }
    };
    let response = match state.lock() {
        Ok(mut guard) => {
            if let Some(batch) = message.as_array() {
                if batch.is_empty() {
                    Some(rpc_error(Value::Null, -32600, "empty batch"))
                } else {
                    let responses = batch
                        .iter()
                        .filter_map(|item| handle_rpc(&mut guard, item))
                        .collect::<Vec<_>>();
                    (!responses.is_empty()).then_some(Value::Array(responses))
                }
            } else {
                handle_rpc(&mut guard, &message)
            }
        }
        Err(_) => Some(rpc_error(Value::Null, -32603, "server state unavailable")),
    };
    if stop.load(Ordering::Relaxed) {
        return;
    }
    match response {
        None => write_response(&mut stream, 202, "text/plain", b""),
        Some(response) => {
            let body = serde_json::to_vec(&response).unwrap_or_default();
            write_response(&mut stream, 200, "application/json", &body);
        }
    }
}
