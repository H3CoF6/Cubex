use base64::Engine as _;
use cubex::agent::{
    LiveEvent, LiveHooks, Notebook, Player, StreamEvent, parse, run, run_live, scramble,
    thinking_enabled,
};
use cubex::observation::Table;
use rusqlite::Connection;
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "cubex-agent-test-{}-{:016x}",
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

fn map(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn create(scope: &str, pinned: bool) -> Map<String, Value> {
    map(json!({
        "op": "note_create",
        "scope": scope,
        "title": "grips",
        "summary": "when stuck",
        "content": "private body",
        "pinned": pinned,
    }))
}

fn reply(content: &str, finish: &str) -> Value {
    json!({
        "choices": [{
            "message": {"content": content},
            "finish_reason": finish,
        }],
        "usage": {"prompt_tokens": 20, "completion_tokens": 10},
    })
}

#[test]
fn damaged_memo_rejects_the_entire_batch() {
    for memo in ["���试", r"\ufffd"] {
        let reply =
            json!({"memo":"正常","actions":[{"op":"twist","axis":"D","region":1,"steps":1}]});
        let content = reply.to_string().replace("正常", memo);
        assert!(parse(&content).unwrap_err().contains("U+FFFD"));
    }
    let valid = r#"{"memo":"角塊已復原，檢查下一層","actions":[{"op":"look"}]}"#;
    assert_eq!(parse(valid).unwrap().0, "角塊已復原，檢查下一層");
}

#[test]
fn scopes_and_bookmarks_survive_reopening() {
    let temp = TempDir::new();
    let path = temp.path().join("test.db");
    let (game, cube, shared) = {
        let db = Connection::open(&path).unwrap();
        let notes = Notebook::new(db, "3x3", "first").unwrap();
        let game = notes.apply(&create("game", false)).unwrap()["saved"]
            .as_i64()
            .unwrap();
        let cube = notes.apply(&create("puzzle", false)).unwrap()["saved"]
            .as_i64()
            .unwrap();
        let shared = notes.apply(&create("global", false)).unwrap()["saved"]
            .as_i64()
            .unwrap();
        notes
            .apply(&map(json!({
                "op": "note_update",
                "id": cube,
                "pinned": true,
                "content": "revised",
            })))
            .unwrap();
        (game, cube, shared)
    };
    let later = {
        let db = Connection::open(&path).unwrap();
        Notebook::new(db, "3x3", "second").unwrap()
    };
    let index = later.index(0).unwrap();
    let ids = index["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["id"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![cube, shared]);
    assert_eq!(index["notes"][0]["content"], "revised");
    let other = {
        let db = Connection::open(&path).unwrap();
        Notebook::new(db, "puppet", "third").unwrap()
    };
    assert_eq!(
        other.index(0).unwrap()["notes"].as_array().unwrap().len(),
        1
    );
    assert_eq!(other.index(0).unwrap()["notes"][0].get("content"), None);
    assert_eq!(
        other
            .apply(&map(json!({"op": "note_read", "id": shared})))
            .unwrap()["content"],
        "private body"
    );
    assert!(
        later
            .apply(&map(json!({"op": "note_read", "id": game})))
            .is_err()
    );
    assert!(
        other
            .apply(&map(json!({"op": "note_delete", "id": cube})))
            .is_err()
    );
    later
        .apply(&map(json!({"op": "note_delete", "id": cube})))
        .unwrap();
    assert_eq!(later.index(0).unwrap()["total"], 1);
}

#[test]
fn logged_inputs_and_outputs_and_early_stop() {
    let temp = TempDir::new();
    let notes = Notebook::new(
        Connection::open(temp.path().join("test.db")).unwrap(),
        "3x3",
        "first",
    )
    .unwrap();
    let table = Table::new("3x3", 512, &["R".to_owned()]).unwrap();
    let mut player = Player::new(table, notes, "3x3", temp.path().to_path_buf()).unwrap();
    let create = map(json!({
        "op": "note_create",
        "scope": "puzzle",
        "title": "grips",
        "summary": "when stuck",
        "content": "private body",
        "pinned": false,
    }));
    let read = map(json!({"op": "note_read", "id": 1}));
    let twist = map(json!({"op": "twist", "axis": "A", "region": 1, "degrees": -90}));
    let mut answers = VecDeque::from([
        reply("partial", "length"),
        reply("malformed", "stop"),
        reply(
            &json!({"memo": "notes", "actions": [create, read]}).to_string(),
            "stop",
        ),
        reply(
            &json!({"memo": "solve", "actions": [twist.clone(), twist]}).to_string(),
            "stop",
        ),
    ]);
    let mut requests: Vec<Value> = Vec::new();
    let mut count = 0usize;
    let result = run(
        &mut player,
        |request| {
            requests.push(request.clone());
            count += 1;
            let log = temp
                .path()
                .join(format!("{:03}", count))
                .join("request.json");
            let saved: Value = serde_json::from_str(&fs::read_to_string(log).unwrap()).unwrap();
            assert_eq!(&saved, request);
            answers.pop_front().ok_or_else(|| "no answer".to_owned())
        },
        80,
        16384,
    )
    .unwrap();
    assert_eq!(
        (
            result["status"].as_str().unwrap(),
            result["calls"].as_i64().unwrap(),
            result["applied"].as_i64().unwrap()
        ),
        ("solved", 4, 1)
    );
    assert_eq!(result["usage"]["prompt_tokens"], 80);
    assert_eq!(result["usage"]["completion_tokens"], 40);
    let second: Value =
        serde_json::from_str(&fs::read_to_string(temp.path().join("002/response.json")).unwrap())
            .unwrap();
    assert_eq!(second, reply("malformed", "stop"));
    assert_eq!(requests.len(), 4);
    let last = requests.last().unwrap();
    let content = last["messages"][1]["content"].as_array().unwrap();
    let text = content[0]["text"].as_str().unwrap();
    let state: Value = serde_json::from_str(text).unwrap();
    assert_eq!(
        state["feedback"].as_array().unwrap().last().unwrap()["content"],
        "private body"
    );
    assert!(state["notebook"]["notes"][0].get("content").is_none());
    assert!(!text.contains("setup"));
    assert!(!text.contains("frames/"));
    let url = content[1]["image_url"]["url"].as_str().unwrap();
    let encoded = url.split_once(',').unwrap().1;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    assert_eq!(
        decoded,
        fs::read(temp.path().join("frames/0001.png")).unwrap()
    );
    let events: Value =
        serde_json::from_str(&fs::read_to_string(temp.path().join("004/events.json")).unwrap())
            .unwrap();
    let events = events.as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["receipt"]["solved"], true);
}

#[test]
fn no_host_commands_and_hard_budget() {
    let temp = TempDir::new();
    let notes = Notebook::new(
        Connection::open(temp.path().join("test.db")).unwrap(),
        "3x3",
        "first",
    )
    .unwrap();
    let table = Table::new("3x3", 512, &["R".to_owned()]).unwrap();
    let mut player = Player::new(table, notes, "3x3", temp.path().to_path_buf()).unwrap();
    let initial = player.image().to_owned();
    let content = json!({
        "actions": [
            {"op": "turn", "name": "R'"},
            {"op": "note_delete", "id": 1}
        ]
    })
    .to_string();
    let result = run(&mut player, |_| Ok(reply(&content, "stop")), 10, 16384).unwrap();
    assert_eq!(result["status"], "budget");
    assert_eq!(result["calls"], 1);
    assert_eq!(result["actions"], 1);
    assert_eq!(player.image(), initial);
}

#[test]
fn scramble_matches_python_reference() {
    assert_eq!(scramble(5, Some(0)), vec!["D", "B'", "D'", "R'", "U2"]);
    assert_eq!(scramble(5, Some(1)), vec!["R'", "D'", "B", "L", "B2"]);
    assert_eq!(scramble(5, Some(42)), vec!["F", "U", "R2", "D", "R"]);
}

#[test]
fn parse_limits_actions_and_memo() {
    assert!(parse("{\"actions\":[]}").is_err());
    let nine = json!({
        "actions": (0..9).map(|_| json!({"op": "look"})).collect::<Vec<_>>()
    })
    .to_string();
    assert!(parse(&nine).is_err());
    assert!(
        parse(&json!({"memo": "a".repeat(201), "actions": [{"op": "look"}]}).to_string()).is_err()
    );
    assert_eq!(
        parse(&json!({"memo": "a".repeat(200), "actions": [{"op": "look"}]}).to_string())
            .unwrap()
            .0
            .len(),
        200
    );
}

#[test]
fn completion_uses_deepseek_shape_and_redacts_key() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut data = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut header_end = None;
        let mut content_length = 0usize;
        loop {
            let read = stream.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            if header_end.is_none()
                && let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n")
            {
                header_end = Some(position + 4);
                let headers = String::from_utf8_lossy(&data[..position]);
                for line in headers.lines() {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_length = value.trim().parse().unwrap();
                    }
                }
            }
            if let Some(end) = header_end
                && data.len() >= end + content_length
            {
                break;
            }
        }
        let text = String::from_utf8_lossy(&data);
        assert!(text.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(
            text.to_ascii_lowercase()
                .contains("authorization: bearer secret")
        );
        assert!(text.contains("\"thinking\":{\"type\":\"enabled\"}"));
        assert!(text.contains("\"stream\":true"));
        assert!(text.contains("\"include_usage\":true"));
        let body = r#"{"choices":[{"message":{"content":"secret"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });
    let request = json!({
        "model": "deepseek-flash",
        "thinking": {"type": "enabled"},
        "max_tokens": 10,
        "messages": [],
    });
    let response =
        cubex::agent::complete_at(&request, "secret", &format!("http://{address}")).unwrap();
    server.join().unwrap();
    assert_eq!(response["choices"][0]["message"]["content"], "[redacted]");
}

