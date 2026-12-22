//! Headless visual puzzle agent. The host owns the session; the model only
//! receives filtered observations, receipts and its own scoped notes.
mod cli;
mod notes;
pub mod toolbox;
pub mod tools;

pub use cli::main as cli_main;
pub use notes::Notebook;
pub use toolbox::{ToolResponse, Toolbox};

use crate::Board;
use crate::observation::Table;
use crate::research::ResearchLimits;
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
pub const DEFAULT_MODEL: &str = "deepseek-flash";

const RETRY: &str = "请尽快给出下一步 JSON，之后还有机会看图调整。";
const ROUND_ACTION_LIMIT: usize = 8;
const FEEDBACK_HISTORY_BYTES: usize = 4_500;
const FEEDBACK_HISTORY_ROUNDS: i64 = 6;
const STALL_ROUNDS: u32 = 6;

/// Whether a reasoning setting keeps the model's thinking mode on.
pub fn thinking_enabled(reasoning: Option<&str>) -> bool {
    !matches!(
        reasoning
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("off" | "none" | "disabled")
    )
}

/// DeepSeek uses `thinking.type` for the toggle and `reasoning_effort` for
/// the level. The effort value still passes through unchanged so other
/// OpenAI-compatible endpoints can interpret it.
fn apply_reasoning(request: &mut Value, reasoning: Option<&str>) {
    match reasoning
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("off" | "none" | "disabled") => {
            request["thinking"] = json!({"type": "disabled"});
            request["reasoning_effort"] = json!("none");
        }
        Some(level) => {
            request["thinking"] = json!({"type": "enabled"});
            request["reasoning_effort"] = json!(level);
        }
        None => {
            request["thinking"] = json!({"type": "enabled"});
        }
    }
}

fn save(path: &Path, data: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    text.push('\n');
    fs::write(path, text).map_err(|e| e.to_string())
}

pub fn parse(content: &str) -> Result<(String, Vec<Map<String, Value>>), String> {
    let value: Value = serde_json::from_str(content).map_err(|e| e.to_string())?;
    let object = value
        .as_object()
        .ok_or_else(|| "expected JSON with actions array".to_owned())?;
    let actions = object
        .get("actions")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected JSON with actions array".to_owned())?;
    if actions.is_empty() || actions.len() > ROUND_ACTION_LIMIT {
        return Err(format!("expected 1..{ROUND_ACTION_LIMIT} actions"));
    }
    let memo = match object.get("memo") {
        None => String::new(),
        Some(Value::String(memo)) if memo.contains(char::REPLACEMENT_CHARACTER) => {
            return Err("memo contains U+FFFD replacement characters, resend intact text".into());
        }
        Some(Value::String(memo)) if memo.chars().count() <= 200 => memo.clone(),
        Some(_) => return Err("memo must be at most 200 characters".into()),
    };
    let mut result = Vec::with_capacity(actions.len());
    for action in actions {
        let map = action
            .as_object()
            .ok_or_else(|| "each action needs an op string".to_owned())?;
        if !matches!(map.get("op"), Some(Value::String(_))) {
            return Err("each action needs an op string".into());
        }
        result.push(map.clone());
    }
    Ok((memo, result))
}

struct PyRandom {
    mt: [u32; 624],
    index: usize,
}

impl PyRandom {
    fn new_seed(seed: i128) -> Self {
        let mut key = Vec::new();
        let mut n = seed.unsigned_abs();
        if n == 0 {
            key.push(0);
        } else {
            while n > 0 {
                key.push((n & 0xffff_ffff) as u32);
                n >>= 32;
            }
        }
        let mut random = Self {
            mt: [0; 624],
            index: 624,
        };
        random.init_genrand(19650218);
        let mut i = 1usize;
        let mut j = 0usize;
        let mut k = 624usize.max(key.len());
        while k > 0 {
            random.mt[i] = (random.mt[i]
                ^ (random.mt[i - 1] ^ (random.mt[i - 1] >> 30)).wrapping_mul(1664525))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                random.mt[0] = random.mt[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        let mut k = 623usize;
        while k > 0 {
            random.mt[i] = (random.mt[i]
                ^ (random.mt[i - 1] ^ (random.mt[i - 1] >> 30)).wrapping_mul(1566083941))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                random.mt[0] = random.mt[623];
                i = 1;
            }
            k -= 1;
        }
        random.mt[0] = 0x8000_0000;
        random.index = 624;
        random
    }

    fn init_genrand(&mut self, seed: u32) {
        self.mt[0] = seed;
        for i in 1..624 {
            self.mt[i] = 1812433253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.index = 624;
    }

    fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            for i in 0..624 {
                let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7fff_ffff);
                let mut mag = y >> 1;
                if y & 1 != 0 {
                    mag ^= 0x9908_b0df;
                }
                self.mt[i] = self.mt[(i + 397) % 624] ^ mag;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    fn getrandbits(&mut self, bits: u32) -> u32 {
        if bits == 0 {
            0
        } else {
            self.next_u32() >> (32 - bits)
        }
    }

    fn randbelow(&mut self, n: u32) -> u32 {
        let bits = 32 - n.leading_zeros();
        loop {
            let r = self.getrandbits(bits);
            if r < n {
                return r;
            }
        }
    }

    fn choice<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.randbelow(values.len() as u32) as usize]
    }
}

pub fn scramble(length: usize, seed: Option<i128>) -> Vec<String> {
    let mut random = PyRandom::new_seed(seed.unwrap_or_else(|| fastrand::u128(..) as i128));
    let mut result = Vec::with_capacity(length);
    let mut previous: Option<&str> = None;
    for _ in 0..length {
        let axes = ["RL", "UD", "FB"]
            .into_iter()
            .filter(|axis| Some(*axis) != previous)
            .collect::<Vec<_>>();
        let axis = random.choice(&axes);
        let letters = axis.chars().collect::<Vec<_>>();
        let letter = random.choice(&letters);
        let suffix = random.choice(&["", "'", "2"]);
        result.push(format!("{letter}{suffix}"));
        previous = Some(axis);
    }
    result
}

