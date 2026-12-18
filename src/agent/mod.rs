//! Headless visual puzzle agent. The host owns the session; the model only
//! receives filtered observations, receipts and its own scoped notes.
mod cli;
mod notes;

pub use cli::main as cli_main;
pub use notes::Notebook;

use crate::observation::{Command, Table};
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
pub const DEFAULT_MODEL: &str = "deepseek-flash";

pub const SYSTEM: &str = r#"你在真实模拟器里玩魔方。目标是复原当前打乱局面，直接开始复原。按图片判断，模拟器验证成功后自动结束。
只输出一个 JSON 对象 {"memo":"给下一轮自己的简短提醒","actions":[...]}，memo 最多200字。每轮1到8个动作，按顺序执行。出错、受阻或复原即中断序列。只看到最后一张图。每轮只保留近期动作回执和最后的提醒，可以主动读写笔记。
动作格式如下，括号里的参数写成同级 JSON 字段。例如 {"op":"face","axis":"B","side":1}。
twist(axis,region,degrees) 转指定区域，从轴正端看正角度为顺时针，负端看相反。也可用 steps 替换 degrees，±1 是一个卡位或最小固定步长。
axes() 看轴端标记、正转箭头和区域表，列出的握法也可能被卡住。hold(axis,region,degrees) 高亮握法，也可用 steps。
face(axis,side) 正对指定轴端，side 为 1 或 -1。look() 当前视角，reference() 同视角复原参考，opposite() 转到背面，orbit(yaw,pitch) 角度，zoom(x,y,factor) 归一化坐标及1到6倍，reset_view() 重置视角。
note_create(title,summary,content,scope,pinned) 写笔记。标题≤60字，摘要≤120字，写清何时值得翻阅，正文≤2400字。scope 可选 game 本局、puzzle 同种魔方跨局（默认）、global 全部。pinned 默认 false，最多置顶两篇常显正文。
note_read(id) 读全文，note_update(id,...) 局部改标题、摘要、正文或置顶，note_delete(id) 删除，note_list(offset) 翻目录，每页16条。目录自动显示第一页。笔记是自己写的，可能有错。"#;

pub const CLASSIC: &str = r#"标准三阶。轴 A 正端朝右，B 朝上，C 朝前。region 1 是正端外层，2 中层，3 负端外层。degrees 可选 ±90、±180。相机不影响编号。
sheet() 固定六面正视图，转动后自动显示。上排从左到右为上、前、右，下排为下、后、左。前右后左四面均以顶面为上方，顶面图下边接前面，底面图上边接前面。"#;

const VIEWS: [&str; 10] = [
    "sheet",
    "look",
    "axes",
    "hold",
    "face",
    "orbit",
    "opposite",
    "zoom",
    "reset_view",
    "reference",
];

const RETRY: &str = "请在预算内尽快给出下一步 JSON，之后还有机会看图调整。";

fn save(path: &Path, data: &Value) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    text.push('\n');
    fs::write(path, text).map_err(|e| e.to_string())
}