#[test]
fn completion_streams_deltas_and_usage_incrementally() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (first_seen_tx, first_seen_rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut data = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut header_end = None;
        let mut content_length = 0usize;
        loop {
            let read = stream.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            if header_end.is_none()
                && let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n")
            {
                header_end = Some(position + 4);
                let headers = String::from_utf8_lossy(&data[..position]);
                for line in headers.lines() {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_length = value.trim().parse().unwrap();
                    }
                }
            }
            if let Some(end) = header_end
                && data.len() >= end + content_length
            {
                break;
            }
        }
        let text = String::from_utf8_lossy(&data);
        assert!(text.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(text.contains("\"stream\":true"));
        assert!(text.contains("\"include_usage\":true"));
        let first = b": heartbeat\n\ndata: {\"choices\":[{\"delta\":{\"role\":\"assistant\"},\"finish_reason\":null}],\"usage\":null}\n\ndata: {\"choices\":[{\"delta\":{\"reasoning_content\":\"first \"},\"finish_reason\":null}],\"usage\":null}\n\n";
        let rest = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"層secret\"},\"finish_reason\":null}],\"usage\":null}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"{\\\"actions\\\":[]}\"},\"finish_reason\":null}],\"usage\":null}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":5}}\n\ndata: [DONE]\n\n";
        // Split the first Chinese character across writes before the callback.
        let split = rest.find('層').unwrap() + 1;
        let rest = rest.as_bytes();
        let mut packet = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            first.len() + rest.len()
        )
        .into_bytes();
        packet.extend_from_slice(first);
        packet.extend_from_slice(&rest[..split]);
        stream.write_all(&packet).unwrap();
        stream.flush().unwrap();
        // If the client buffers the whole response before parsing, this blocks.
        first_seen_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        stream.write_all(&rest[split..]).unwrap();
    });
    let request = json!({
        "model": "deepseek-flash",
        "thinking": {"type": "enabled"},
        "max_tokens": 10,
        "messages": [],
    });
    let mut events = Vec::new();
    let response = cubex::agent::complete_stream_at(
        &request,
        "secret",
        &format!("http://{address}/v1"),
        |event| {
            if matches!(&event, StreamEvent::Reasoning(text) if text == "first ") {
                let _ = first_seen_tx.send(());
            }
            events.push(event);
        },
    )
    .unwrap();
    server.join().unwrap();
    assert_eq!(
        response["choices"][0]["message"]["content"],
        "{\"actions\":[]}"
    );
    assert_eq!(
        response["choices"][0]["message"]["reasoning_content"],
        "first 層[redacted]"
    );
    assert_eq!(response["choices"][0]["finish_reason"], "stop");
    assert_eq!(response["usage"]["prompt_tokens"], 12);
    assert_eq!(response["usage"]["completion_tokens"], 5);
    assert_eq!(
        events,
        vec![
            StreamEvent::Reasoning("first ".into()),
            StreamEvent::Reasoning("層[redacted]".into()),
            StreamEvent::Content("{\"actions\":[]}".into()),
            StreamEvent::Usage {
                prompt_tokens: 12,
                completion_tokens: 5,
            },
        ]
    );
}