fn api_endpoint(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/v1") || base.ends_with("/v3") {
        format!("{base}/chat/completions")
    } else {
        format!("{base}/v1/chat/completions")
    }
}

/// Local OpenAI-compatible servers are commonly plain HTTP. If an https://
/// loopback URL hits a plaintext server, TLS reports InvalidContentType before
/// the request is sent, so retrying over HTTP is safe.
fn loopback_http_fallback(endpoint: &str) -> Option<String> {
    let rest = endpoint.strip_prefix("https://")?;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    let host = if let Some(after) = host_port.strip_prefix('[') {
        after.split_once(']')?.0
    } else {
        host_port.split(':').next().unwrap_or(host_port)
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let is_loopback = host == "localhost"
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback());
    is_loopback.then(|| format!("http://{rest}"))
}

fn plaintext_tls_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("invalidcontenttype")
        || lower.contains("wrong version number")
        || lower.contains("corrupt message")
}

fn connection_error(endpoint: &str, message: &str) -> String {
    if plaintext_tls_error(message) {
        let suggestion = endpoint
            .strip_prefix("https://")
            .map(|rest| format!("http://{rest}"))
            .unwrap_or_else(|| endpoint.to_owned());
        return format!(
            "{message} — TLS handshake with {endpoint} failed. If this is a plain HTTP endpoint, change the URL to {suggestion}"
        );
    }
    format!("{message} ({endpoint})")
}

pub fn complete(request: &Value, key: &str) -> Result<Value, String> {
    complete_at(request, key, DEFAULT_BASE_URL)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// Incremental reasoning/thinking text.
    Reasoning(String),
    /// Incremental assistant content text.
    Content(String),
    /// Token usage reported by the completion chunk.
    Usage {
        prompt_tokens: i64,
        completion_tokens: i64,
    },
}

#[derive(Default)]
struct StreamAssembly {
    content: String,
    reasoning: String,
    finish_reason: Option<Value>,
    usage: Option<Value>,
    role: String,
}

fn apply_stream_chunk(
    data: &str,
    key: &str,
    state: &mut StreamAssembly,
    on_event: &mut dyn FnMut(StreamEvent),
) -> Result<bool, String> {
    if data.trim() == "[DONE]" {
        return Ok(true);
    }
    let redacted = data.replace(key, "[redacted]");
    let value: Value =
        serde_json::from_str(&redacted).map_err(|e| format!("invalid stream chunk: {e}"))?;
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| error.to_string());
        return Err(format!("stream error: {message}"));
    }
    if let Some(usage) = value.get("usage").filter(|usage| usage.is_object()) {
        if let (Some(prompt), Some(completion)) = (
            usage.get("prompt_tokens").and_then(Value::as_i64),
            usage.get("completion_tokens").and_then(Value::as_i64),
        ) {
            on_event(StreamEvent::Usage {
                prompt_tokens: prompt,
                completion_tokens: completion,
            });
        }
        state.usage = Some(usage.clone());
    }
    if let Some(choice) = value.pointer("/choices/0") {
        let delta = choice.get("delta").or_else(|| choice.get("message"));
        if let Some(role) = delta
            .and_then(|delta| delta.get("role"))
            .and_then(Value::as_str)
            .filter(|role| !role.is_empty())
        {
            state.role = role.to_owned();
        }
        if let Some(finish) = choice.get("finish_reason").filter(|value| !value.is_null()) {
            if finish.is_string() {
                state.finish_reason = Some(finish.clone());
            } else {
                return Err("finish_reason must be a string".into());
            }
        }
        if let Some(delta) = delta {
            if let Some(text) = delta
                .get("reasoning_content")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .or_else(|| {
                    delta
                        .get("reasoning")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                })
            {
                state.reasoning.push_str(text);
                on_event(StreamEvent::Reasoning(text.to_owned()));
            }
            if let Some(text) = delta
                .get("content")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            {
                state.content.push_str(text);
                on_event(StreamEvent::Content(text.to_owned()));
            }
        }
    }
    Ok(false)
}

pub fn complete_at(request: &Value, key: &str, base_url: &str) -> Result<Value, String> {
    complete_stream_at(request, key, base_url, |_| {})
}

