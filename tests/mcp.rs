use base64::Engine as _;
use cubex::Board;
use cubex::agent::tools;
use cubex::mcp::{McpConfig, McpInit, McpRuntime};
use cubex_core::Puzzle;
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "cubex-mcp-test-{}-{:016x}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn http(port: u16, method: &str, path: &str, body: &str, origin: Option<&str>) -> (u16, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(origin) = origin {
        request.push_str(&format!("Origin: {origin}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let text = String::from_utf8_lossy(&response);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap();
    let body = if body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).unwrap_or_else(|_| json!(body))
    };
    (status, body)
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn rpc(port: u16, method: &str, params: Value) -> Value {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let (status, response) = http(port, "POST", "/mcp", &request.to_string(), None);
    assert_eq!(status, 200, "{response}");
    assert_eq!(response["jsonrpc"], "2.0");
    assert_eq!(response["id"], id);
    response
}

fn call_tool(port: u16, name: &str, arguments: Value) -> Value {
    let response = rpc(
        port,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    );
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

#[test]
fn mcp_exposes_shared_tools_and_live_board() {
    let temp = TempDir::new();
    let reference = Board::load(0);
    let board = reference.clone().attempt(&"R".to_owned()).unwrap();
    let config = McpConfig {
        enabled: true,
        host: "127.0.0.1".into(),
        port: 0,
    };
    let mut runtime = McpRuntime::new();
    runtime
        .start(
            config.clone(),
            McpInit {
                cube: 0,
                puzzle: "3x3".into(),
                reference: reference.clone(),
                board,
                notes_path: temp.path().join("notes.db"),
            },
        )
        .unwrap();
    let addr = runtime.local_addr().unwrap();
    assert_eq!(
        runtime.endpoint().as_deref(),
        Some(format!("http://{addr}/mcp").as_str())
    );
    let port = addr.port();

    // Standard MCP handshake and notification.
    let init = rpc(
        port,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"}
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "cubex");
    assert_eq!(
        init["result"]["capabilities"]["tools"]["listChanged"],
        false
    );
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("twist(axis,region,degrees)")
    );
    let notification = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let (status, body) = http(port, "POST", "/mcp", &notification.to_string(), None);
    assert_eq!(status, 202);
    assert_eq!(body, Value::Null);

    // tools/list is generated from the same registry used by cubex-agent.
    let listed = rpc(port, "tools/list", json!({}));
    let mcp_tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(mcp_tools.len(), tools::list().len());
    for (exposed, spec) in mcp_tools.iter().zip(tools::list().iter()) {
        assert_eq!(exposed["name"], spec.name);
        assert_eq!(exposed["description"], spec.mcp_description());
        assert_eq!(exposed["inputSchema"], spec.input_schema());
    }
    let twist = mcp_tools
        .iter()
        .find(|tool| tool["name"] == "twist")
        .unwrap();
    assert_eq!(twist["inputSchema"]["required"], json!(["axis", "region"]));
    let face = mcp_tools
        .iter()
        .find(|tool| tool["name"] == "face")
        .unwrap();
    assert_eq!(
        face["inputSchema"]["properties"]["side"]["enum"],
        json!([-1, 1])
    );

    // Observation returns text receipt and a decodable PNG image.
    let look = call_tool(port, "look", json!({}));
    assert_eq!(look["isError"], false);
    assert_eq!(look["structuredContent"]["receipt"]["outcome"], Value::Null);
    let content = look["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    let receipt: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["solved"], false);
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/png");
    let png = base64::engine::general_purpose::STANDARD
        .decode(content[1]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

    // Twist the live board through the shared tool path; classic 3x3 refreshes
    // the six-face sheet and queues the new board for the simulator UI.
    let twist = call_tool(
        port,
        "twist",
        json!({"axis": "A", "region": 1, "degrees": -90,"image":true}),
    );
    assert_eq!(twist["isError"], false);
    let receipt: Value =
        serde_json::from_str(twist["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["outcome"], "applied");
    assert_eq!(receipt["solved"], true);
    assert_eq!(twist["structuredContent"]["view"]["op"], "sheet");
    assert_eq!(twist["structuredContent"]["changed"], true);
    assert!(
        twist["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["type"] == "image")
    );
    let shared = runtime.shared().unwrap();
    let plain = call_tool(port, "twist", json!({"axis":"A","region":1,"degrees":90}));
    assert_eq!(plain["content"].as_array().unwrap().len(), 1);
    assert_eq!(plain["structuredContent"]["changed"], true);
    let sheet = call_tool(port, "sheet", json!({"mode":"text"}));
    assert_eq!(sheet["content"].as_array().unwrap().len(), 1);
    let data = &sheet["structuredContent"]["receipt"];
    assert_eq!(data["faces"]["U"], json!(["WWG", "WWG", "WWG"]));
    assert_eq!(data["faces"]["B"], json!(["WBB", "WBB", "WBB"]));
    assert_eq!(data["edges"]["D"], json!(["F", "R", "B", "L"]));
    assert_eq!(data["edges"]["L"], json!(["U", "F", "D", "B"]));
    let image = call_tool(port, "sheet", json!({"mode":"image"}));
    assert!(image["structuredContent"]["receipt"].get("faces").is_none());
    let both = call_tool(port, "sheet", json!({}));
    assert_eq!(both["content"][1]["data"], image["content"][1]["data"]);
    assert_eq!(both["structuredContent"]["receipt"], *data);
    let (turn, pending) = shared.lock().unwrap().poll_ui_turn().unwrap();
    assert_eq!(turn.as_deref(), Some("R'"));
    let (turn, next) = shared.lock().unwrap().poll_ui_turn().unwrap();
    assert_eq!(turn.as_deref(), Some("R"));
    assert!(!next.is_solved());
    call_tool(port, "twist", json!({"axis":"A","region":1,"degrees":-90}));
    assert!(shared.lock().unwrap().poll_ui_board().unwrap().is_solved());
    assert!(pending.is_solved());
    assert!(runtime.error().is_none());

    let l = json!({"axis":"A","region":3,"steps":-1});
    let undo = json!({"axis":"A","region":3,"degrees":90});
    let invalid = json!({"axis":"A","region":3,"degrees":45});
    for moves in [vec![], vec![l.clone(); 9]] {
        assert_eq!(
            call_tool(port, "sequence", json!({"moves":moves}))["isError"],
            true
        );
    }
    let partial = call_tool(port, "sequence", json!({"moves":[l,invalid,undo]}));
    assert_eq!(partial["isError"], true);
    let receipt = &partial["structuredContent"]["receipt"];
    assert_eq!(receipt["executed"], 1);
    assert_eq!(receipt["failed_at"], 2);
    assert_eq!(receipt["skipped"], 1);
    assert_eq!(partial["content"].as_array().unwrap().len(), 1);
    let batch = call_tool(
        port,
        "sequence",
        json!({"moves":[l,undo,undo,l],"image":true}),
    );
    assert_eq!(batch["structuredContent"]["receipt"]["executed"], 3);
    assert_eq!(batch["structuredContent"]["receipt"]["solved"], true);
    assert_eq!(batch["content"].as_array().unwrap().len(), 2);
    for expected in ["L", "L", "L'", "L'"] {
        let (turn, _) = shared.lock().unwrap().poll_ui_turn().unwrap();
        assert_eq!(turn.as_deref(), Some(expected));
    }
    assert!(shared.lock().unwrap().poll_ui_turn().is_none());

    // Notes use the same Notebook implementation and scoping semantics.
    let created = call_tool(
        port,
        "note_create",
        json!({
            "title": "grip",
            "summary": "when stuck",
            "content": "turn the front layer",
            "scope": "puzzle",
            "pinned": true
        }),
    );
    let receipt: Value =
        serde_json::from_str(created["content"][0]["text"].as_str().unwrap()).unwrap();
    let saved = receipt["saved"].as_i64().unwrap();
    let read = call_tool(port, "note_read", json!({"id": saved}));
    assert_eq!(read["isError"], false);
    let receipt: Value =
        serde_json::from_str(read["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["content"], "turn the front layer");
    let error = call_tool(port, "note_read", json!({"id": saved + 100}));
    assert_eq!(error["isError"], true);

    // Resources expose the internal prompt and live puzzle state.
    let resources = rpc(port, "resources/list", json!({}));
    let uris = resources["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|resource| resource["uri"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(uris.contains(&"cubex://agent/instructions"));
    assert!(uris.contains(&"cubex://puzzle/current"));
    let instructions = rpc(
        port,
        "resources/read",
        json!({"uri": "cubex://agent/instructions"}),
    );
    assert!(
        instructions["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("note_read(id)")
    );
    let current = rpc(
        port,
        "resources/read",
        json!({"uri": "cubex://puzzle/current"}),
    );
    let state: Value =
        serde_json::from_str(current["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state, json!({"puzzle": "3x3", "cube": 0, "solved": true}));

    // A local UI change syncs into the same observation table.
    let ui_board = reference.clone().attempt(&"U".to_owned()).unwrap();
    {
        let mut guard = shared.lock().unwrap();
        guard.sync_from_ui(0, "3x3", &reference, ui_board).unwrap();
        assert!(!guard.is_solved());
    }
    let look = call_tool(port, "look", json!({}));
    let receipt: Value =
        serde_json::from_str(look["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["solved"], false);

    // Unknown tools and untrusted browser origins are rejected.
    let unknown = rpc(port, "tools/call", json!({"name": "turn", "arguments": {}}));
    assert_eq!(unknown["error"]["code"], -32602);
    let (status, _) = http(
        port,
        "POST",
        "/mcp",
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string(),
        Some("https://evil.example"),
    );
    assert_eq!(status, 403);
    let (status, health) = http(port, "GET", "/health", "", None);
    assert_eq!(status, 200);
    assert_eq!(health["ok"], true);
    assert_eq!(health["solved"], false);

    let puppet = Board::load(1);
    let start = puppet.attempt(&"u".to_owned()).unwrap();
    let mut blocked = false;
    for axis in ["A", "B", "C"] {
        for region in [1, 2] {
            shared
                .lock()
                .unwrap()
                .sync_from_ui(1, "puppet", &puppet, start.clone())
                .unwrap();
            let step = json!({"axis":axis,"region":region,"degrees":90});
            let trial = call_tool(port, "sequence", json!({"moves":[step,step]}));
            let receipt = &trial["structuredContent"]["receipt"];
            if receipt["outcome"] == "blocked" && receipt["failed_at"] == 1 {
                assert_eq!(receipt["skipped"], 1);
                assert_eq!(trial["structuredContent"]["changed"], false);
                assert!(shared.lock().unwrap().poll_ui_turn().is_none());
                blocked = true;
            }
        }
    }
    assert!(blocked);
    runtime.mark_stopped(&config);
    assert!(!runtime.is_running());
    assert!(runtime.endpoint().is_none());
}