#[test]
fn live_run_emits_thinking_deltas_and_cumulative_usage() {
    let temp = TempDir::new();
    let notes = Notebook::new(
        Connection::open(temp.path().join("test.db")).unwrap(),
        "3x3",
        "first",
    )
    .unwrap();
    let table = Table::new("3x3", 512, &["R".to_owned()]).unwrap();
    let mut player = Player::new(table, notes, "3x3", temp.path().to_path_buf()).unwrap();
    let content = json!({
        "actions": [{"op": "twist", "axis": "A", "region": 1, "degrees": -90}]
    })
    .to_string();
    let answer_content = content.clone();
    let mut messages = || Vec::new();
    let cancelled = || false;
    let mut events = Vec::new();
    let mut ask =
        move |_request: &Value, on_stream: &mut dyn FnMut(StreamEvent)| -> Result<Value, String> {
            on_stream(StreamEvent::Reasoning("think ".into()));
            on_stream(StreamEvent::Reasoning("more".into()));
            on_stream(StreamEvent::Content(answer_content.clone()));
            on_stream(StreamEvent::Usage {
                prompt_tokens: 20,
                completion_tokens: 10,
            });
            Ok(json!({
                "choices": [{
                    "message": {"content": answer_content},
                    "finish_reason": "stop",
                }],
                "usage": {"prompt_tokens": 20, "completion_tokens": 10},
            }))
        };
    let mut emit = |event: LiveEvent| events.push(event);
    let mut hooks = LiveHooks {
        cancelled: &cancelled,
        messages: &mut messages,
        emit: &mut emit,
        ask: &mut ask,
    };
    let result = run_live(&mut player, &mut hooks, 100, 100).unwrap();
    assert_eq!(result["calls"], 1);
    assert_eq!(result["applied"], 1);
    assert_eq!(result["usage"]["prompt_tokens"], 20);
    assert_eq!(result["usage"]["completion_tokens"], 10);
    let thinking: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            LiveEvent::Thinking(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(thinking, vec!["think ", "more"]);
    let usages: Vec<(i64, i64)> = events
        .iter()
        .filter_map(|event| match event {
            LiveEvent::Usage {
                prompt_tokens,
                completion_tokens,
            } => Some((*prompt_tokens, *completion_tokens)),
            _ => None,
        })
        .collect();
    assert_eq!(usages, vec![(20, 10)]);
}

#[test]
fn player_request_applies_reasoning_setting() {
    let temp = TempDir::new();
    let cases: [(Option<&str>, &str, Option<&str>); 5] = [
        (None, "enabled", None),
        (Some("off"), "disabled", Some("none")),
        (Some("low"), "enabled", Some("low")),
        (Some("high"), "enabled", Some("high")),
        (Some("max"), "enabled", Some("max")),
    ];
    for (index, (reasoning, thinking, effort)) in cases.into_iter().enumerate() {
        let notes = Notebook::new(
            Connection::open(temp.path().join(format!("reasoning-{index}.db"))).unwrap(),
            "3x3",
            "first",
        )
        .unwrap();
        let table = Table::new("3x3", 512, &["R".to_owned()]).unwrap();
        let run_dir = temp.path().join(format!("reasoning-{index}"));
        let mut player = Player::new(table, notes, "3x3", run_dir).unwrap();
        player.reasoning = reasoning.map(str::to_owned);
        let content = json!({"actions": [{"op": "look"}]}).to_string();
        let mut checked = false;
        run(
            &mut player,
            |request| {
                assert_eq!(request["thinking"]["type"], thinking);
                assert_eq!(
                    request.get("reasoning_effort").and_then(Value::as_str),
                    effort
                );
                checked = true;
                Ok(reply(&content, "stop"))
            },
            Some(1i64),
            None::<i64>,
        )
        .unwrap();
        assert!(checked);
    }
}

#[test]
fn reasoning_off_disables_thinking() {
    assert!(thinking_enabled(None));
    assert!(thinking_enabled(Some("low")));
    assert!(!thinking_enabled(Some("off")));
    assert!(!thinking_enabled(Some(" Disabled ")));
    assert!(!thinking_enabled(Some("none")));
}

#[test]
fn completion_falls_back_from_https_loopback_to_plain_http() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let body = r#"{"choices":[{"message":{"content":"local"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}}"#;
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );

        // The configured URL uses https://, but the local server speaks HTTP.
        let (mut tls_attempt, _) = listener.accept().unwrap();
        tls_attempt
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut hello = [0u8; 1024];
        let _ = tls_attempt.read(&mut hello);
        tls_attempt.write_all(reply.as_bytes()).unwrap();
        drop(tls_attempt);

        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut data = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut header_end = None;
        let mut content_length = 0usize;
        loop {
            let read = stream.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            data.extend_from_slice(&buffer[..read]);
            if header_end.is_none()
                && let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n")
            {
                header_end = Some(position + 4);
                let headers = String::from_utf8_lossy(&data[..position]);
                for line in headers.lines() {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_length = value.trim().parse().unwrap();
                    }
                }
            }
            if let Some(end) = header_end
                && data.len() >= end + content_length
            {
                break;
            }
        }
        let text = String::from_utf8_lossy(&data);
        assert!(text.starts_with("POST /v1/chat/completions HTTP/1.1"));
        stream.write_all(reply.as_bytes()).unwrap();
    });
    let request = json!({
        "model": "deepseek-flash",
        "thinking": {"type": "enabled"},
        "max_tokens": 10,
        "messages": [],
    });
    let response =
        cubex::agent::complete_at(&request, "secret", &format!("https://{address}/v1")).unwrap();
    server.join().unwrap();
    assert_eq!(response["choices"][0]["message"]["content"], "local");
}