pub fn complete_stream_at<F>(
    request: &Value,
    key: &str,
    base_url: &str,
    mut on_event: F,
) -> Result<Value, String>
where
    F: FnMut(StreamEvent),
{
    let endpoint = api_endpoint(base_url);
    let mut payload = request.clone();
    {
        let object = payload
            .as_object_mut()
            .ok_or_else(|| "request must be a JSON object".to_owned())?;
        object.insert("stream".into(), Value::Bool(true));
        match object.get_mut("stream_options") {
            Some(Value::Object(options)) => {
                options.insert("include_usage".into(), Value::Bool(true));
            }
            _ => {
                object.insert("stream_options".into(), json!({"include_usage": true}));
            }
        }
    }
    let body = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(240)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    let send = |url: &str| {
        agent
            .post(url)
            .header("Authorization", format!("Bearer {key}"))
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream")
            .send(body.as_str())
    };
    let mut response = match send(&endpoint) {
        Ok(response) => response,
        Err(error) => {
            let message = error.to_string();
            if plaintext_tls_error(&message)
                && let Some(fallback) = loopback_http_fallback(&endpoint)
            {
                match send(&fallback) {
                    Ok(response) => response,
                    Err(fallback_error) => {
                        return Err(connection_error(&fallback, &fallback_error.to_string()));
                    }
                }
            } else {
                return Err(connection_error(&endpoint, &message));
            }
        }
    };
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_stream = content_type.contains("text/event-stream");
    if status != 200 || !is_stream {
        let raw = response
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .lossy_utf8(status != 200)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let raw = raw.replace(key, "[redacted]");
        if status != 200 {
            let preview = raw.chars().take(500).collect::<String>();
            return Err(format!("HTTP {status} {preview}"));
        }
        return serde_json::from_str(&raw).map_err(|e| e.to_string());
    }
    let mut reader = BufReader::new(
        response
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .reader(),
    );
    let mut state = StreamAssembly::default();
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("reading UTF-8 event stream: {e}"))?;
        if read == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let Some(rest) = line.strip_prefix("data:") else {
            continue;
        };
        let data = rest.strip_prefix(' ').unwrap_or(rest);
        if data.trim().is_empty() {
            continue;
        }
        if apply_stream_chunk(data, key, &mut state, &mut on_event)? {
            break;
        }
    }
    let mut message = Map::new();
    message.insert(
        "role".into(),
        Value::String(if state.role.is_empty() {
            "assistant".to_owned()
        } else {
            state.role
        }),
    );
    message.insert("content".into(), Value::String(state.content));
    if !state.reasoning.is_empty() {
        message.insert("reasoning_content".into(), Value::String(state.reasoning));
    }
    Ok(json!({
        "choices": [{
            "message": Value::Object(message),
            "finish_reason": state.finish_reason.unwrap_or(Value::Null),
        }],
        "usage": state.usage.unwrap_or(Value::Null),
    }))
}

/// Events sent from the live headless loop to a desktop view.
#[derive(Clone)]
pub enum LiveEvent {
    Board {
        board: Box<Board>,
        moves: Vec<String>,
        actions: i64,
        applied: i64,
        blocked: i64,
        solved: bool,
    },
    Say(String),
    /// Incremental reasoning text. Consecutive events append to one block.
    Thinking(String),
    /// Cumulative token usage for this instance so far.
    Usage {
        prompt_tokens: i64,
        completion_tokens: i64,
    },
    ToolCall {
        action: Value,
        receipt: Value,
    },
    Status {
        state: String,
        detail: String,
    },
    Error(String),
    Done(Value),
}

pub type LiveAsk<'a> = dyn FnMut(&Value, &mut dyn FnMut(StreamEvent)) -> Result<Value, String> + 'a;

/// Hooks used by the desktop to drive one live session.
pub struct LiveHooks<'a> {
    pub cancelled: &'a dyn Fn() -> bool,
    pub messages: &'a mut dyn FnMut() -> Vec<String>,
    pub emit: &'a mut dyn FnMut(LiveEvent),
    pub ask: &'a mut LiveAsk<'a>,
}

#[derive(Clone)]
struct FeedbackEntry {
    id: u64,
    round: i64,
    op: String,
    full: bool,
    value: Value,
}

#[derive(Clone)]
struct ReadCacheEntry {
    entry_id: u64,
    round: i64,
    fingerprint: u64,
}

pub struct Player {
    toolbox: Toolbox,
    run_dir: PathBuf,
    attempt: usize,
    system: String,
    recent: VecDeque<Value>,
    memo: String,
    feedback: Vec<FeedbackEntry>,
    earlier_feedback: Vec<FeedbackEntry>,
    read_cache: HashMap<String, ReadCacheEntry>,
    next_feedback_id: u64,
    round: i64,
    round_actions: u32,
    round_progress: bool,
    idle_rounds: u32,
    inbox: Vec<String>,
    pub actions: i64,
    pub applied: i64,
    pub blocked: i64,
    image: String,
    view: Value,
    pub model: String,
    pub reasoning: Option<String>,
    research: bool,
}

impl Player {
    pub fn new(
        table: Table,
        notes: Notebook,
        puzzle: &str,
        run_dir: PathBuf,
    ) -> Result<Self, String> {
        Self::new_with_mode(table, notes, puzzle, run_dir, false, None)
    }

    /// Create a player with research mode and its per-game workspace.
    pub fn new_research(
        table: Table,
        notes: Notebook,
        puzzle: &str,
        run_dir: PathBuf,
        limits: ResearchLimits,
    ) -> Result<Self, String> {
        Self::new_with_mode(table, notes, puzzle, run_dir, true, Some(limits))
    }

    fn new_with_mode(
        table: Table,
        notes: Notebook,
        puzzle: &str,
        run_dir: PathBuf,
        research: bool,
        limits: Option<ResearchLimits>,
    ) -> Result<Self, String> {
        fs::create_dir_all(run_dir.join("frames")).map_err(|e| e.to_string())?;
        let classic = puzzle == "3x3";
        let system = if research {
            tools::research_prompt(puzzle)
        } else {
            tools::prompt(puzzle)
        };
        let mut toolbox = Toolbox::new(table, notes, puzzle);
        if research {
            toolbox.enable_research(
                &run_dir,
                puzzle,
                limits.unwrap_or(ResearchLimits::default()),
            )?;
        }
        let mut player = Self {
            toolbox,
            run_dir,
            attempt: 0,
            system,
            recent: VecDeque::new(),
            memo: String::new(),
            feedback: Vec::new(),
            earlier_feedback: Vec::new(),
            read_cache: HashMap::new(),
            next_feedback_id: 0,
            round: 0,
            round_actions: 0,
            round_progress: false,
            idle_rounds: 0,
            inbox: Vec::new(),
            actions: 0,
            applied: 0,
            blocked: 0,
            image: String::new(),
            view: Value::Null,
            model: DEFAULT_MODEL.to_owned(),
            reasoning: None,
            research,
        };
        let initial = if classic {
            json!({"op": "sheet"})
        } else {
            json!({"op": "axes"})
        };
        let initial = initial
            .as_object()
            .ok_or_else(|| "internal command".to_owned())?
            .clone();
        player.record(&initial);
        Ok(player)
    }