pub fn parse(content: &str, remaining: i64) -> Result<(String, Vec<Map<String, Value>>), String> {
    let value: Value = serde_json::from_str(content).map_err(|e| e.to_string())?;
    let object = value
        .as_object()
        .ok_or_else(|| "expected JSON with actions array".to_owned())?;
    let actions = object
        .get("actions")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected JSON with actions array".to_owned())?;
    let limit = remaining.min(8);
    if actions.is_empty() || actions.len() as i64 > limit {
        return Err(format!("expected 1..{limit} actions"));
    }
    let memo = match object.get("memo") {
        None => String::new(),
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
    if base.ends_with("/v1") {
        format!("{base}/chat/completions")
    } else {
        format!("{base}/v1/chat/completions")
    }
}

pub fn complete(request: &Value, key: &str) -> Result<Value, String> {
    complete_at(request, key, DEFAULT_BASE_URL)
}

pub fn complete_at(request: &Value, key: &str, base_url: &str) -> Result<Value, String> {
    let endpoint = api_endpoint(base_url);
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(240)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    let body = serde_json::to_string(request).map_err(|e| e.to_string())?;
    let mut response = agent
        .post(&endpoint)
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let raw = response
        .body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .lossy_utf8(true)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let raw = raw.replace(key, "[redacted]");
    if status != 200 {
        let preview = raw.chars().take(500).collect::<String>();
        return Err(format!("HTTP {status} {preview}"));
    }
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}

pub struct Player {
    table: Table,
    notes: Notebook,
    run_dir: PathBuf,
    attempt: usize,
    classic: bool,
    system: String,
    recent: VecDeque<Value>,
    memo: String,
    feedback: Vec<Value>,
    pub actions: i64,
    pub applied: i64,
    pub blocked: i64,
    image: String,
    view: Value,
    pub model: String,
}

impl Player {
    pub fn new(
        table: Table,
        notes: Notebook,
        puzzle: &str,
        run_dir: PathBuf,
    ) -> Result<Self, String> {
        fs::create_dir_all(run_dir.join("frames")).map_err(|e| e.to_string())?;
        let classic = puzzle == "3x3";
        let system = format!(
            "{SYSTEM}\n{}",
            if classic {
                CLASSIC.to_owned()
            } else {
                format!("当前魔方 {puzzle}")
            }
        );
        let mut player = Self {
            table,
            notes,
            run_dir,
            attempt: 0,
            classic,
            system,
            recent: VecDeque::new(),
            memo: String::new(),
            feedback: Vec::new(),
            actions: 0,
            applied: 0,
            blocked: 0,
            image: String::new(),
            view: Value::Null,
            model: DEFAULT_MODEL.to_owned(),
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
        player.observe(&initial);
        Ok(player)
    }

    pub fn image(&self) -> &str {
        &self.image
    }

    pub fn view(&self) -> &Value {
        &self.view
    }

    pub fn solved(&self) -> bool {
        self.view
            .get("solved")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn observe(&mut self, action: &Map<String, Value>) -> Value {
        self.attempt += 1;
        let op = action
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let result = match serde_json::from_value::<Command>(Value::Object(action.clone())) {
            Ok(command) => self.table.apply(command),
            Err(error) => Err(error.to_string()),
        };
        match result {
            Ok(frame) => {
                let relative = format!("frames/{:04}.png", self.attempt);
                if let Err(error) = fs::write(self.run_dir.join(&relative), &frame.png) {
                    return json!({"error": error.to_string()});
                }
                self.image = relative;
                let mut view = Map::new();
                view.insert("op".into(), Value::String(op));
                if let Value::Object(receipt) = &frame.receipt {
                    for (key, value) in receipt {
                        view.insert(key.clone(), value.clone());
                    }
                }
                self.view = Value::Object(view);
                frame.receipt
            }
            Err(error) => json!({"error": error}),
        }
    }

    fn execute(&mut self, action: &Map<String, Value>) -> Value {
        let op = action
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        self.actions += 1;
        let receipt = if VIEWS.contains(&op.as_str()) || op == "twist" {
            let receipt = self.observe(action);
            match receipt.get("outcome").and_then(Value::as_str) {
                Some("applied") => self.applied += 1,
                Some("blocked") => self.blocked += 1,
                _ => (),
            }
            if op == "twist" && self.classic && receipt.get("error").is_none() {
                let mut sheet = Map::new();
                sheet.insert("op".into(), json!("sheet"));
                self.observe(&sheet);
            }
            receipt
        } else if op.starts_with("note_") {
            let receipt = match self.notes.apply(action) {
                Ok(value) => value,
                Err(error) => json!({"error": error}),
            };
            self.feedback.push(receipt.clone());
            receipt
        } else {
            json!({"error": "unknown operation"})
        };

        let mut recent_action = Map::new();
        for key in [
            "op", "axis", "region", "degrees", "steps", "side", "id", "yaw", "pitch",
        ] {
            if let Some(value) = action.get(key) {
                recent_action.insert(key.to_owned(), value.clone());
            }
        }
        let mut recent_receipt = Map::new();
        if let Value::Object(fields) = &receipt {
            for key in ["outcome", "error", "degrees", "saved", "deleted"] {
                if let Some(value) = fields.get(key) {
                    recent_receipt.insert(key.to_owned(), value.clone());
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

    fn request(&self, calls: i64, actions: i64, max_tokens: i64) -> Result<Value, String> {
        let state = json!({
            "view": self.view,
            "recent": self.recent.iter().cloned().collect::<Vec<_>>(),
            "memo": self.memo,
            "notebook": self.notes.index(0)?,
            "feedback": self.feedback,
            "remaining_calls": calls,
            "remaining_actions": actions,
        });
        let state_text = serde_json::to_string(&state).map_err(|e| e.to_string())?;
        let bytes = fs::read(self.run_dir.join(&self.image)).map_err(|e| e.to_string())?;
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        );
        Ok(json!({
            "model": self.model,
            "thinking": {"type": "enabled"},
            "max_tokens": max_tokens,
            "messages": [
                {"role": "system", "content": self.system},
                {"role": "user", "content": [
                    {"type": "text", "text": state_text},
                    {"type": "image_url", "image_url": {"url": url}}
                ]}
            ]
        }))
    }
}

enum Parsed {
    Batch(String, Vec<Map<String, Value>>),
    Retry(String),
}

fn parse_choice(choice: &Value, remaining: i64) -> Result<Parsed, String> {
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
    Ok(match parse(content, remaining) {
        Ok((memo, batch)) => Parsed::Batch(memo, batch),
        Err(error) => Parsed::Retry(error),
    })
}

pub fn run<F>(
    player: &mut Player,
    mut ask: F,
    calls: i64,
    actions: i64,
    tokens: i64,
    per_call: i64,
) -> Result<Value, String>
where
    F: FnMut(&Value) -> Result<Value, String>,
{
    let directory = player.run_dir.clone();
    let mut prompt_tokens = 0i64;
    let mut completion_tokens = 0i64;
    let mut status = "budget".to_owned();
    let mut count = 0i64;
    if player.solved() {
        return Err("initial position is already solved".into());
    }
    for i in 1..=calls {
        let remaining = actions - player.actions;
        let limit = (tokens - completion_tokens).min(per_call);
        if remaining <= 0 || limit <= 0 {
            break;
        }
        count = i;
        let folder = directory.join(format!("{i:03}"));
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let request = player.request(calls - i + 1, remaining, limit)?;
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
                    parse_choice(choice, remaining)
                })();
                match parsed {
                    Err(error) => {
                        status = "error".into();
                        events.push(json!({"error": error}));
                        failed = true;
                    }
                    Ok(parsed) => {
                        player.feedback.clear();
                        match parsed {
                            Parsed::Retry(error) => {
                                player
                                    .feedback
                                    .push(json!({"error": error, "retry": RETRY}));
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
        println!("{} {}", i, encoded.chars().take(600).collect::<String>());
        let _ = io::stdout().flush();
        if status == "solved" || failed {
            break;
        }
    }
    let usage = json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
    });
    let result = json!({
        "status": status,
        "calls": count,
        "actions": player.actions,
        "applied": player.applied,
        "blocked": player.blocked,
        "usage": usage,
        "image": player.image,
    });
    save(&directory.join("result.json"), &result)?;
    Ok(result)
}