    /// True when the research workspace tools and Lua runtime are enabled.
    pub fn research_enabled(&self) -> bool {
        self.research
    }

    /// Workspace root when research mode is enabled.
    pub fn workspace_dir(&self) -> Option<PathBuf> {
        self.toolbox
            .research()
            .map(|session| session.workspace_root().to_path_buf())
    }

    /// Share a cancellation flag with the Lua runtime.
    pub fn set_cancel(&mut self, cancel: Arc<AtomicBool>) {
        if let Some(session) = self.toolbox.research_mut() {
            session.set_cancel(cancel);
        }
    }

    pub fn image(&self) -> &str {
        &self.image
    }

    pub fn view(&self) -> &Value {
        &self.view
    }

    pub fn system(&self) -> &str {
        &self.system
    }

    pub fn thinking_enabled(&self) -> bool {
        thinking_enabled(self.reasoning.as_deref())
    }

    pub fn queue_message(&mut self, message: String) {
        self.inbox.push(message);
    }

    pub fn is_solved(&self) -> bool {
        self.toolbox.is_solved()
    }

    pub fn solved(&self) -> bool {
        self.is_solved()
    }

    /// Last research state export error, if the live state could not be saved.
    pub fn export_error(&self) -> Option<String> {
        self.toolbox
            .research()
            .and_then(|session| session.write_error())
            .map(str::to_owned)
    }

    /// Run one tool through the shared toolbox, persist its image and keep the
    /// player-visible view metadata in sync.
    fn record(&mut self, action: &Map<String, Value>) -> ToolResponse {
        let op = action
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let response = self.toolbox.apply(action);
        let mut receipt = response.receipt;
        if let Some(frame) = response.frame {
            self.attempt += 1;
            let relative = format!("frames/{:04}.png", self.attempt);
            if let Err(error) = fs::write(self.run_dir.join(&relative), &frame.png) {
                receipt = json!({"error": error.to_string()});
            } else {
                self.image = relative;
                self.view = response
                    .view
                    .unwrap_or_else(|| json!({"op": op, "solved": receipt.get("solved")}));
            }
        }
        ToolResponse {
            receipt,
            frame: None,
            view: Some(self.view.clone()),
            changed: response.changed,
        }
    }

    /// Start one model-request round and update the stall counter from the
    /// actions executed during the previous round.
    fn begin_round(&mut self) {
        if self.round > 0 && self.round_actions > 0 {
            if self.round_progress {
                self.idle_rounds = 0;
            } else {
                self.idle_rounds = self.idle_rounds.saturating_add(1);
            }
        }
        self.round_progress = false;
        self.round_actions = 0;
        self.round += 1;
    }

    /// Move the previous round's receipts into the rolling history before the
    /// next batch of actions starts.
    fn start_actions(&mut self) {
        let previous = std::mem::take(&mut self.feedback);
        self.earlier_feedback.extend(previous);
        self.age_feedback_history();
    }

    fn push_retry(&mut self, error: String) {
        self.push_feedback_entry("parse", json!({"error": error, "retry": RETRY}), true);
    }

    fn push_feedback_entry(&mut self, op: &str, mut value: Value, full: bool) -> u64 {
        if let Value::Object(fields) = &mut value {
            if !fields.contains_key("round") {
                fields.insert("round".into(), json!(self.round));
            }
            if !fields.contains_key("op") {
                fields.insert("op".into(), Value::String(op.to_owned()));
            }
        }
        let id = self.next_feedback_id;
        self.next_feedback_id += 1;
        self.feedback.push(FeedbackEntry {
            id,
            round: self.round,
            op: op.to_owned(),
            full,
            value,
        });
        id
    }

    fn age_feedback_history(&mut self) {
        let current = self.round;
        for entry in &mut self.earlier_feedback {
            if entry.full && entry.round + 1 < current {
                entry.value = compress_feedback(&entry.value, &entry.op, entry.round);
                entry.full = false;
            }
        }
        self.earlier_feedback
            .retain(|entry| entry.round + FEEDBACK_HISTORY_ROUNDS >= current);
        loop {
            if self.earlier_feedback.len() <= 1 {
                break;
            }
            let values: Vec<&Value> = self
                .earlier_feedback
                .iter()
                .map(|entry| &entry.value)
                .collect();
            let bytes = serde_json::to_string(&values)
                .map(|text| text.len())
                .unwrap_or(0);
            if bytes <= FEEDBACK_HISTORY_BYTES {
                break;
            }
            self.earlier_feedback.remove(0);
        }
        self.prune_read_cache();
    }

    fn prune_read_cache(&mut self) {
        let active: HashSet<u64> = self
            .feedback
            .iter()
            .chain(self.earlier_feedback.iter())
            .filter(|entry| entry.full)
            .map(|entry| entry.id)
            .collect();
        self.read_cache
            .retain(|_, cached| active.contains(&cached.entry_id));
    }

    fn full_feedback_active(&self, id: u64) -> bool {
        self.feedback
            .iter()
            .chain(self.earlier_feedback.iter())
            .any(|entry| entry.id == id && entry.full)
    }

    fn execute(&mut self, action: &Map<String, Value>) -> Value {
        let op = action
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        self.actions += 1;
        self.round_actions = self.round_actions.saturating_add(1);
        let response = self.record(action);
        let receipt = response.receipt;
        match receipt.get("outcome").and_then(Value::as_str) {
            Some("applied") => self.applied += 1,
            Some("blocked") => self.blocked += 1,
            _ => (),
        }
        if action_made_progress(&op, &receipt) {
            self.round_progress = true;
        }
        if let Some(spec) = tools::find_for(self.research, &op) {
            match spec.kind {
                tools::ToolKind::Note => {
                    self.push_feedback_entry(&op, receipt.clone(), true);
                }
                tools::ToolKind::Research => {
                    if is_cacheable_read(&op) && receipt.get("error").is_none() {
                        let key = serde_json::to_string(action).unwrap_or_default();
                        let fingerprint = receipt_fingerprint(&receipt);
                        let hit = self
                            .read_cache
                            .get(&key)
                            .filter(|cached| {
                                cached.fingerprint == fingerprint
                                    && self.full_feedback_active(cached.entry_id)
                            })
                            .cloned();
                        if let Some(cached) = hit {
                            let summary = cached_feedback_receipt(&receipt, &cached);
                            self.push_feedback_entry(&op, summary, false);
                        } else {
                            let bounded = bounded_feedback(&receipt, &op);
                            let id = self.push_feedback_entry(&op, bounded, true);
                            self.read_cache.insert(
                                key,
                                ReadCacheEntry {
                                    entry_id: id,
                                    round: self.round,
                                    fingerprint,
                                },
                            );
                        }
                    } else {
                        let bounded = bounded_feedback(&receipt, &op);
                        self.push_feedback_entry(&op, bounded, true);
                    }
                }
                _ => (),
            }
        }

        let mut recent_action = Map::new();
        for key in [
            "op", "axis", "region", "degrees", "steps", "side", "id", "yaw", "pitch", "path",
            "pointer", "offset", "limit", "file", "pattern",
        ] {
            if let Some(value) = action.get(key) {
                recent_action.insert(key.to_owned(), value.clone());
            }
        }
        let mut recent_receipt = Map::new();
        if let Value::Object(fields) = &receipt {
            for key in [
                "outcome",
                "error",
                "degrees",
                "saved",
                "deleted",
                "path",
                "pointer",
                "size",
                "bytes",
                "next",
                "truncated",
                "revision",
                "count",
                "ok",
            ] {
                if let Some(value) = fields.get(key) {
                    let value = value
                        .as_str()
                        .map(|text| json!(clip_text(text, 160)))
                        .unwrap_or_else(|| value.clone());
                    recent_receipt.insert(key.to_owned(), value);
                }
            }
        }
        if self.recent.len() == 8 {
            self.recent.pop_front();
        }
        self.recent.push_back(json!([
            Value::Object(recent_action),
            Value::Object(recent_receipt)
        ]));

        let mut event = Map::new();
        event.insert("action".into(), Value::Object(action.clone()));
        event.insert("receipt".into(), receipt);
        event.insert("image".into(), Value::String(self.image.clone()));
        Value::Object(event)
    }

    fn request(&self, max_tokens: Option<i64>) -> Result<Value, String> {
        let feedback: Vec<Value> = self
            .feedback
            .iter()
            .map(|entry| entry.value.clone())
            .collect();
        let earlier_feedback: Vec<Value> = self
            .earlier_feedback
            .iter()
            .map(|entry| entry.value.clone())
            .collect();
        let mut state = json!({
            "view": self.view,
            "recent": self.recent.iter().cloned().collect::<Vec<_>>(),
            "memo": self.memo,
            "notebook": self.toolbox.notes_index(0)?,
            "feedback": feedback,
            "earlier_feedback": earlier_feedback,
        });
        if self.idle_rounds >= STALL_ROUNDS {
            state["stall_hint"] = json!(format!(
                "已连续 {} 轮没有成功转动、写笔记或运行 Lua；请先写最小验证/求解脚本并运行，或把已确认事实写入 note_create，不要继续只读探索。",
                self.idle_rounds
            ));
        }
        if !self.inbox.is_empty() {
            state["user_messages"] = json!(self.inbox);
        }
        let state_text = serde_json::to_string(&state).map_err(|e| e.to_string())?;
        let bytes = fs::read(self.run_dir.join(&self.image)).map_err(|e| e.to_string())?;
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        let mut request = json!({
            "model": self.model,
            "stream": true,
            "stream_options": {"include_usage": true},
            "messages": [
                {"role": "system", "content": self.system},
                {"role": "user", "content": [
                    {"type": "text", "text": state_text},
                    {"type": "image_url", "image_url": {"url": url}}
                ]}
            ]
        });
        apply_reasoning(&mut request, self.reasoning.as_deref());
        if let Some(limit) = max_tokens {
            request["max_tokens"] = json!(limit);
        }
        Ok(request)
    }
}

enum Parsed {
    Batch(String, Vec<Map<String, Value>>),
    Retry(String),
}

fn parse_choice(choice: &Value) -> Result<Parsed, String> {
    let finish = choice
        .get("finish_reason")
        .ok_or_else(|| "missing finish_reason".to_owned())?;
    match finish.as_str() {
        Some("stop") => (),
        Some(reason) => return Ok(Parsed::Retry(format!("generation stopped: {reason}"))),
        None => return Err("finish_reason must be a string".into()),
    }
    let content = choice
        .get("message")
        .and_then(|message| message.get("content"))
        .ok_or_else(|| "missing message content".to_owned())?;
    let content = match content {
        Value::Null => "",
        Value::String(text) => text.as_str(),
        _ => return Err("message content must be a string".into()),
    };
    Ok(match parse(content) {
        Ok((memo, batch)) => Parsed::Batch(memo, batch),
        Err(error) => Parsed::Retry(error),
    })
}

/// Keep research receipts small enough to carry into the next model request.
fn bounded_feedback(receipt: &Value, op: &str) -> Value {
    const LIMIT: usize = 6000;
    let text = receipt.to_string();
    if text.len() <= LIMIT {
        return receipt.clone();
    }
    // Paginate a readable content field instead of exposing a raw preview.
    if let Some(content) = receipt.get("content").and_then(Value::as_str)
        && let Some(fields) = receipt.as_object()
    {
        let offset = receipt.get("offset").and_then(Value::as_u64).unwrap_or(0);
        let size = receipt
            .get("size")
            .and_then(Value::as_u64)
            .unwrap_or(offset + content.len() as u64);
        let originally_truncated = receipt
            .get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut cut = content.len();
        loop {
            while cut > 0 && !content.is_char_boundary(cut) {
                cut -= 1;
            }
            let mut page = fields.clone();
            page.insert("op".into(), Value::String(op.to_owned()));
            page.insert("content".into(), Value::String(content[..cut].to_owned()));
            let next = offset + cut as u64;
            page.insert("next".into(), json!(next));
            page.insert(
                "truncated".into(),
                json!(originally_truncated || next < size || cut < content.len()),
            );
            let value = Value::Object(page);
            if value.to_string().len() <= LIMIT {
                return value;
            }
            if cut == 0 {
                break;
            }
            cut -= 1;
        }
    }
    let preview: String = text.chars().take(LIMIT).collect();
    let mut object = Map::new();
    object.insert("op".into(), Value::String(op.to_owned()));
    object.insert("truncated".into(), Value::Bool(true));
    object.insert("receipt_preview".into(), Value::String(preview));
    Value::Object(object)
}

fn is_cacheable_read(op: &str) -> bool {
    matches!(
        op,
        "read" | "head" | "tail" | "json_read" | "json_browse" | "grep"
    )
}

fn receipt_fingerprint(receipt: &Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    receipt.to_string().hash(&mut hasher);
    hasher.finish()
}

fn clip_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(max_chars).collect();
    clipped.push('…');
    clipped
}

fn action_made_progress(op: &str, receipt: &Value) -> bool {
    match op {
        "twist" => receipt.get("outcome").and_then(Value::as_str) == Some("applied"),
        "lua" | "lua_eval" => receipt.get("ok") == Some(&Value::Bool(true)),
        "note_create" | "note_update" => receipt.get("saved").is_some(),
        _ => false,
    }
}

fn cached_feedback_receipt(receipt: &Value, cached: &ReadCacheEntry) -> Value {
    let mut summary = Map::new();
    summary.insert("cached".into(), json!(true));
    summary.insert("unchanged".into(), json!(true));
    summary.insert("see_round".into(), json!(cached.round));
    if let Some(fields) = receipt.as_object() {
        for key in [
            "path",
            "pointer",
            "offset",
            "limit",
            "size",
            "bytes",
            "count",
            "next",
            "truncated",
        ] {
            if let Some(value) = fields.get(key) {
                summary.insert(key.to_owned(), value.clone());
            }
        }
        if let Some(value) = fields.get("value") {
            let encoded = value.to_string();
            if encoded.len() <= 256 {
                summary.insert("value".into(), value.clone());
            }
        }
    }
    summary.insert(
        "hint".into(),
        json!(format!(
            "same result is already visible in round {} feedback; reuse it instead of rereading",
            cached.round
        )),
    );
    Value::Object(summary)
}

fn compress_feedback(value: &Value, op: &str, round: i64) -> Value {
    let mut summary = Map::new();
    summary.insert("compressed".into(), json!(true));
    summary.insert("round".into(), json!(round));
    summary.insert("op".into(), json!(op));
    if let Some(fields) = value.as_object() {
        for key in [
            "path",
            "pointer",
            "offset",
            "limit",
            "size",
            "bytes",
            "count",
            "next",
            "truncated",
            "outcome",
            "error",
            "ok",
            "saved",
            "deleted",
            "id",
            "revision",
            "created",
            "replaced",
        ] {
            let Some(item) = fields.get(key) else {
                continue;
            };
            if let Some(text) = item.as_str() {
                let max = if key == "error" { 180 } else { 120 };
                summary.insert(key.to_owned(), json!(clip_text(text, max)));
            } else if item.is_number() || item.is_boolean() || item.is_null() {
                summary.insert(key.to_owned(), item.clone());
            }
        }
    }
    Value::Object(summary)
}

fn output_limit(total: Option<i64>, per_call: Option<i64>, used: i64) -> Option<i64> {
    total
        .map(|n| n.saturating_sub(used))
        .into_iter()
        .chain(per_call)
        .min()
}

pub fn run<F>(
    player: &mut Player,
    mut ask: F,
    tokens: impl Into<Option<i64>>,
    per_call: impl Into<Option<i64>>,
) -> Result<Value, String>
where
    F: FnMut(&Value) -> Result<Value, String>,
{
    let (tokens, per_call) = (tokens.into(), per_call.into());
    let directory = player.run_dir.clone();
    let mut prompt_tokens = 0i64;
    let mut completion_tokens = 0i64;
    let mut status = "budget".to_owned();
    let mut count = 0i64;
    if player.solved() {
        return Err("initial position is already solved".into());
    }
    loop {
        let limit = output_limit(tokens, per_call, completion_tokens);
        if limit.is_some_and(|n| n <= 0) {
            break;
        }
        count += 1;
        player.begin_round();
        let folder = directory.join(format!("{count:03}"));
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let request = player.request(limit)?;
        save(&folder.join("request.json"), &request)?;
        save(
            &folder.join("view.json"),
            &json!({"image": player.image, "view": player.view}),
        )?;
        let state_text = request
            .pointer("/messages/1/content/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing state text".to_owned())?;
        let state: Value = serde_json::from_str(state_text).map_err(|e| e.to_string())?;
        save(&folder.join("input.json"), &state)?;
        let start = Instant::now();
        let mut events: Vec<Value> = Vec::new();
        let mut failed = false;
        match ask(&request) {
            Err(error) => {
                status = "error".into();
                events.push(json!({"error": error}));
                failed = true;
            }
            Ok(response) => {
                save(&folder.join("response.json"), &response)?;
                let parsed = (|| -> Result<Parsed, String> {
                    let usage = response
                        .get("usage")
                        .and_then(Value::as_object)
                        .ok_or_else(|| "missing usage".to_owned())?;
                    let prompt = usage
                        .get("prompt_tokens")
                        .and_then(Value::as_i64)
                        .ok_or_else(|| "missing prompt_tokens".to_owned())?;
                    let completion = usage
                        .get("completion_tokens")
                        .and_then(Value::as_i64)
                        .ok_or_else(|| "missing completion_tokens".to_owned())?;
                    prompt_tokens += prompt;
                    completion_tokens += completion;
                    let choice = response
                        .get("choices")
                        .and_then(Value::as_array)
                        .and_then(|choices| choices.first())
                        .ok_or_else(|| "missing choice".to_owned())?;
                    parse_choice(choice)
                })();
                match parsed {
                    Err(error) => {
                        status = "error".into();
                        events.push(json!({"error": error}));
                        failed = true;
                    }
                    Ok(parsed) => {
                        player.start_actions();
                        match parsed {
                            Parsed::Retry(error) => {
                                player.push_retry(error.clone());
                                events.push(json!({"error": error}));
                            }
                            Parsed::Batch(memo, batch) => {
                                player.memo = memo;
                                for action in batch {
                                    let event = player.execute(&action);
                                    events.push(event.clone());
                                    save(
                                        &folder.join("events.json"),
                                        &Value::Array(events.clone()),
                                    )?;
                                    if player.solved() {
                                        status = "solved".into();
                                        break;
                                    }
                                    let receipt = event.get("receipt");
                                    let has_error =
                                        receipt.and_then(|value| value.get("error")).is_some();
                                    let blocked = receipt
                                        .and_then(|value| value.get("outcome"))
                                        .and_then(Value::as_str)
                                        == Some("blocked");
                                    if has_error || blocked {
                                        break;
                                    }
                                }
                                if player.solved() {
                                    status = "solved".into();
                                }
                            }
                        }
                    }
                }
            }
        }
        save(&folder.join("events.json"), &Value::Array(events.clone()))?;
        let elapsed = start.elapsed().as_secs_f64();
        let rounded = (elapsed * 1000.0).round() / 1000.0;
        save(
            &folder.join("timing.json"),
            &json!({"elapsed_seconds": rounded}),
        )?;
        let encoded = serde_json::to_string(&events).map_err(|e| e.to_string())?;
        println!(
            "{} {}",
            count,
            encoded.chars().take(600).collect::<String>()
        );
        let _ = io::stdout().flush();
        if status == "solved" || failed {
            break;
        }
    }
    let usage = json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
    });
    let mut result = json!({
        "status": status,
        "calls": count,
        "actions": player.actions,
        "applied": player.applied,
        "blocked": player.blocked,
        "usage": usage,
        "image": player.image,
    });
    if let Some(error) = player.export_error() {
        result["export_error"] = json!(error);
    }
    save(&directory.join("result.json"), &result)?;
    Ok(result)
}

fn emit_board(player: &Player, emit: &mut dyn FnMut(LiveEvent)) {
    emit(LiveEvent::Board {
        board: Box::new(player.toolbox.board().clone()),
        moves: player.toolbox.table().applied_moves(),
        actions: player.actions,
        applied: player.applied,
        blocked: player.blocked,
        solved: player.is_solved(),
    });
}

fn message_text(response: &Value) -> Option<String> {
    response
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn reasoning_text(response: &Value) -> Option<String> {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(text) = response
            .pointer(&format!("/choices/0/message/{key}"))
            .and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            return Some(text.trim().to_owned());
        }
    }
    None
}

/// Desktop loop. Shares the request, debug-log and tool semantics of [`run`]
/// but reports live board and chat events and can stop between actions.
pub fn run_live(
    player: &mut Player,
    hooks: &mut LiveHooks<'_>,
    tokens: impl Into<Option<i64>>,
    per_call: impl Into<Option<i64>>,
) -> Result<Value, String> {
    let (tokens, per_call) = (tokens.into(), per_call.into());
    let directory = player.run_dir.clone();
    let mut prompt_tokens = 0i64;
    let mut completion_tokens = 0i64;
    let mut status = "budget".to_owned();
    let mut count = 0i64;
    if player.solved() {
        return Err("initial position is already solved".into());
    }
    emit_board(player, hooks.emit);
    let cancelled = hooks.cancelled;
    let messages = &mut *hooks.messages;
    let emit = &mut *hooks.emit;
    let ask = &mut *hooks.ask;
    let mut stopped = false;
    loop {
        if cancelled() {
            status = "stopped".into();
            break;
        }
        for message in messages() {
            player.queue_message(message);
        }
        let limit = output_limit(tokens, per_call, completion_tokens);
        if limit.is_some_and(|n| n <= 0) {
            break;
        }
        count += 1;
        player.begin_round();
        let folder = directory.join(format!("{count:03}"));
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let request = player.request(limit)?;
        player.inbox.clear();
        save(&folder.join("request.json"), &request)?;
        save(
            &folder.join("view.json"),
            &json!({"image": player.image, "view": player.view}),
        )?;
        let state_text = request
            .pointer("/messages/1/content/0/text")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing state text".to_owned())?;
        let state: Value = serde_json::from_str(state_text).map_err(|e| e.to_string())?;
        save(&folder.join("input.json"), &state)?;
        let start = Instant::now();
        let mut events: Vec<Value> = Vec::new();
        let mut failed = false;
        emit(LiveEvent::Status {
            state: "running".into(),
            detail: if player.thinking_enabled() {
                "thinking".into()
            } else {
                "generating".into()
            },
        });
        let mut saw_reasoning = false;
        let mut streamed_usage = None;
        let response = {
            let mut on_stream = |event: StreamEvent| match event {
                StreamEvent::Reasoning(delta) => {
                    if !delta.is_empty() {
                        saw_reasoning = true;
                        emit(LiveEvent::Thinking(delta));
                    }
                }
                StreamEvent::Usage {
                    prompt_tokens: prompt,
                    completion_tokens: completion,
                } => {
                    let total = (prompt_tokens + prompt, completion_tokens + completion);
                    streamed_usage = Some(total);
                    emit(LiveEvent::Usage {
                        prompt_tokens: total.0,
                        completion_tokens: total.1,
                    });
                }
                StreamEvent::Content(_) => {}
            };
            ask(&request, &mut on_stream)
        };
        match response {
            Err(error) => {
                if cancelled() {
                    status = "stopped".into();
                    stopped = true;
                    events.push(json!({"error": "stopped"}));
                } else {
                    status = "error".into();
                    events.push(json!({"error": error.clone()}));
                    emit(LiveEvent::Error(error));
                    failed = true;
                }
            }
            Ok(response) => {
                save(&folder.join("response.json"), &response)?;
                if !saw_reasoning && let Some(thinking) = reasoning_text(&response) {
                    emit(LiveEvent::Thinking(thinking));
                }
                let raw = message_text(&response).unwrap_or_default();
                let mut call_usage = None;
                let parsed = (|| -> Result<Parsed, String> {
                    let usage = response
                        .get("usage")
                        .and_then(Value::as_object)
                        .ok_or_else(|| "missing usage".to_owned())?;
                    let prompt = usage
                        .get("prompt_tokens")
                        .and_then(Value::as_i64)
                        .ok_or_else(|| "missing prompt_tokens".to_owned())?;
                    let completion = usage
                        .get("completion_tokens")
                        .and_then(Value::as_i64)
                        .ok_or_else(|| "missing completion_tokens".to_owned())?;
                    prompt_tokens += prompt;
                    completion_tokens += completion;
                    call_usage = Some((prompt, completion));
                    let choice = response
                        .get("choices")
                        .and_then(Value::as_array)
                        .and_then(|choices| choices.first())
                        .ok_or_else(|| "missing choice".to_owned())?;
                    parse_choice(choice)
                })();
                if call_usage.is_some()
                    && streamed_usage != Some((prompt_tokens, completion_tokens))
                {
                    emit(LiveEvent::Usage {
                        prompt_tokens,
                        completion_tokens,
                    });
                }
                match parsed {
                    Err(error) => {
                        if !raw.trim().is_empty() {
                            emit(LiveEvent::Say(raw));
                        }
                        status = "error".into();
                        events.push(json!({"error": error.clone()}));
                        emit(LiveEvent::Error(error));
                        failed = true;
                    }
                    Ok(parsed) => {
                        player.start_actions();
                        match parsed {
                            Parsed::Retry(error) => {
                                if !raw.trim().is_empty() {
                                    emit(LiveEvent::Say(raw));
                                }
                                player.push_retry(error.clone());
                                events.push(json!({"error": error}));
                            }
                            Parsed::Batch(memo, batch) => {
                                player.memo = memo;
                                if !player.memo.trim().is_empty() {
                                    emit(LiveEvent::Say(player.memo.clone()));
                                }
                                emit(LiveEvent::Status {
                                    state: "running".into(),
                                    detail: "acting".into(),
                                });
                                for action in batch {
                                    if cancelled() {
                                        status = "stopped".into();
                                        stopped = true;
                                        break;
                                    }
                                    let event = player.execute(&action);
                                    emit(LiveEvent::ToolCall {
                                        action: Value::Object(action.clone()),
                                        receipt: event
                                            .get("receipt")
                                            .cloned()
                                            .unwrap_or(Value::Null),
                                    });
                                    emit_board(player, emit);
                                    events.push(event.clone());
                                    save(
                                        &folder.join("events.json"),
                                        &Value::Array(events.clone()),
                                    )?;
                                    if player.solved() {
                                        status = "solved".into();
                                        break;
                                    }
                                    let receipt = event.get("receipt");
                                    let has_error =
                                        receipt.and_then(|value| value.get("error")).is_some();
                                    let blocked = receipt
                                        .and_then(|value| value.get("outcome"))
                                        .and_then(Value::as_str)
                                        == Some("blocked");
                                    if has_error || blocked {
                                        break;
                                    }
                                }
                                if player.solved() {
                                    status = "solved".into();
                                }
                            }
                        }
                    }
                }
            }
        }
        save(&folder.join("events.json"), &Value::Array(events.clone()))?;
        let elapsed = start.elapsed().as_secs_f64();
        let rounded = (elapsed * 1000.0).round() / 1000.0;
        save(
            &folder.join("timing.json"),
            &json!({"elapsed_seconds": rounded}),
        )?;
        let encoded = serde_json::to_string(&events).map_err(|e| e.to_string())?;
        println!(
            "{} {}",
            count,
            encoded.chars().take(600).collect::<String>()
        );
        let _ = io::stdout().flush();
        if stopped || status == "solved" || failed {
            break;
        }
    }
    let usage = json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
    });
    let mut result = json!({
        "status": status,
        "calls": count,
        "actions": player.actions,
        "applied": player.applied,
        "blocked": player.blocked,
        "usage": usage,
        "image": player.image,
    });
    if let Some(error) = player.export_error() {
        result["export_error"] = json!(error);
    }
    save(&directory.join("result.json"), &result)?;
    emit(LiveEvent::Done(result.clone()));
    Ok(result)
}
