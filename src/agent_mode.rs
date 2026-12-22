//! Desktop Agent mode: multiple live puzzle sessions, browser-style tabs,
//! global overview, per-instance chat and persistent history.
use super::*;
use crate::ui::{self, BtnKind, Palette};
use cubex::agent::{
    LiveEvent, LiveHooks, Notebook, Player, StreamEvent, complete_stream_at, run_live,
    thinking_enabled,
};
use cubex::board::Surface;
use cubex::observation::Table;
use egui::{Color32 as C, *};
use icons::Icon;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TAB_BAR_H: f32 = 42.;

fn green() -> C {
    C::from_rgb(34, 164, 110)
}

fn amber() -> C {
    C::from_rgb(216, 142, 42)
}

fn red() -> C {
    C::from_rgb(224, 78, 78)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn timestamp() -> String {
    let seconds = now_unix();
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let hour = rest / 3600;
    let minute = (rest % 3600) / 60;
    let second = rest % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn format_tokens(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.)
    } else if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.)
    } else {
        n.to_string()
    }
}

fn format_datetime(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let rest = unix % 86_400;
    let hour = rest / 3600;
    let minute = (rest % 3600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn agent_home() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("agent"))
        .unwrap_or_else(|| PathBuf::from(".local/agent"))
}

fn store_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("agent-history.json"))
        .unwrap_or_else(|| PathBuf::from("cubex-agent-history.json"))
}

fn new_run_dir(id: u64, puzzle_id: &str) -> PathBuf {
    let clean: String = puzzle_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(24)
        .collect();
    agent_home()
        .join("runs")
        .join(format!("{}-{}-{}", timestamp(), id, clean))
}

fn restore_board(record: &AgentRecord) -> Option<Board> {
    let reference = std::panic::catch_unwind(|| Board::load(record.puzzle)).ok()?;
    let mut board = reference;
    for name in record.setup_moves.iter().chain(record.moves.iter()) {
        if let Some(next) = board.attempt(name) {
            board = next;
        }
    }
    Some(board)
}

fn status_from_result(result: &Value) -> AgentStatus {
    match result.get("status").and_then(Value::as_str) {
        Some("solved") => AgentStatus::Solved,
        Some("stopped") => AgentStatus::Stopped,
        Some("error") => AgentStatus::Error,
        Some("budget") | None => AgentStatus::Budget,
        _ => AgentStatus::Stopped,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Running,
    Stopping,
    Solved,
    #[default]
    Stopped,
    Budget,
    Error,
}

impl AgentStatus {
    fn resulting_status(&self, result: &Value) -> Self {
        if matches!(self, AgentStatus::Stopping) {
            return AgentStatus::Stopped;
        }
        status_from_result(result)
    }

    fn is_working(&self) -> bool {
        matches!(self, AgentStatus::Running | AgentStatus::Stopping)
    }

    fn can_turn(&self) -> bool {
        !self.is_working()
    }

    fn label(&self, lang: Lang) -> &'static str {
        match self {
            AgentStatus::Running => ui::t(lang, "Running", "运行中"),
            AgentStatus::Stopping => ui::t(lang, "Stopping", "正在结束"),
            AgentStatus::Solved => ui::t(lang, "Solved", "已复原"),
            AgentStatus::Stopped => ui::t(lang, "Stopped", "已结束"),
            AgentStatus::Budget => ui::t(lang, "Out of budget", "预算用尽"),
            AgentStatus::Error => ui::t(lang, "Error", "出错"),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AgentLog {
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub action: Option<Value>,
    #[serde(default)]
    pub receipt: Option<Value>,
}

impl AgentLog {
    fn user(text: String) -> Self {
        Self {
            kind: "user".into(),
            text,
            action: None,
            receipt: None,
        }
    }

    fn say(text: String) -> Self {
        Self {
            kind: "say".into(),
            text,
            action: None,
            receipt: None,
        }
    }

    fn thinking(text: String) -> Self {
        Self {
            kind: "thinking".into(),
            text,
            action: None,
            receipt: None,
        }
    }

    fn tool(action: Value, receipt: Value) -> Self {
        Self {
            kind: "tool".into(),
            text: String::new(),
            action: Some(action),
            receipt: Some(receipt),
        }
    }

    fn error(text: String) -> Self {
        Self {
            kind: "error".into(),
            text,
            action: None,
            receipt: None,
        }
    }

    fn info(kind: &str, text: String) -> Self {
        Self {
            kind: kind.into(),
            text,
            action: None,
            receipt: None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct AgentRecord {
    id: u64,
    puzzle: usize,
    #[serde(default)]
    puzzle_id: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    created_unix: u64,
    #[serde(default)]
    elapsed: f64,
    #[serde(default)]
    status: AgentStatus,
    #[serde(default)]
    setup_moves: Vec<String>,
    #[serde(default)]
    moves: Vec<String>,
    #[serde(default)]
    logs: Vec<AgentLog>,
    #[serde(default)]
    run_dir: String,
    #[serde(default)]
    calls: i64,
    #[serde(default)]
    actions: i64,
    #[serde(default)]
    applied: i64,
    #[serde(default)]
    blocked: i64,
    #[serde(default)]
    prompt_tokens: i64,
    #[serde(default)]
    completion_tokens: i64,
    #[serde(default)]
    solved: bool,
    #[serde(default)]
    research: bool,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct AgentStore {
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    open_tabs: Vec<u64>,
    #[serde(default)]
    selected: Option<u64>,
    #[serde(default)]
    instances: Vec<AgentRecord>,
}

pub struct AgentDrag {
    start: Pos2,
    hit: Option<Hit>,
    locked: Option<DragAxis>,
}

struct HistoryRow {
    id: u64,
    created: u64,
    puzzle: usize,
    model: String,
    run_dir: String,
    status: AgentStatus,
    steps: i64,
    elapsed: f64,
    tokens: i64,
    solved: bool,
}

enum AgentEvent {
    Scrambled(Box<Board>, Vec<String>),
    Log(AgentLog),
    ThinkingDelta(String),
    Usage {
        prompt_tokens: i64,
        completion_tokens: i64,
    },
    Board {
        board: Box<Board>,
        moves: Vec<String>,
        actions: i64,
        applied: i64,
        blocked: i64,
        solved: bool,
    },
    Status {
        state: String,
        detail: String,
    },
    Error(String),
    Done(Value),
}

pub struct AgentInstance {
    pub id: u64,
    pub puzzle: usize,
    pub puzzle_id: String,
    pub model: String,
    pub base_url: String,
    pub reasoning: Option<String>,
    pub research: bool,
    pub created_unix: u64,
    pub setup_moves: Vec<String>,
    pub moves: Vec<String>,
    pub board: Board,
    pub surfaces: Vec<Surface>,
    pub camera: Camera,
    pub status: AgentStatus,
    pub activity: String,
    pub logs: Vec<AgentLog>,
    pub run_dir: PathBuf,
    pub elapsed_base: f64,
    pub started: Option<Instant>,
    pub calls: i64,
    pub actions: i64,
    pub applied: i64,
    pub blocked: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub solved: bool,
    cancel: Option<Arc<AtomicBool>>,
    tx: Option<Sender<String>>,
    rx: Option<Receiver<AgentEvent>>,
    drag: Option<AgentDrag>,
    preview: Option<(Path, f64)>,
    animation: Option<Animation>,
    run_start: usize,
    blocked_move: Option<(String, Block)>,
    draft: String,
    logs_dirty: bool,
    thinking_open: bool,
    pub just_changed: bool,
}

impl AgentInstance {
    fn can_restart(&self) -> bool {
        !self.status.is_working()
            && (!self.solved || (self.setup_moves.is_empty() && self.moves.is_empty()))
    }

    fn start(&mut self, key: String, scramble_ratio: f32, run_dir: PathBuf) {
        let (ev_tx, ev_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut setup_moves = self.setup_moves.clone();
        setup_moves.extend_from_slice(&self.moves);
        self.activity = if setup_moves.is_empty() {
            "scrambling"
        } else if thinking_enabled(self.reasoning.as_deref()) {
            "thinking"
        } else {
            "generating"
        }
        .into();
        self.run_start = self.moves.len();
        self.status = AgentStatus::Running;
        self.drag = None;
        self.preview = None;
        self.blocked_move = None;
        self.thinking_open = false;
        self.started = Some(Instant::now());
        self.cancel = Some(cancel.clone());
        self.tx = Some(msg_tx);
        self.rx = Some(ev_rx);
        if self.research {
            self.logs.push(AgentLog::info(
                "workspace",
                run_dir.join("workspace").display().to_string(),
            ));
            self.logs_dirty = true;
        }
        spawn_worker(WorkerInit {
            scramble_ratio,
            puzzle_index: self.puzzle,
            puzzle_id: self.puzzle_id.clone(),
            initial_board: self.board.clone(),
            setup_moves,
            key,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            reasoning: self.reasoning.clone(),
            research: self.research,
            id: self.id,
            created_unix: now_unix(),
            run_dir,
            tx: ev_tx,
            rx: msg_rx,
            cancel,
        });
    }

    fn set_board(&mut self, board: Board) {
        self.surfaces = board.observe();
        self.board = board;
        self.just_changed = true;
    }

    // The history already contains the committed move. Keep drawing the old
    // surfaces until its rotation completes, then consume the next worker event.
    fn animate(&mut self, now: f64) -> bool {
        let Some(anim) = &self.animation else {
            return false;
        };
        let elapsed = now - anim.started;
        if elapsed >= anim.duration + anim.rebound {
            self.animation = None;
            self.preview = None;
            self.surfaces = self.board.observe();
            return false;
        }
        self.preview = Some((anim.turn.clone(), anim.angle(elapsed)));
        true
    }

    fn elapsed(&self) -> f64 {
        self.started
            .map(|start| start.elapsed().as_secs_f64().max(self.elapsed_base))
            .unwrap_or(self.elapsed_base)
    }

    fn steps(&self) -> i64 {
        self.moves.len() as i64
    }

    fn total_tokens(&self) -> i64 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }

    fn drag_turn(&mut self, hit: Hit, delta: Vec2, scale: f32, half: bool) {
        if self.drag.as_ref().is_none_or(|d| d.hit.is_none()) {
            return;
        }
        if self.drag.as_ref().unwrap().locked.is_none() {
            if delta.length() <= 6. {
                return;
            }
            let lock = DragAxis::pick(&self.board, hit, self.camera, delta, half);
            self.drag.as_mut().unwrap().locked = lock;
        }
        let Some(lock) = self.drag.as_ref().unwrap().locked else {
            return;
        };
        let distance = delta.dot(lock.tangent) / (scale * 1.25);
        let previous = self.preview.take();
        self.blocked_move = None;
        if distance == 0. {
            return;
        }
        let Some(name) = lock.name(&self.board, hit, distance > 0., half) else {
            return;
        };
        let mut path = match previous {
            Some((path, _)) if path.name == name => path,
            _ => match self.board.trace(&name) {
                Ok(path) if path.moving.contains(&hit.part) => path,
                Ok(_) => return,
                Err(reason) => {
                    self.blocked_move = Some((name, reason));
                    return;
                }
            },
        };
        if let Board::Twistylab(t) = &self.board
            && t.has_3d
            && (path.angle.abs() - std::f64::consts::PI).abs() < 1e-8
        {
            path.angle = path.angle.copysign(f64::from(distance));
        }
        let requested = path.angle * f64::from(distance.abs().min(1.));
        let angle = if requested.abs() >= path.limit().abs() {
            self.blocked_move = path.contact.map(|reason| (name, reason));
            path.limit()
        } else {
            requested
        };
        self.preview = Some((path, angle));
    }

    fn release_drag(&mut self) {
        let Some((mut path, angle)) = self.preview.take() else {
            return;
        };
        if !self.status.can_turn() {
            return;
        }
        let mut commit = angle.abs() > 0.43;
        if path.contact.is_some() {
            if angle.abs() >= path.limit().abs() {
                commit = true;
            } else {
                path.contact = None;
                if let Some((name, stop)) = path.stop.take() {
                    path.name = name;
                    path.angle = stop;
                } else {
                    commit = false;
                }
            }
        }
        if commit {
            let name = path
                .stop
                .as_ref()
                .map_or(path.name.clone(), |s| s.0.clone());
            if let Some(next) = self.board.attempt(&name) {
                self.moves.push(name);
                self.blocked_move = None;
                self.solved = next.is_solved();
                self.set_board(next);
            }
        }
    }

    fn apply_user_turn(&mut self, name: &str) {
        if !self.status.can_turn() {
            return;
        }
        let owned = name.to_owned();
        match self.board.attempt(&owned) {
            Some(next) => {
                self.moves.push(name.to_owned());
                self.blocked_move = None;
                self.solved = next.is_solved();
                self.set_board(next);
            }
            None => {
                if let Ok(path) = self.board.trace(name)
                    && let Some(reason) = path.contact
                {
                    self.blocked_move = Some((name.to_owned(), reason));
                }
            }
        }
    }
}

struct WorkerInit {
    scramble_ratio: f32,
    puzzle_index: usize,
    puzzle_id: String,
    initial_board: Board,
    setup_moves: Vec<String>,
    key: String,
    base_url: String,
    model: String,
    reasoning: Option<String>,
    research: bool,
    id: u64,
    created_unix: u64,
    run_dir: PathBuf,
    tx: Sender<AgentEvent>,
    rx: Receiver<String>,
    cancel: Arc<AtomicBool>,
}

fn forward_stream_events(rx: &Receiver<StreamEvent>, on_stream: &mut dyn FnMut(StreamEvent)) {
    let mut reasoning = String::new();
    while let Ok(event) = rx.try_recv() {
        match event {
            StreamEvent::Reasoning(text) => reasoning.push_str(&text),
            other => {
                if !reasoning.is_empty() {
                    on_stream(StreamEvent::Reasoning(std::mem::take(&mut reasoning)));
                }
                on_stream(other);
            }
        }
    }
    if !reasoning.is_empty() {
        on_stream(StreamEvent::Reasoning(reasoning));
    }
}

fn spawn_worker(init: WorkerInit) {
    let WorkerInit {
        scramble_ratio,
        puzzle_index,
        puzzle_id,
        initial_board,
        setup_moves,
        key,
        base_url,
        model,
        reasoning,
        research,
        id,
        created_unix,
        run_dir,
        tx,
        rx,
        cancel,
    } = init;
    std::thread::spawn(move || {
        let _ = fs::create_dir_all(run_dir.join("frames"));
        let game = run_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("instance-{id}"));
        let result = (|| -> Result<Value, String> {
            let (initial_board, setup_moves) = if setup_moves.is_empty() {
                let turns = Scramble::turns(&initial_board, scramble_ratio);
                let mut generator = Scrambler::new(&initial_board);
                let mut rng = fastrand::Rng::new();
                let mut session = Session::new(initial_board);
                for _ in 0..turns {
                    if cancel.load(Ordering::Relaxed) {
                        let done = json!({"status": "stopped"});
                        let _ = tx.send(AgentEvent::Done(done.clone()));
                        return Ok(done);
                    }
                    if !generator.step(&mut session, &mut rng) {
                        break;
                    }
                }
                if session.events().is_empty() || session.is_solved() {
                    return Err("无法打乱该魔方".into());
                }
                let moves: Vec<_> = session.events().iter().map(|e| e.action.clone()).collect();
                let board = session.puzzle().clone();
                let _ = tx.send(AgentEvent::Scrambled(
                    Box::new(board.clone()),
                    moves.clone(),
                ));
                (board, moves)
            } else {
                (initial_board, setup_moves)
            };
            let _ = save_json(
                &run_dir.join("host.json"),
                &json!({
                    "id": id,
                    "puzzle": puzzle_id,
                    "setup": setup_moves,
                    "model": model,
                    "reasoning": reasoning.clone(),
                    "mode": if research { "research" } else { "visual" },
                    "created_unix": created_unix,
                    "tokens": null,
                    "per_call": null,
                }),
            );
            let notes_path = agent_home().join("notes.db");
            let reference = std::panic::catch_unwind(|| Board::load(puzzle_index))
                .map_err(|_| "魔方加载失败".to_owned())?;
            let mut table = Table::from_boards(reference, initial_board, 512)?;
            table.set_initial_moves(setup_moves.clone());
            let notes = Notebook::open(&notes_path, &puzzle_id, &game)?;
            let mut player = if research {
                Player::new_research(
                    table,
                    notes,
                    &puzzle_id,
                    run_dir.clone(),
                    cubex::research::ResearchLimits::default(),
                )?
            } else {
                Player::new(table, notes, &puzzle_id, run_dir.clone())?
            };
            player.model = model;
            player.reasoning = reasoning;
            player.set_cancel(cancel.clone());
            let cancel_check = cancel.clone();
            let cancelled = move || cancel_check.load(Ordering::Relaxed);
            let rx = rx;
            let mut messages = move || -> Vec<String> {
                let mut out = Vec::new();
                while let Ok(message) = rx.try_recv() {
                    out.push(message);
                }
                out
            };
            let mut emit = |event: LiveEvent| {
                let mapped = match event {
                    LiveEvent::Board {
                        board,
                        moves,
                        actions,
                        applied,
                        blocked,
                        solved,
                    } => AgentEvent::Board {
                        board,
                        moves,
                        actions,
                        applied,
                        blocked,
                        solved,
                    },
                    LiveEvent::Say(text) => AgentEvent::Log(AgentLog::say(text)),
                    LiveEvent::Thinking(text) => AgentEvent::ThinkingDelta(text),
                    LiveEvent::Usage {
                        prompt_tokens,
                        completion_tokens,
                    } => AgentEvent::Usage {
                        prompt_tokens,
                        completion_tokens,
                    },
                    LiveEvent::ToolCall { action, receipt } => {
                        AgentEvent::Log(AgentLog::tool(action, receipt))
                    }
                    LiveEvent::Status { state, detail } => AgentEvent::Status { state, detail },
                    LiveEvent::Error(text) => AgentEvent::Error(text),
                    LiveEvent::Done(result) => AgentEvent::Done(result),
                };
                let _ = tx.send(mapped);
            };
            let ask_cancel = cancel.clone();
            let ask_key = key.clone();
            let ask_base = base_url.clone();
            let mut ask = move |request: &Value,
                                on_stream: &mut dyn FnMut(StreamEvent)|
                  -> Result<Value, String> {
                let (answer_tx, answer_rx) = mpsc::channel();
                let (stream_tx, stream_rx) = mpsc::channel::<StreamEvent>();
                let req = request.clone();
                let req_key = ask_key.clone();
                let req_base = ask_base.clone();
                std::thread::spawn(move || {
                    let result = complete_stream_at(&req, &req_key, &req_base, |event| {
                        let _ = stream_tx.send(event);
                    });
                    let _ = answer_tx.send(result);
                });
                loop {
                    if ask_cancel.load(Ordering::Relaxed) {
                        return Err("stopped".into());
                    }
                    forward_stream_events(&stream_rx, on_stream);
                    match answer_rx.recv_timeout(Duration::from_millis(80)) {
                        Ok(result) => {
                            forward_stream_events(&stream_rx, on_stream);
                            return result;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            forward_stream_events(&stream_rx, on_stream);
                            return Err("请求线程意外退出".into());
                        }
                    }
                }
            };
            let mut hooks = LiveHooks {
                cancelled: &cancelled,
                messages: &mut messages,
                emit: &mut emit,
                ask: &mut ask,
            };
            run_live(&mut player, &mut hooks, None, None)
        })();
        if let Err(error) = result {
            let _ = save_json(
                &run_dir.join("result.json"),
                &json!({"status": "error", "error": error}),
            );
            let _ = tx.send(AgentEvent::Error(error.clone()));
            let _ = tx.send(AgentEvent::Done(json!({"status": "error", "error": error})));
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentView {
    Tabs,
    Overview,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryFilter {
    All,
    Running,
    Solved,
    Ended,
    Failed,
}

impl HistoryFilter {
    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::All => ui::t(lang, "All", "全部"),
            Self::Running => ui::t(lang, "Running", "运行中"),
            Self::Solved => ui::t(lang, "Solved", "已复原"),
            Self::Ended => ui::t(lang, "Ended", "已结束"),
            Self::Failed => ui::t(lang, "Failed", "出错"),
        }
    }

    fn matches(self, status: AgentStatus) -> bool {
        match self {
            Self::All => true,
            Self::Running => status.is_working(),
            Self::Solved => status == AgentStatus::Solved,
            Self::Ended => matches!(status, AgentStatus::Stopped | AgentStatus::Budget),
            Self::Failed => status == AgentStatus::Error,
        }
    }
}

struct NewAgentDialog {
    model_id: Option<u64>,
    research: bool,
    puzzle_query: String,
    highlight: Option<usize>,
    preview: Option<(usize, Board, Vec<Surface>)>,
    error: Option<String>,
    focus_search: bool,
}

pub struct AgentMode {
    instances: Vec<AgentInstance>,
    open_tabs: Vec<u64>,
    selected: Option<u64>,
    next_id: u64,
    view: AgentView,
    prev_view: Option<AgentView>,
    view_t: f32,
    stage_anim: f32,
    new_dialog: Option<NewAgentDialog>,
    history_open: bool,
    history_query: String,
    history_filter: HistoryFilter,
    dirty: bool,
}

impl AgentMode {
    pub fn load() -> Self {
        let store: AgentStore = fs::read_to_string(store_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self::from_store(store)
    }

    fn from_store(store: AgentStore) -> Self {
        let mut instances = Vec::new();
        for mut record in store.instances {
            if record.status.is_working() {
                record.status = AgentStatus::Stopped;
            }
            if record.puzzle >= cubes().len() {
                continue;
            }
            let Some(board) = restore_board(&record) else {
                continue;
            };
            let surfaces = board.observe();
            let solved = record.solved || board.is_solved();
            let run_dir = PathBuf::from(record.run_dir);
            instances.push(AgentInstance {
                id: record.id,
                puzzle: record.puzzle,
                puzzle_id: record.puzzle_id,
                model: record.model,
                base_url: record.base_url,
                reasoning: record.reasoning,
                research: record.research,
                created_unix: record.created_unix,
                setup_moves: record.setup_moves,
                moves: record.moves,
                board,
                surfaces,
                camera: Camera::default(),
                status: record.status,
                activity: String::new(),
                logs: record.logs,
                run_dir,
                elapsed_base: record.elapsed,
                started: None,
                calls: record.calls,
                actions: record.actions,
                applied: record.applied,
                blocked: record.blocked,
                prompt_tokens: record.prompt_tokens,
                completion_tokens: record.completion_tokens,
                solved,
                cancel: None,
                tx: None,
                rx: None,
                drag: None,
                preview: None,
                animation: None,
                run_start: 0,
                blocked_move: None,
                draft: String::new(),
                logs_dirty: false,
                thinking_open: false,
                just_changed: false,
            });
        }
        let max_id = instances.iter().map(|i| i.id + 1).max().unwrap_or(1);
        let next_id = store.next_id.max(max_id);
        let open_tabs: Vec<u64> = store
            .open_tabs
            .into_iter()
            .filter(|id| instances.iter().any(|i| i.id == *id))
            .collect();
        let selected = store
            .selected
            .filter(|id| open_tabs.contains(id))
            .or_else(|| open_tabs.first().copied());
        Self {
            instances,
            open_tabs,
            selected,
            next_id,
            view: AgentView::Tabs,
            prev_view: None,
            view_t: 1.,
            stage_anim: 1.,
            new_dialog: None,
            history_open: false,
            history_query: String::new(),
            history_filter: HistoryFilter::All,
            dirty: false,
        }
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.instances.iter().position(|inst| inst.id == id)
    }

    fn selected_index(&self) -> Option<usize> {
        self.selected.and_then(|id| self.index_of(id))
    }

    fn any_running(&self) -> bool {
        self.instances.iter().any(|inst| inst.status.is_working())
    }

    fn persist_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        for inst in &mut self.instances {
            if inst.logs_dirty && !inst.run_dir.as_os_str().is_empty() {
                let _ = save_json(&inst.run_dir.join("chat.json"), &inst.logs);
                inst.logs_dirty = false;
            }
        }
        let records = self
            .instances
            .iter()
            .map(|inst| AgentRecord {
                id: inst.id,
                puzzle: inst.puzzle,
                puzzle_id: inst.puzzle_id.clone(),
                model: inst.model.clone(),
                base_url: inst.base_url.clone(),
                reasoning: inst.reasoning.clone(),
                research: inst.research,
                created_unix: inst.created_unix,
                elapsed: inst.elapsed(),
                status: inst.status,
                setup_moves: inst.setup_moves.clone(),
                moves: inst.moves.clone(),
                logs: inst.logs.clone(),
                run_dir: inst.run_dir.to_string_lossy().into_owned(),
                calls: inst.calls,
                actions: inst.actions,
                applied: inst.applied,
                blocked: inst.blocked,
                prompt_tokens: inst.prompt_tokens,
                completion_tokens: inst.completion_tokens,
                solved: inst.solved,
            })
            .collect();
        let store = AgentStore {
            next_id: self.next_id,
            open_tabs: self.open_tabs.clone(),
            selected: self.selected,
            instances: records,
        };
        let _ = save_json(&store_path(), &store);
        self.dirty = false;
    }

    /// Drain worker events and advance view animations.
    pub fn poll(&mut self, dt: f32, ctx: &Context) {
        let mut repaint = false;
        let now = ctx.input(|i| i.time);
        for index in 0..self.instances.len() {
            let mut disconnected = false;
            let inst = &mut self.instances[index];
            if inst.animate(now) {
                ctx.request_repaint();
                continue;
            }
            for _ in 0..256 {
                let Some(rx) = &self.instances[index].rx else {
                    break;
                };
                match rx.try_recv() {
                    Ok(event) => {
                        self.apply_event(index, event, now);
                        repaint = true;
                        if self.instances[index].animation.is_some() {
                            ctx.request_repaint();
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            let inst = &mut self.instances[index];
            if disconnected && inst.status.is_working() {
                inst.logs
                    .push(AgentLog::error("agent worker stopped unexpectedly".into()));
                inst.logs_dirty = true;
                inst.status = AgentStatus::Stopped;
                inst.activity.clear();
                inst.elapsed_base = inst
                    .started
                    .take()
                    .map(|start| start.elapsed().as_secs_f64())
                    .unwrap_or(inst.elapsed_base);
                inst.tx = None;
                inst.rx = None;
                inst.cancel = None;
                self.dirty = true;
                repaint = true;
            }
        }
        if self.prev_view.is_some() {
            self.view_t = (self.view_t + dt / 0.28).min(1.);
            if self.view_t >= 1. {
                self.prev_view = None;
            }
            repaint = true;
        }
        if self.stage_anim < 1. {
            self.stage_anim = (self.stage_anim + dt / 0.22).min(1.);
            repaint = true;
        }
        if self.any_running() {
            repaint = true;
        }
        if self.dirty {
            self.persist_if_dirty();
        }
        if repaint {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    fn apply_event(&mut self, index: usize, event: AgentEvent, now: f64) {
        let Some(inst) = self.instances.get_mut(index) else {
            return;
        };
        match event {
            AgentEvent::Scrambled(board, moves) => {
                inst.setup_moves = moves;
                inst.solved = board.is_solved();
                inst.set_board(*board);
                inst.logs
                    .push(AgentLog::info("start", inst.setup_moves.len().to_string()));
                inst.logs_dirty = true;
                self.dirty = true;
            }
            AgentEvent::Log(log) => {
                inst.logs.push(log);
                inst.logs_dirty = true;
                inst.thinking_open = false;
                self.dirty = true;
            }
            AgentEvent::ThinkingDelta(text) => {
                if text.is_empty() {
                    return;
                }
                let append = inst.thinking_open
                    && matches!(inst.logs.last(), Some(log) if log.kind == "thinking");
                if append {
                    if let Some(log) = inst.logs.last_mut() {
                        log.text.push_str(&text);
                    }
                } else {
                    inst.logs.push(AgentLog::thinking(text));
                    inst.thinking_open = true;
                }
                inst.logs_dirty = true;
                self.dirty = true;
            }
            AgentEvent::Usage {
                prompt_tokens,
                completion_tokens,
            } => {
                if inst.prompt_tokens != prompt_tokens
                    || inst.completion_tokens != completion_tokens
                {
                    inst.prompt_tokens = prompt_tokens;
                    inst.completion_tokens = completion_tokens;
                    self.dirty = true;
                }
            }
            AgentEvent::Board {
                board,
                moves,
                actions,
                applied,
                blocked,
                solved,
            } => {
                let previous = &inst.moves[inst.run_start..];
                if moves != previous {
                    if inst.status == AgentStatus::Running
                        && moves.len() == previous.len() + 1
                        && moves.starts_with(previous)
                        && let Ok(path) = inst.board.plan(&moves[previous.len()])
                    {
                        inst.animation = Some(Animation::new(path, 0., now, true, 1.));
                        inst.board = *board;
                        inst.animate(now);
                    } else {
                        inst.set_board(*board);
                    }
                    inst.moves.truncate(inst.run_start);
                    inst.moves.extend(moves);
                    self.dirty = true;
                }
                inst.actions = actions;
                inst.applied = applied;
                inst.blocked = blocked;
                inst.solved = solved;
            }
            AgentEvent::Status { state, detail } => {
                inst.thinking_open = false;
                if state == "running" && inst.status == AgentStatus::Running {
                    inst.activity = detail;
                }
            }
            AgentEvent::Error(text) => {
                inst.logs.push(AgentLog::error(text));
                inst.logs_dirty = true;
                inst.thinking_open = false;
                self.dirty = true;
            }
            AgentEvent::Done(result) => {
                let status = inst.status.resulting_status(&result);
                inst.status = status;
                inst.activity.clear();
                inst.thinking_open = false;
                inst.elapsed_base = inst
                    .started
                    .take()
                    .map(|start| start.elapsed().as_secs_f64())
                    .unwrap_or(inst.elapsed_base);
                if let Some(calls) = result.get("calls").and_then(Value::as_i64) {
                    inst.calls = calls;
                }
                if let Some(actions) = result.get("actions").and_then(Value::as_i64) {
                    inst.actions = actions;
                }
                if let Some(applied) = result.get("applied").and_then(Value::as_i64) {
                    inst.applied = applied;
                }
                if let Some(blocked) = result.get("blocked").and_then(Value::as_i64) {
                    inst.blocked = blocked;
                }
                if let Some(usage) = result.get("usage") {
                    if let Some(n) = usage.get("prompt_tokens").and_then(Value::as_i64) {
                        inst.prompt_tokens = n;
                    }
                    if let Some(n) = usage.get("completion_tokens").and_then(Value::as_i64) {
                        inst.completion_tokens = n;
                    }
                }
                if status == AgentStatus::Solved {
                    inst.solved = true;
                }
                inst.tx = None;
                inst.rx = None;
                inst.cancel = None;
                self.dirty = true;
            }
        }
    }

    fn select_tab(&mut self, id: u64) {
        if self.selected != Some(id) {
            self.selected = Some(id);
            self.stage_anim = 0.;
            self.dirty = true;
        }
    }

    fn open_tab(&mut self, id: u64) {
        if self.index_of(id).is_none() {
            return;
        }
        if !self.open_tabs.contains(&id) {
            self.open_tabs.push(id);
        }
        let changed = self.selected != Some(id);
        self.selected = Some(id);
        if self.view != AgentView::Tabs {
            self.set_view(AgentView::Tabs);
        } else if changed {
            self.stage_anim = 0.;
        }
        self.dirty = true;
    }

    fn close_tab(&mut self, id: u64) {
        let Some(pos) = self.open_tabs.iter().position(|&tab| tab == id) else {
            return;
        };
        self.open_tabs.remove(pos);
        if self.selected == Some(id) {
            self.selected = self.open_tabs.get(pos).copied().or_else(|| {
                pos.checked_sub(1)
                    .and_then(|i| self.open_tabs.get(i).copied())
            });
            self.stage_anim = 0.;
        }
        self.dirty = true;
    }

    fn set_view(&mut self, view: AgentView) {
        if self.view == view {
            return;
        }
        self.prev_view = Some(self.view);
        self.view = view;
        self.view_t = 0.;
        self.dirty = true;
    }

    fn toggle_view(&mut self) {
        match self.view {
            AgentView::Tabs => self.set_view(AgentView::Overview),
            AgentView::Overview => self.set_view(AgentView::Tabs),
        }
    }

    fn stop_instance(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let inst = &mut self.instances[index];
        if inst.status == AgentStatus::Running {
            if let Some(cancel) = &inst.cancel {
                cancel.store(true, Ordering::Relaxed);
                inst.status = AgentStatus::Stopping;
                inst.activity = "stopping".into();
            } else {
                inst.status = AgentStatus::Stopped;
                inst.activity.clear();
                inst.elapsed_base = inst
                    .started
                    .take()
                    .map(|start| start.elapsed().as_secs_f64())
                    .unwrap_or(inst.elapsed_base);
            }
            self.dirty = true;
        }
    }

    fn delete_instance(&mut self, id: u64) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let inst = self.instances.remove(index);
        if let Some(cancel) = &inst.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.open_tabs.retain(|&tab| tab != id);
        if self.selected == Some(id) {
            self.selected = self.open_tabs.last().copied();
            self.stage_anim = 0.;
        }
        let runs = agent_home().join("runs");
        if inst.run_dir.starts_with(&runs) && !inst.run_dir.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&inst.run_dir);
        }
        self.dirty = true;
    }
}

fn board_colors(board: &Board) -> Option<Vec<C>> {
    board.palette().map(|colors| {
        colors
            .into_iter()
            .map(|[r, g, b]| C::from_rgb(r, g, b))
            .collect()
    })
}

#[allow(clippy::too_many_arguments)]
fn draw_board(
    p: &Painter,
    board: &Board,
    surfaces: &[Surface],
    cam: Camera,
    center: Pos2,
    scale: f32,
    preview: Option<&(Path, f64)>,
    cut_lines: f32,
) {
    let custom = board_colors(board);
    let palette = custom.as_deref().unwrap_or(&scene::PALETTE);
    let unit = scene::fit_unit(surfaces, scale);
    let style = scene::RenderStyle { cut_lines };
    scene::Scene::new_with_style(surfaces, cam, center, unit, preview, palette, style)
        .draw(p, None);
}

fn block_reason(lang: Lang, reason: &Block) -> String {
    match reason {
        Block::Contact { angle, .. } => {
            if lang.zh() {
                format!("碰撞 · {:.1}°", angle.abs().to_degrees())
            } else {
                format!("Collision · {:.1}°", angle.abs().to_degrees())
            }
        }
        Block::Straddles { .. } => ui::t(lang, "Bandaged", "捆绑").into(),
        Block::WholePuzzle => ui::t(lang, "Whole puzzle", "整体转动").into(),
        Block::FixedLayer { .. } => ui::t(lang, "Fixed layer", "固定层").into(),
        Block::NoStop => ui::t(lang, "No stop", "无停靠").into(),
        Block::EmptyLayer => ui::t(lang, "Empty layer", "空层").into(),
        Block::UnknownTurn => ui::t(lang, "Unknown move", "未知步骤").into(),
    }
}

fn status_color(status: AgentStatus, pal: &Palette, now: f32) -> C {
    match status {
        AgentStatus::Running => {
            let pulse = 0.65 + 0.35 * (now * 4.5).sin();
            ui::fade(pal.accent, pulse)
        }
        AgentStatus::Stopping => amber(),
        AgentStatus::Solved => green(),
        AgentStatus::Stopped | AgentStatus::Budget => pal.muted,
        AgentStatus::Error => red(),
    }
}

fn activity_text(lang: Lang, activity: &str) -> &'static str {
    match activity {
        "scrambling" => ui::t(lang, "Scrambling", "打乱中"),
        "thinking" => ui::t(lang, "Thinking", "思考中"),
        "generating" => ui::t(lang, "Generating", "生成中"),
        "acting" => ui::t(lang, "Turning", "转动中"),
        "stopping" => ui::t(lang, "Stopping", "正在结束"),
        _ => "",
    }
}

fn action_summary(action: &Value) -> String {
    let op = action.get("op").and_then(Value::as_str).unwrap_or("action");
    let Some(map) = action.as_object() else {
        return op.to_owned();
    };
    let mut parts = Vec::new();
    for (key, value) in map {
        if key == "op" {
            continue;
        }
        let text = match value {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            other => other.to_string(),
        };
        parts.push(format!("{key}={text}"));
    }
    if parts.is_empty() {
        format!("{op}()")
    } else {
        format!("{op}({})", parts.join(", "))
    }
}

fn receipt_summary(receipt: &Value, lang: Lang) -> (String, C) {
    if let Some(error) = receipt.get("error").and_then(Value::as_str) {
        return (format!("{}: {error}", ui::t(lang, "Error", "错误")), red());
    }
    if let Some(outcome) = receipt.get("outcome").and_then(Value::as_str) {
        let solved = receipt.get("solved").and_then(Value::as_bool) == Some(true);
        let (text, color) = match outcome {
            "applied" => (ui::t(lang, "Applied", "成功").to_owned(), green()),
            "blocked" => (ui::t(lang, "Blocked", "受阻").to_owned(), amber()),
            _ => (outcome.to_owned(), amber()),
        };
        if solved {
            return (
                format!("{text} · {}", ui::t(lang, "Solved", "已复原")),
                green(),
            );
        }
        return (text, color);
    }
    if let Some(saved) = receipt.get("saved").and_then(Value::as_i64) {
        return (
            format!("{} #{saved}", ui::t(lang, "Saved", "已保存")),
            green(),
        );
    }
    if let Some(deleted) = receipt.get("deleted").and_then(Value::as_i64) {
        return (
            format!("{} #{deleted}", ui::t(lang, "Deleted", "已删除")),
            green(),
        );
    }
    if receipt.get("solved").and_then(Value::as_bool) == Some(true) {
        return (ui::t(lang, "Solved", "已复原").to_owned(), green());
    }
    (ui::t(lang, "Done", "完成").to_owned(), C::from_gray(140))
}

fn puzzle_label(index: usize, zh: bool) -> String {
    cubes()
        .get(index)
        .map(|spec| spec.display_name(zh).to_owned())
        .unwrap_or_else(|| {
            ui::t(if zh { Lang::Zh } else { Lang::En }, "Unknown", "未知").to_owned()
        })
}

impl Cubex {
    fn open_new_agent_dialog(&mut self) {
        if self.agent.new_dialog.is_some() {
            return;
        }
        let model_id = self.settings.ai_configs.first().map(|c| c.id);
        self.agent.new_dialog = Some(NewAgentDialog {
            model_id,
            research: false,
            puzzle_query: String::new(),
            highlight: Some(0),
            preview: None,
            error: None,
            focus_search: true,
        });
    }

    fn create_agent_instance(
        &mut self,
        cfg: &AiConfig,
        puzzle_index: usize,
        research: bool,
    ) -> Result<(), String> {
        if puzzle_index >= cubes().len() {
            return Err(ui::t(self.lang(), "Unknown puzzle", "未知魔方").into());
        }
        let model = cfg.model.trim().to_owned();
        let key = cfg.api_key.trim().to_owned();
        let base_url = cfg.base_url.trim().to_owned();
        if model.is_empty() || key.is_empty() {
            return Err(ui::t(
                self.lang(),
                "Model and API key are required",
                "需要填写模型和 API Key",
            )
            .into());
        }
        let base_url = if base_url.is_empty() {
            cubex::agent::DEFAULT_BASE_URL.to_owned()
        } else {
            base_url
        };
        let spec = &cubes()[puzzle_index];
        let initial_board = std::panic::catch_unwind(|| Board::load(puzzle_index))
            .map_err(|_| ui::t(self.lang(), "Failed to load puzzle", "魔方加载失败").to_owned())?;
        let id = self.agent.next_id;
        self.agent.next_id += 1;
        let run_dir = new_run_dir(id, &spec.id);
        fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
        let created_unix = now_unix();
        let surfaces = initial_board.observe();
        let mut inst = AgentInstance {
            id,
            puzzle: puzzle_index,
            puzzle_id: spec.id.clone(),
            model,
            base_url,
            reasoning: cfg.reasoning.clone(),
            research,
            created_unix,
            setup_moves: Vec::new(),
            moves: Vec::new(),
            solved: initial_board.is_solved(),
            surfaces,
            board: initial_board,
            camera: Camera::default(),
            status: AgentStatus::Stopped,
            activity: String::new(),
            logs: Vec::new(),
            run_dir: run_dir.clone(),
            elapsed_base: 0.,
            started: None,
            calls: 0,
            actions: 0,
            applied: 0,
            blocked: 0,
            prompt_tokens: 0,
            completion_tokens: 0,
            cancel: None,
            tx: None,
            rx: None,
            drag: None,
            preview: None,
            animation: None,
            run_start: 0,
            blocked_move: None,
            draft: String::new(),
            logs_dirty: true,
            thinking_open: false,
            just_changed: false,
        };
        inst.start(key, self.settings.appearance.scramble_ratio, run_dir);
        self.agent.instances.push(inst);
        self.agent.open_tab(id);
        self.agent.mark_dirty();
        Ok(())
    }

    fn restart_agent(&mut self, index: usize) {
        let lang = self.lang();
        let inst = &mut self.agent.instances[index];
        if !inst.can_restart() {
            return;
        }
        let config = self.settings.ai_configs.iter().find(|cfg| {
            let url = cfg.base_url.trim();
            let url = if url.is_empty() {
                cubex::agent::DEFAULT_BASE_URL
            } else {
                url
            };
            cfg.model.trim() == inst.model && url == inst.base_url && !cfg.api_key.trim().is_empty()
        });
        let next_reasoning = config.map(|cfg| cfg.reasoning.clone());
        let restart = || -> Result<_, String> {
            let cfg = config.ok_or_else(|| {
                ui::t(
                    lang,
                    "Check the model and API key in Settings",
                    "请在设置中检查模型和 API Key",
                )
                .to_owned()
            })?;
            let run_dir =
                inst.run_dir
                    .join(format!("restart-{}-{:08x}", now_unix(), fastrand::u32(..)));
            fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
            Ok((cfg.api_key.trim().to_owned(), run_dir))
        };
        match restart() {
            Ok((key, run_dir)) => {
                if let Some(reasoning) = next_reasoning {
                    inst.reasoning = reasoning;
                }
                inst.logs.push(AgentLog::info(
                    "restart",
                    ui::t(lang, "Restarted", "已重新启动").into(),
                ));
                inst.calls = 0;
                inst.actions = 0;
                inst.applied = 0;
                inst.blocked = 0;
                inst.prompt_tokens = 0;
                inst.completion_tokens = 0;
                inst.elapsed_base = 0.;
                inst.start(key, self.settings.appearance.scramble_ratio, run_dir);
            }
            Err(message) => inst.logs.push(AgentLog::error(message)),
        }
        inst.logs_dirty = true;
        self.agent.mark_dirty();
    }

    fn agent_send_message(&mut self, index: usize, text: String) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let Some(inst) = self.agent.instances.get_mut(index) else {
            return;
        };
        if inst.status != AgentStatus::Running {
            return;
        }
        if let Some(tx) = &inst.tx {
            if tx.send(text.clone()).is_err() {
                return;
            }
        } else {
            return;
        }
        inst.logs.push(AgentLog::user(text));
        inst.logs_dirty = true;
        inst.draft.clear();
        self.agent.mark_dirty();
    }

    pub fn agent_page(&mut self, ui: &mut Ui, content: Rect, now: f64) {
        let pal = self.palette();
        let lang = self.lang();
        let panel_w = ui::PANEL_WIDTH.min(content.width() * 0.42);
        let panel = Rect::from_min_max(pos2(content.right() - panel_w, content.top()), content.max);
        let stage = Rect::from_min_max(content.min, pos2(panel.left(), content.bottom()));
        self.agent_stage(ui, stage, now, &pal, lang);
        self.agent_control_panel(ui, panel, now, &pal, lang);
        self.agent_new_dialog_window(ui.ctx(), now, &pal, lang);
        self.agent_history_window(ui.ctx(), now, &pal, lang);
        self.agent.persist_if_dirty();
    }

    fn agent_stage(&mut self, ui: &mut Ui, area: Rect, now: f64, pal: &Palette, lang: Lang) {
        if area.width() <= 1. || area.height() <= 1. {
            return;
        }
        let prev = self.agent.prev_view;
        let view = self.agent.view;
        let t = self.agent.view_t.clamp(0., 1.);
        let ease = t * t * (3. - 2. * t);
        if let Some(prev) = prev {
            let alpha = 1. - ease;
            if alpha > 0.01 {
                let offset = vec2(0., -10. * ease);
                let rect = area.translate(offset);
                match prev {
                    AgentView::Tabs => {
                        self.render_agent_tabs(ui, rect, now, pal, lang, alpha, false, false, 1)
                    }
                    AgentView::Overview => {
                        self.render_agent_overview(ui, rect, now, pal, lang, alpha, false, false, 1)
                    }
                }
            }
            let alpha = ease;
            if alpha > 0.01 {
                let offset = vec2(0., 10. * (1. - ease));
                let rect = area.translate(offset);
                match view {
                    AgentView::Tabs => {
                        self.render_agent_tabs(ui, rect, now, pal, lang, alpha, true, true, 0)
                    }
                    AgentView::Overview => {
                        self.render_agent_overview(ui, rect, now, pal, lang, alpha, true, true, 0)
                    }
                }
            }
        } else {
            match view {
                AgentView::Tabs => {
                    self.render_agent_tabs(ui, area, now, pal, lang, 1., true, true, 0)
                }
                AgentView::Overview => {
                    self.render_agent_overview(ui, area, now, pal, lang, 1., true, true, 0)
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_agent_tabs(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        now: f64,
        pal: &Palette,
        lang: Lang,
        alpha: f32,
        interactive: bool,
        _current: bool,
        _salt: u8,
    ) {
        let zh = lang.zh();
        let scope = ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.set_opacity(alpha);
            let bar = Rect::from_min_max(area.min, pos2(area.right(), area.top() + TAB_BAR_H));
            let p = ui.painter().with_clip_rect(area);
            p.rect_filled(bar, 0, pal.bg);
            p.hline(
                bar.x_range(),
                bar.bottom() - 0.5,
                Stroke::new(1.0_f32, pal.line),
            );

            let tabs = self.agent.open_tabs.clone();
            let selected = self.agent.selected;
            let mut clicked_tab: Option<u64> = None;
            let mut close_tab: Option<u64> = None;
            let mut open_new = false;

            {
                ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(8., 0.))), |ui| {
                    ScrollArea::horizontal()
                        .id_salt(if interactive {
                            "agent_tabs_scroll"
                        } else {
                            "agent_tabs_scroll_prev"
                        })
                        .auto_shrink([false, true])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(3., 0.);
                                ui.add_space(2.);
                                for id in tabs {
                                    let Some(inst) = self.agent.instance_ref(id) else {
                                        continue;
                                    };
                                    let spec_zh = cubes()
                                        .get(inst.puzzle)
                                        .map(|s| s.display_name(zh))
                                        .unwrap_or("?");
                                    let title = format!("{spec_zh} #{}", id);
                                    let font = FontId::proportional(12.5);
                                    let text_w = ui
                                        .painter()
                                        .layout_no_wrap(title.clone(), font.clone(), pal.ink)
                                        .size()
                                        .x;
                                    let width = (text_w + 62.).clamp(120., 236.);
                                    let (tab_rect, resp) = ui.allocate_exact_size(
                                        vec2(width, TAB_BAR_H - 5.),
                                        if interactive {
                                            Sense::click()
                                        } else {
                                            Sense::hover()
                                        },
                                    );
                                    let r = Rect::from_min_size(
                                        pos2(
                                            tab_rect.left(),
                                            bar.bottom() - 5. - tab_rect.height(),
                                        ),
                                        tab_rect.size(),
                                    );
                                    let hover = interactive && resp.hovered();
                                    let active = selected == Some(id);
                                    let tab_bg = if active {
                                        pal.surface
                                    } else if hover {
                                        pal.hover
                                    } else {
                                        ui::fade(pal.field, 0.7)
                                    };
                                    let radius = CornerRadius {
                                        nw: 7,
                                        ne: 7,
                                        sw: 0,
                                        se: 0,
                                    };
                                    let painter = ui.painter();
                                    painter.rect_filled(r, radius, tab_bg);
                                    if active {
                                        painter.rect_filled(
                                            Rect::from_min_size(r.min, vec2(r.width(), 2.)),
                                            CornerRadius {
                                                nw: 7,
                                                ne: 7,
                                                sw: 0,
                                                se: 0,
                                            },
                                            pal.accent,
                                        );
                                        painter.rect_stroke(
                                            Rect::from_min_max(
                                                r.min,
                                                pos2(r.right(), r.bottom() + 1.),
                                            ),
                                            radius,
                                            Stroke::new(1.0_f32, pal.line),
                                            StrokeKind::Inside,
                                        );
                                    }
                                    let dot_color = status_color(inst.status, pal, now as f32);
                                    painter.circle_filled(
                                        pos2(r.left() + 14., r.center().y),
                                        3.6,
                                        dot_color,
                                    );
                                    let text_clip = Rect::from_min_max(
                                        pos2(r.left() + 24., r.top()),
                                        pos2(r.right() - 24., r.bottom()),
                                    );
                                    ui::label(
                                        &painter.with_clip_rect(text_clip),
                                        pos2(r.left() + 24., r.center().y - 0.5),
                                        Align2::LEFT_CENTER,
                                        title,
                                        font.size,
                                        if active { pal.ink } else { pal.muted },
                                    );
                                    let close_rect = Rect::from_center_size(
                                        pos2(r.right() - 14., r.center().y),
                                        vec2(22., 22.),
                                    );
                                    let hovering_close = interactive
                                        && ui
                                            .input(|i| i.pointer.hover_pos())
                                            .is_some_and(|pos| close_rect.contains(pos));
                                    if hovering_close {
                                        painter.rect_filled(close_rect, 4, pal.hover);
                                    }
                                    icons::draw(
                                        painter,
                                        Icon::Close,
                                        close_rect.center(),
                                        11.,
                                        if hovering_close { pal.ink } else { pal.muted },
                                    );
                                    if interactive {
                                        if hover || hovering_close {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            let pos = ui.input(|i| i.pointer.interact_pos());
                                            if pos.is_some_and(|pos| close_rect.contains(pos)) {
                                                close_tab = Some(id);
                                            } else {
                                                clicked_tab = Some(id);
                                            }
                                        }
                                    }
                                }
                                let (plus_rect, plus_resp) = ui.allocate_exact_size(
                                    vec2(32., TAB_BAR_H - 5.),
                                    if interactive {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    },
                                );
                                let r = Rect::from_center_size(plus_rect.center(), vec2(26., 26.));
                                let hover = interactive && plus_resp.hovered();
                                if hover {
                                    ui.painter().rect_filled(r, 4, pal.hover);
                                }
                                icons::draw(
                                    ui.painter(),
                                    Icon::Plus,
                                    r.center(),
                                    14.,
                                    if hover { pal.ink } else { pal.muted },
                                );
                                if hover {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                                if interactive && plus_resp.clicked() {
                                    open_new = true;
                                }
                            });
                        });
                });
            }

            let cube_area = Rect::from_min_max(pos2(area.left(), area.top() + TAB_BAR_H), area.max);
            let p = ui.painter().with_clip_rect(cube_area);

            if self.agent.open_tabs.is_empty() || selected.is_none() {
                icons::draw(
                    &p,
                    Icon::Bot,
                    pos2(cube_area.center().x, cube_area.center().y - 46.),
                    48.,
                    ui::fade(pal.faint, 0.9),
                );
                ui::label(
                    &p,
                    pos2(cube_area.center().x, cube_area.center().y + 4.),
                    Align2::CENTER_CENTER,
                    ui::t(lang, "No open Agent tabs", "还没有打开的 Agent 标签页"),
                    15.,
                    pal.ink,
                );
                ui::label(
                    &p,
                    pos2(cube_area.center().x, cube_area.center().y + 28.),
                    Align2::CENTER_CENTER,
                    ui::t(
                        lang,
                        "Create a new instance or restore one from history.",
                        "新建一个实例，或从历史记录恢复标签页。",
                    ),
                    12.5,
                    pal.muted,
                );
                let btn_rect = Rect::from_center_size(
                    pos2(cube_area.center().x, cube_area.center().y + 74.),
                    vec2(176., 38.),
                );
                let resp = ui.interact(
                    btn_rect,
                    ui.make_persistent_id("agent_empty_new"),
                    if interactive {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let kind = BtnKind::Primary;
                let hovered = interactive && resp.hovered();
                let bg = if hovered {
                    pal.accent_hover
                } else {
                    pal.accent
                };
                eui_button_paint(&p, btn_rect, bg, C::TRANSPARENT, pal);
                let fg = pal.on_accent;
                let font = FontId::proportional(13.5);
                let text = ui::t(lang, "New Agent instance", "新建 Agent 实例");
                let tw = p.layout_no_wrap(text.to_owned(), font.clone(), fg).size().x;
                let start = btn_rect.center().x - (tw + 22.) / 2.;
                icons::draw(
                    &p,
                    Icon::Plus,
                    pos2(start + 7., btn_rect.center().y),
                    15.,
                    fg,
                );
                p.text(
                    pos2(start + 22., btn_rect.center().y - 0.5),
                    Align2::LEFT_CENTER,
                    text,
                    font,
                    fg,
                );
                if hovered {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let _ = kind;
                if interactive && resp.clicked() {
                    open_new = true;
                }
            } else if let Some(index) = self.agent.selected_index() {
                let stage_anim = self.agent.stage_anim;
                let eased = {
                    let t = stage_anim.clamp(0., 1.);
                    t * t * (3. - 2. * t)
                };
                let anim_scale = 0.985 + 0.015 * eased;
                self.render_agent_single(
                    ui,
                    cube_area,
                    index,
                    now,
                    pal,
                    lang,
                    interactive,
                    anim_scale,
                );
            }

            if let Some(id) = clicked_tab {
                self.agent.select_tab(id);
            }
            if let Some(id) = close_tab {
                self.agent.close_tab(id);
            }
            if open_new {
                self.open_new_agent_dialog();
            }
        });
        let _ = scope;
    }

    #[allow(clippy::too_many_arguments)]
    fn render_agent_single(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        index: usize,
        now: f64,
        pal: &Palette,
        lang: Lang,
        interactive: bool,
        anim_scale: f32,
    ) {
        let zh = lang.zh();
        let cut_lines = self.settings.appearance.cut_lines;
        let hide_axes = self.settings.appearance.hide_axes;
        let p = ui.painter().with_clip_rect(area);
        let center = area.center();
        let ptr = ui.input(|i| i.pointer.clone());
        let mut dirty = false;

        {
            let inst = &mut self.agent.instances[index];
            let scale =
                area.width().min(area.height()) * 0.72 / 5.94 * inst.camera.zoom * anim_scale;

            if interactive && ptr.hover_pos().is_some_and(|pos| area.contains(pos)) {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0. {
                    inst.camera.zoom =
                        (inst.camera.zoom * (scroll * 0.0025).exp()).clamp(0.55, 1.5);
                }
            }

            if interactive
                && inst.status.can_turn()
                && !ui.ctx().wants_keyboard_input()
                && self.agent.new_dialog.is_none()
                && !self.agent.history_open
            {
                let mut pressed: Vec<(String, bool, bool)> = Vec::new();
                ui.input(|i| {
                    for (key, name) in [
                        (Key::R, "R"),
                        (Key::U, "U"),
                        (Key::F, "F"),
                        (Key::L, "L"),
                        (Key::D, "D"),
                        (Key::B, "B"),
                        (Key::M, "M"),
                        (Key::E, "E"),
                        (Key::S, "S"),
                    ] {
                        if i.key_pressed(key) && !i.modifiers.command && !i.modifiers.alt {
                            pressed.push((
                                name.to_owned(),
                                i.modifiers.shift,
                                i.key_down(Key::Space),
                            ));
                        }
                    }
                });
                for (name, shift, space) in pressed {
                    let Some(turn) = Turn::parse(&name) else {
                        continue;
                    };
                    let wide = matches!(inst.board, Board::Puppet(_)) && turn.layer < 0;
                    let turn = if shift ^ wide { turn.inverse() } else { turn };
                    if let Some(name) = inst.board.key(turn, space) {
                        inst.apply_user_turn(&name);
                        dirty = true;
                    }
                }
            }

            if interactive {
                let pos = ptr.interact_pos();
                if let Some(pos) = pos {
                    if area.contains(pos)
                        && ptr.any_pressed()
                        && inst.drag.is_none()
                        && inst.status.can_turn()
                    {
                        let hit = if ptr.primary_down() {
                            let custom = board_colors(&inst.board);
                            let palette = custom.as_deref().unwrap_or(&scene::PALETTE);
                            scene::Scene::new_with_style(
                                &inst.surfaces,
                                inst.camera,
                                center,
                                scene::fit_unit(&inst.surfaces, scale),
                                inst.preview.as_ref(),
                                palette,
                                scene::RenderStyle { cut_lines },
                            )
                            .pick(pos)
                        } else {
                            None
                        };
                        inst.drag = Some(AgentDrag {
                            start: pos,
                            hit,
                            locked: None,
                        });
                    }
                    if inst.drag.is_none()
                        && area.contains(pos)
                        && ptr.any_pressed()
                        && inst.status.is_working()
                    {
                        inst.drag = Some(AgentDrag {
                            start: pos,
                            hit: None,
                            locked: None,
                        });
                    }
                    let drag = inst.drag.take();
                    if let Some(mut d) = drag {
                        let delta = pos - d.start;
                        if let Some(hit) = d.hit {
                            inst.drag = Some(d);
                            let half = ui.input(|i| i.key_down(Key::Space));
                            inst.drag_turn(hit, delta, scale, half);
                            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        } else {
                            inst.camera.orbit(delta);
                            d.start = pos;
                            inst.drag = Some(d);
                            ui.ctx().set_cursor_icon(CursorIcon::Grab);
                        }
                    } else if area.contains(pos) && inst.status.can_turn() {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    }
                }
                if !ptr.any_down() && inst.drag.take().is_some() && inst.status.can_turn() {
                    inst.release_drag();
                    dirty = true;
                }
            }
            if inst.just_changed {
                inst.just_changed = false;
                dirty = true;
            }
        }
        if dirty {
            self.agent.mark_dirty();
        }

        let inst = &self.agent.instances[index];
        let scale = area.width().min(area.height()) * 0.72 / 5.94 * inst.camera.zoom * anim_scale;

        // Shadow.
        for i in 0..18 {
            let a = 1. - i as f32 / 22.;
            p.add(Shape::ellipse_filled(
                center + vec2(0., scale * 2.37),
                vec2(scale * 1.8 * a, scale * 0.23 * a),
                C::from_black_alpha(if self.dark { 10 } else { 3 }),
            ));
        }
        let preview = inst.preview.as_ref();
        draw_board(
            &p,
            &inst.board,
            &inst.surfaces,
            inst.camera,
            center,
            scale,
            preview,
            cut_lines,
        );

        if matches!(inst.board, Board::Puppet(_)) {
            ui::label(
                &p,
                pos2(area.center().x, area.bottom() - 16.),
                Align2::CENTER_BOTTOM,
                "L D B → r u f     Shift → '     Space → 2",
                12.,
                pal.muted,
            );
        }

        // Top-left overlay.
        let spec = &cubes()[inst.puzzle.min(cubes().len() - 1)];
        ui::label(
            &p,
            pos2(area.left() + 24., area.top() + 22.),
            Align2::LEFT_TOP,
            spec.display_name(zh),
            15.,
            pal.ink,
        );
        let dot = status_color(inst.status, pal, now as f32);
        p.circle_filled(pos2(area.left() + 30., area.top() + 48.), 4., dot);
        let status_line = if inst.status == AgentStatus::Running
            && !activity_text(lang, &inst.activity).is_empty()
        {
            format!(
                "{} · {}",
                inst.status.label(lang),
                activity_text(lang, &inst.activity)
            )
        } else {
            inst.status.label(lang).to_owned()
        };
        let mut x = area.left() + 40.;
        let font = FontId::proportional(12.);
        let w = p
            .layout_no_wrap(status_line.clone(), font.clone(), pal.muted)
            .size()
            .x;
        p.text(
            pos2(x, area.top() + 48.),
            Align2::LEFT_CENTER,
            status_line,
            font.clone(),
            pal.muted,
        );
        x += w + 10.;
        if inst.status.is_working() {
            let text = ui::t(lang, "Locked while running", "模型运行中 · 已锁定");
            icons::draw(
                &p,
                Icon::Lock,
                pos2(x + 6., area.top() + 48.),
                12.,
                pal.faint,
            );
            p.text(
                pos2(x + 16., area.top() + 48.),
                Align2::LEFT_CENTER,
                text,
                font,
                pal.faint,
            );
        }

        if let Some((name, reason)) = &inst.blocked_move {
            let why = block_reason(lang, reason);
            ui::label(
                &p,
                pos2(area.left() + 24., area.top() + 68.),
                Align2::LEFT_TOP,
                format!("{name} · {why}"),
                12.5,
                pal.accent,
            );
        }

        if !hide_axes {
            let at = pos2(area.right() - 46., area.top() + 42.);
            let frame = inst.board.frame();
            let cam = inst.camera;
            for (i, name) in ["R", "U", "F"].into_iter().enumerate() {
                let v = cam.vector(frame * glam::DVec3::AXES[i]);
                p.line_segment(
                    [at, at + v * 22.],
                    Stroke::new(1.4_f32, ui::with_alpha(pal.muted, 170)),
                );
                ui::label(
                    &p,
                    at + v * 34.,
                    Align2::CENTER_CENTER,
                    name,
                    11.5,
                    pal.muted,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_agent_overview(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        now: f64,
        pal: &Palette,
        lang: Lang,
        alpha: f32,
        interactive: bool,
        _current: bool,
        _salt: u8,
    ) {
        let zh = lang.zh();
        let cut_lines = self.settings.appearance.cut_lines;
        let p = ui.painter().with_clip_rect(area);
        p.rect_filled(area, 0, pal.bg);
        let header_h = 46.;
        let ids: Vec<u64> = self
            .agent
            .open_tabs
            .iter()
            .copied()
            .filter(|id| self.agent.instances.iter().any(|i| i.id == *id))
            .collect();
        let count = ids.len();
        let running = ids
            .iter()
            .filter_map(|id| self.agent.instances.iter().find(|i| i.id == *id))
            .filter(|i| i.status == AgentStatus::Running)
            .count();
        ui::label(
            &p,
            pos2(area.left() + 24., area.top() + 20.),
            Align2::LEFT_TOP,
            ui::t(lang, "Open instances", "打开的实例"),
            16.,
            ui::fade(pal.ink, alpha),
        );
        let sub = if zh {
            format!("共 {count} 个 · {running} 个运行中")
        } else {
            format!("{count} total · {running} running")
        };
        ui::label(
            &p,
            pos2(area.left() + 24., area.top() + 42.),
            Align2::LEFT_TOP,
            sub,
            11.5,
            ui::fade(pal.muted, alpha),
        );
        ui::label(
            &p,
            pos2(area.right() - 24., area.top() + 28.),
            Align2::RIGHT_CENTER,
            ui::t(
                lang,
                "Click any view to return to tabs",
                "点击任意画面进入标签页视图",
            ),
            11.5,
            ui::fade(pal.muted, alpha),
        );

        let grid_area = Rect::from_min_max(
            pos2(area.left(), area.top() + header_h),
            pos2(area.right(), area.bottom()),
        );
        if ids.is_empty() {
            icons::draw(
                &p,
                Icon::Grid,
                pos2(grid_area.center().x, grid_area.center().y - 36.),
                44.,
                ui::fade(pal.faint, alpha),
            );
            ui::label(
                &p,
                pos2(grid_area.center().x, grid_area.center().y + 12.),
                Align2::CENTER_CENTER,
                ui::t(lang, "No open Agent instances", "暂无打开的 Agent 实例"),
                14.5,
                ui::fade(pal.ink, alpha),
            );
            let btn_rect = Rect::from_center_size(
                pos2(grid_area.center().x, grid_area.center().y + 58.),
                vec2(176., 38.),
            );
            let resp = ui.interact(
                btn_rect,
                ui.make_persistent_id("agent_grid_empty_new"),
                if interactive {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hovered = interactive && resp.hovered();
            let bg = if hovered {
                pal.accent_hover
            } else {
                pal.accent
            };
            eui_button_paint(&p, btn_rect, bg, C::TRANSPARENT, pal);
            let fg = pal.on_accent;
            let font = FontId::proportional(13.5);
            let text = ui::t(lang, "New Agent instance", "新建 Agent 实例");
            let tw = p.layout_no_wrap(text.to_owned(), font.clone(), fg).size().x;
            let start = btn_rect.center().x - (tw + 22.) / 2.;
            icons::draw(
                &p,
                Icon::Plus,
                pos2(start + 7., btn_rect.center().y),
                15.,
                fg,
            );
            p.text(
                pos2(start + 22., btn_rect.center().y - 0.5),
                Align2::LEFT_CENTER,
                text,
                font,
                fg,
            );
            if hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if interactive && resp.clicked() {
                self.open_new_agent_dialog();
            }
            return;
        }

        let n = ids.len();
        let cols = if n <= 1 {
            1
        } else if n <= 4 {
            2
        } else if n <= 9 {
            3
        } else {
            ((n as f32).sqrt().ceil() as usize).clamp(4, 4)
        };
        let rows = n.div_ceil(cols);
        let pad = 16.;
        let gap = 12.;
        let tile_w = (grid_area.width() - pad * 2. - gap * (cols as f32 - 1.)) / cols as f32;
        let tile_h = (grid_area.height() - pad * 1.0 - gap * (rows as f32 - 1.)) / rows as f32;
        let mut clicked: Option<u64> = None;
        for (i, &id) in ids.iter().enumerate() {
            let Some(index) = self.agent.index_of(id) else {
                continue;
            };
            let col = i % cols;
            let row = i / cols;
            let rect = Rect::from_min_size(
                pos2(
                    grid_area.left() + pad + col as f32 * (tile_w + gap),
                    grid_area.top() + pad * 0.5 + row as f32 * (tile_h + gap),
                ),
                vec2(tile_w.max(40.), tile_h.max(40.)),
            );
            let resp = ui.interact(
                rect,
                Id::new(("agent_grid_tile", id)),
                if interactive {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hovered = interactive && resp.hovered();
            let inst = &self.agent.instances[index];
            p.rect_filled(rect, 8, pal.surface);
            p.rect_stroke(
                rect,
                8,
                Stroke::new(
                    if hovered { 1.6_f32 } else { 1.0_f32 },
                    if hovered { pal.accent } else { pal.line },
                ),
                StrokeKind::Inside,
            );
            let info_h = 68.;
            let cube_rect =
                Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - info_h));
            let scale = cube_rect.width().min(cube_rect.height()) * 0.78 / 5.94;
            draw_board(
                &p,
                &inst.board,
                &inst.surfaces,
                inst.camera,
                cube_rect.center(),
                scale,
                inst.preview.as_ref(),
                cut_lines,
            );
            let bar_top = rect.bottom() - info_h;
            p.hline(rect.x_range(), bar_top, Stroke::new(1.0_f32, pal.line));
            let pad_x = 12.;
            let spec = &cubes()[inst.puzzle.min(cubes().len() - 1)];
            let name = format!("{} #{}", spec.display_name(zh), id);
            let clip = Rect::from_min_max(
                pos2(rect.left() + pad_x, bar_top),
                pos2(rect.right() - pad_x, bar_top + 23.),
            );
            ui::label(
                &p.with_clip_rect(clip),
                pos2(rect.left() + pad_x, bar_top + 13.),
                Align2::LEFT_CENTER,
                name,
                13.,
                pal.ink,
            );
            let dot = status_color(inst.status, pal, now as f32);
            p.circle_filled(pos2(rect.left() + pad_x + 3.5, bar_top + 35.), 3.4, dot);
            let mut status_text = inst.status.label(lang).to_owned();
            if inst.status == AgentStatus::Running && !inst.activity.is_empty() {
                let act = activity_text(lang, &inst.activity);
                if !act.is_empty() {
                    status_text = format!("{} · {act}", status_text);
                }
            }
            let stats = format!(
                "{} {}   {} {}",
                ui::t(lang, "Steps", "步数"),
                inst.steps(),
                ui::t(lang, "Time", "用时"),
                ui::format_time(inst.elapsed())
            );
            let stats_w = p
                .layout_no_wrap(stats.clone(), FontId::proportional(11.), pal.muted)
                .size()
                .x;
            let status_clip = Rect::from_min_max(
                pos2(rect.left() + pad_x + 12., bar_top + 24.),
                pos2(rect.right() - pad_x - stats_w - 8., bar_top + 48.),
            );
            ui::label(
                &p.with_clip_rect(status_clip),
                pos2(rect.left() + pad_x + 12., bar_top + 35.),
                Align2::LEFT_CENTER,
                status_text,
                11.,
                pal.muted,
            );
            p.text(
                pos2(rect.right() - pad_x, bar_top + 35.),
                Align2::RIGHT_CENTER,
                stats,
                FontId::proportional(11.),
                pal.muted,
            );
            let token_stats = format!(
                "{} {} · {} {} · {} {}",
                ui::t(lang, "Tokens", "Token"),
                format_tokens(inst.total_tokens()),
                ui::t(lang, "Input", "输入"),
                format_tokens(inst.prompt_tokens),
                ui::t(lang, "Output", "输出"),
                format_tokens(inst.completion_tokens),
            );
            let token_clip = Rect::from_min_max(
                pos2(rect.left() + pad_x, bar_top + 44.),
                pos2(rect.right() - pad_x, bar_top + 64.),
            );
            ui::label(
                &p.with_clip_rect(token_clip),
                pos2(rect.left() + pad_x, bar_top + 54.),
                Align2::LEFT_CENTER,
                token_stats,
                10.,
                pal.faint,
            );
            if hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if interactive && resp.clicked() {
                clicked = Some(id);
            }
        }
        if let Some(id) = clicked {
            self.agent.open_tab(id);
        }
    }

    fn agent_control_panel(
        &mut self,
        ui: &mut Ui,
        panel: Rect,
        now: f64,
        pal: &Palette,
        lang: Lang,
    ) {
        let raw = ui.painter().clone();
        raw.rect_filled(panel, 0, pal.surface);
        raw.vline(
            panel.left() + 0.5,
            panel.y_range(),
            Stroke::new(1.0_f32, pal.line),
        );
        let pad = 20.;
        let inner = Rect::from_min_max(
            pos2(panel.left() + pad, panel.top() + 20.),
            pos2(panel.right() - pad, panel.bottom() - 14.),
        );
        let w = inner.width().max(0.);
        let lang_zh = lang.zh();
        let view = self.agent.view;
        let selected_index = self.agent.selected_index();
        let mut new_clicked = false;
        let mut toggle_clicked = false;
        let mut history_clicked = false;
        let mut view_clicked = false;
        let mut send_text: Option<(usize, String)> = None;

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            let mut y = inner.top();

            // Header and stats.
            let title = if view == AgentView::Overview {
                ui::t(lang, "Global view", "全局视图").to_owned()
            } else if let Some(index) = selected_index {
                let inst = &self.agent.instances[index];
                format!("{} #{}", puzzle_label(inst.puzzle, lang_zh), inst.id)
            } else {
                ui::t(lang, "Agent Mode", "Agent 模式").to_owned()
            };
            ui::label(
                &raw,
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                title,
                16.,
                pal.ink,
            );
            y += 24.;
            let subtitle = if view == AgentView::Overview {
                let total = self
                    .agent
                    .open_tabs
                    .iter()
                    .filter(|id| self.agent.instances.iter().any(|i| i.id == **id))
                    .count();
                let running = self
                    .agent
                    .instances
                    .iter()
                    .filter(|i| {
                        self.agent.open_tabs.contains(&i.id) && i.status == AgentStatus::Running
                    })
                    .count();
                if lang_zh {
                    format!("{total} 个实例 · {running} 个运行中")
                } else {
                    format!("{total} instances · {running} running")
                }
            } else if let Some(index) = selected_index {
                let inst = &self.agent.instances[index];
                let mut sub = inst.model.clone();
                if !inst.base_url.is_empty() {
                    sub.push_str(" · ");
                    sub.push_str(
                        inst.base_url
                            .trim_start_matches("https://")
                            .trim_start_matches("http://"),
                    );
                }
                if let Some(reasoning) = &inst.reasoning {
                    sub.push_str(ui::t(lang, " · Reasoning ", " · 思考 "));
                    sub.push_str(ui::reasoning_name(lang, reasoning));
                }
                sub
            } else {
                ui::t(
                    lang,
                    "Create or restore an instance to begin.",
                    "新建实例或从历史恢复后开始。",
                )
                .to_owned()
            };
            let sub_clip = Rect::from_min_max(pos2(inner.left(), y), pos2(inner.right(), y + 18.));
            ui::label(
                &raw.with_clip_rect(sub_clip),
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                subtitle,
                11.5,
                pal.muted,
            );
            y += 30.;

            // Time, steps and tokens.
            let (elapsed, steps, prompt_tokens, completion_tokens) = if view == AgentView::Overview
            {
                let open: Vec<&AgentInstance> = self
                    .agent
                    .instances
                    .iter()
                    .filter(|i| self.agent.open_tabs.contains(&i.id))
                    .collect();
                let total_steps: i64 = open.iter().map(|i| i.steps()).sum();
                let max_elapsed = open.iter().map(|i| i.elapsed()).fold(0., f64::max);
                let prompt_tokens = open.iter().map(|i| i.prompt_tokens).sum();
                let completion_tokens = open.iter().map(|i| i.completion_tokens).sum();
                (max_elapsed, total_steps, prompt_tokens, completion_tokens)
            } else if let Some(index) = selected_index {
                let inst = &self.agent.instances[index];
                (
                    inst.elapsed(),
                    inst.steps(),
                    inst.prompt_tokens,
                    inst.completion_tokens,
                )
            } else {
                (0., 0, 0, 0)
            };
            ui::label(
                &raw,
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                ui::t(lang, "Time", "用时"),
                12.,
                pal.muted,
            );
            raw.text(
                pos2(inner.left(), y + 17.),
                Align2::LEFT_TOP,
                ui::format_time(elapsed),
                FontId::monospace(28.),
                pal.ink,
            );
            let stat_y = y + 40.;
            ui::label(
                &raw,
                pos2(inner.left() + w, stat_y),
                Align2::RIGHT_CENTER,
                ui::t(lang, "Steps", "步数"),
                12.,
                pal.muted,
            );
            raw.text(
                pos2(inner.left() + w, stat_y + 20.),
                Align2::RIGHT_CENTER,
                steps.to_string(),
                FontId::monospace(22.),
                pal.ink,
            );
            let token_line = if lang_zh {
                format!(
                    "输入 {} · 输出 {} · 合计 {}",
                    prompt_tokens,
                    completion_tokens,
                    prompt_tokens.saturating_add(completion_tokens)
                )
            } else {
                format!(
                    "Input {} · Output {} · Total {}",
                    prompt_tokens,
                    completion_tokens,
                    prompt_tokens.saturating_add(completion_tokens)
                )
            };
            if view == AgentView::Overview {
                let token_clip = Rect::from_min_max(
                    pos2(inner.left(), stat_y + 40.),
                    pos2(inner.right(), stat_y + 58.),
                );
                ui::label(
                    &raw.with_clip_rect(token_clip),
                    pos2(inner.left(), stat_y + 40.),
                    Align2::LEFT_TOP,
                    token_line,
                    10.5,
                    pal.faint,
                );
            } else if let Some(index) = selected_index {
                let inst = &self.agent.instances[index];
                let meta = if lang_zh {
                    format!(
                        "工具 {} · 成功 {} · 受阻 {}",
                        inst.actions, inst.applied, inst.blocked
                    )
                } else {
                    format!(
                        "{} tools · {} applied · {} blocked",
                        inst.actions, inst.applied, inst.blocked
                    )
                };
                let meta_clip = Rect::from_min_max(
                    pos2(inner.left(), stat_y + 40.),
                    pos2(inner.right(), stat_y + 58.),
                );
                ui::label(
                    &raw.with_clip_rect(meta_clip),
                    pos2(inner.left(), stat_y + 40.),
                    Align2::LEFT_TOP,
                    meta,
                    10.5,
                    pal.faint,
                );
                let token_clip = Rect::from_min_max(
                    pos2(inner.left(), stat_y + 55.),
                    pos2(inner.right(), stat_y + 73.),
                );
                ui::label(
                    &raw.with_clip_rect(token_clip),
                    pos2(inner.left(), stat_y + 55.),
                    Align2::LEFT_TOP,
                    token_line,
                    10.5,
                    pal.faint,
                );
            }
            y += 120.;
            raw.hline(
                inner.left()..=inner.right(),
                y,
                Stroke::new(1.0_f32, pal.line),
            );
            y += 14.;
            ui.allocate_new_ui(
                UiBuilder::new().max_rect(Rect::from_min_max(
                    pos2(inner.left(), y),
                    pos2(inner.right(), y + 40.),
                )),
                |ui| {
                    ui.set_width(w);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 40.), Sense::click());
                    ui::paint_button_custom(
                        ui,
                        &resp,
                        r,
                        ui::t(lang, "New Agent instance", "新建 Agent 实例"),
                        Some(Icon::Plus),
                        BtnKind::Primary,
                        true,
                        pal,
                    );
                    if resp.clicked() {
                        new_clicked = true;
                    }
                },
            );
            y += 48.;
            let selected = selected_index.map(|i| &self.agent.instances[i]);
            let restart = selected.is_some_and(AgentInstance::can_restart);
            let enabled = view == AgentView::Tabs
                && (restart || selected.is_some_and(|inst| inst.status == AgentStatus::Running));
            ui.allocate_new_ui(
                UiBuilder::new().max_rect(Rect::from_min_max(
                    pos2(inner.left(), y),
                    pos2(inner.right(), y + 38.),
                )),
                |ui| {
                    ui.set_width(w);
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(w, 38.),
                        if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    ui::paint_button_custom(
                        ui,
                        &resp,
                        r,
                        if restart {
                            ui::t(lang, "Restart instance", "重新启动")
                        } else {
                            ui::t(lang, "Stop instance", "结束实例")
                        },
                        Some(if restart { Icon::Reset } else { Icon::Stop }),
                        BtnKind::Secondary,
                        enabled,
                        pal,
                    );
                    if resp.clicked() {
                        toggle_clicked = true;
                    }
                },
            );
            y += 46.;
            let half_w = ((w - 8.) / 2.).max(0.);
            ui.allocate_new_ui(
                UiBuilder::new().max_rect(Rect::from_min_max(
                    pos2(inner.left(), y),
                    pos2(inner.right(), y + 36.),
                )),
                |ui| {
                    ui.set_width(w);
                    ui.spacing_mut().item_spacing = vec2(8., 0.);
                    ui.horizontal(|ui| {
                        let (r1, resp1) = ui.allocate_exact_size(vec2(half_w, 36.), Sense::click());
                        ui::paint_button_custom(
                            ui,
                            &resp1,
                            r1,
                            ui::t(lang, "History", "历史"),
                            Some(Icon::History),
                            BtnKind::Secondary,
                            true,
                            pal,
                        );
                        if resp1.clicked() {
                            history_clicked = true;
                        }
                        let (r2, resp2) = ui.allocate_exact_size(vec2(half_w, 36.), Sense::click());
                        let (text, icon) = if view == AgentView::Overview {
                            (ui::t(lang, "Back to tabs", "返回标签页"), Icon::Tabs)
                        } else {
                            (ui::t(lang, "Global view", "查看全局"), Icon::Grid)
                        };
                        ui::paint_button_custom(
                            ui,
                            &resp2,
                            r2,
                            text,
                            Some(icon),
                            BtnKind::Secondary,
                            true,
                            pal,
                        );
                        if resp2.clicked() {
                            view_clicked = true;
                        }
                    });
                },
            );
            y += 48.;
            raw.hline(
                inner.left()..=inner.right(),
                y,
                Stroke::new(1.0_f32, pal.line),
            );
            y += 12.;

            // Chat header.
            let chat_enabled = view == AgentView::Tabs && selected_index.is_some();
            let chat_title = ui::t(lang, "Conversation", "对话");
            ui::label(
                &raw,
                pos2(inner.left(), y),
                Align2::LEFT_TOP,
                chat_title,
                12.,
                pal.muted,
            );
            if let Some(index) = selected_index.filter(|_| view == AgentView::Tabs) {
                let count = self.agent.instances[index].logs.len();
                ui::label(
                    &raw,
                    pos2(inner.left() + w, y + 1.),
                    Align2::RIGHT_TOP,
                    count.to_string(),
                    11.,
                    pal.muted,
                );
            }
            y += 22.;

            let input_h = 40.;
            let input_area_h = input_h + 8.;
            let chat_h = (inner.bottom() - y - input_area_h).max(60.);
            let chat_rect =
                Rect::from_min_max(pos2(inner.left(), y), pos2(inner.right(), y + chat_h));
            let input_rect =
                Rect::from_min_max(pos2(inner.left(), inner.bottom() - input_h), inner.max);

            if !chat_enabled {
                let hint = if view == AgentView::Overview {
                    ui::t(
                        lang,
                        "Chat is unavailable in the global view. Click a view to return to tabs.",
                        "全局视图下聊天面板不可用。点击任意画面进入标签页视图。",
                    )
                } else {
                    ui::t(
                        lang,
                        "Open or create an instance to chat.",
                        "打开或新建一个实例后即可对话。",
                    )
                };
                let p = raw.with_clip_rect(chat_rect);
                p.rect_filled(chat_rect, 6, ui::fade(pal.field, 0.65));
                p.rect_stroke(
                    chat_rect,
                    6,
                    Stroke::new(1.0_f32, pal.line),
                    StrokeKind::Inside,
                );
                let galley = p.layout(
                    hint.to_owned(),
                    FontId::proportional(12.),
                    ui::fade(pal.muted, 0.9),
                    chat_rect.width() - 24.,
                );
                p.galley(
                    pos2(
                        chat_rect.left() + 12.,
                        chat_rect.center().y - galley.size().y / 2.,
                    ),
                    galley,
                    pal.muted,
                );
                // Disabled input shell.
                let p = raw.with_clip_rect(input_rect);
                p.rect_filled(input_rect, 4, pal.field);
                p.rect_stroke(
                    input_rect,
                    4,
                    Stroke::new(1.0_f32, pal.line),
                    StrokeKind::Inside,
                );
                p.text(
                    pos2(input_rect.left() + 12., input_rect.center().y),
                    Align2::LEFT_CENTER,
                    ui::t(lang, "Unavailable", "不可用"),
                    FontId::proportional(12.5),
                    pal.faint,
                );
            } else if let Some(index) = selected_index {
                let inst_status = self.agent.instances[index].status;
                let sending =
                    inst_status == AgentStatus::Running && self.agent.instances[index].tx.is_some();
                self.render_agent_chat(
                    ui,
                    chat_rect,
                    input_rect,
                    index,
                    pal,
                    lang,
                    sending,
                    &mut send_text,
                );
            }
        });

        if new_clicked {
            self.open_new_agent_dialog();
        }
        if toggle_clicked && let Some(index) = self.agent.selected_index() {
            let inst = &self.agent.instances[index];
            if inst.can_restart() {
                self.restart_agent(index);
            } else {
                self.agent.stop_instance(inst.id);
            }
        }
        if history_clicked {
            self.agent.history_open = true;
        }
        if view_clicked {
            self.agent.toggle_view();
        }
        if let Some((index, text)) = send_text {
            self.agent_send_message(index, text);
        }
        let _ = now;
    }

    #[allow(clippy::too_many_arguments)]
    fn render_agent_chat(
        &mut self,
        ui: &mut Ui,
        chat_rect: Rect,
        input_rect: Rect,
        index: usize,
        pal: &Palette,
        lang: Lang,
        sending: bool,
        send_out: &mut Option<(usize, String)>,
    ) {
        let logs = &self.agent.instances[index].logs;
        let p = ui.painter();
        p.rect_stroke(
            chat_rect,
            6,
            Stroke::new(1.0_f32, pal.line),
            StrokeKind::Inside,
        );
        let mut draft = self.agent.instances[index].draft.clone();
        let mut do_send = false;

        ui.scope_builder(UiBuilder::new().max_rect(chat_rect.shrink(1.)), |ui| {
            ScrollArea::vertical()
                .id_salt(("agent_chat_scroll", self.agent.instances[index].id))
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0., 6.);
                    ui.add_space(6.);
                    for (i, log) in logs.iter().enumerate() {
                        render_log_entry(ui, log, pal, lang, (self.agent.instances[index].id, i));
                    }
                    ui.add_space(6.);
                });
        });

        ui.scope_builder(UiBuilder::new().max_rect(input_rect), |ui| {
            ui.set_width(input_rect.width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(6., 0.);
                let send_w = 64.;
                let field_w = (input_rect.width() - send_w - 6.).max(60.);
                ui.allocate_ui_with_layout(
                    vec2(field_w, input_rect.height()),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let resp = ui.add_sized(
                            vec2(field_w, input_rect.height()),
                            TextEdit::singleline(&mut draft)
                                .id(Id::new((
                                    "agent_chat_input",
                                    self.agent.instances[index].id,
                                )))
                                .hint_text(if sending {
                                    ui::t(lang, "Message the model…", "给模型发送消息…")
                                } else {
                                    ui::t(lang, "Instance ended", "实例已结束")
                                })
                                .margin(Margin::symmetric(10, 9))
                                .font(FontId::proportional(13.))
                                .interactive(sending),
                        );
                        if sending && resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            do_send = true;
                            resp.request_focus();
                        }
                    },
                );
                let (r, resp) = ui.allocate_exact_size(
                    vec2(send_w, input_rect.height()),
                    if sending && !draft.trim().is_empty() {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let enabled = sending && !draft.trim().is_empty();
                let kind = if enabled {
                    BtnKind::Primary
                } else {
                    BtnKind::Secondary
                };
                ui::paint_button_custom(ui, &resp, r, "", Some(Icon::Send), kind, enabled, pal);
                if resp.clicked() {
                    do_send = true;
                }
            });
        });

        if do_send && sending && !draft.trim().is_empty() {
            *send_out = Some((index, draft.trim().to_owned()));
            do_send = false;
        }
        let _ = do_send;
        // Write back while preserving what the widget changed.
        if let Some(inst) = self.agent.instances.get_mut(index) {
            if send_out.is_some() {
                inst.draft.clear();
            } else {
                inst.draft = draft;
            }
        }
    }

    fn agent_new_dialog_window(&mut self, ctx: &Context, now: f64, pal: &Palette, lang: Lang) {
        let Some(mut dialog) = self.agent.new_dialog.take() else {
            return;
        };
        let zh = lang.zh();
        let screen = ctx.screen_rect();
        let mut close = false;
        let mut goto_settings = false;
        let mut start_clicked = false;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        Area::new(Id::new("agent_new_backdrop"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    r,
                    0,
                    Color32::from_black_alpha(if self.dark { 150 } else { 90 }),
                );
                if resp.clicked() {
                    close = true;
                }
            });

        let w = (screen.width() - 72.).clamp(600., 820.);
        let h = (screen.height() - 72.).clamp(480., 660.);
        let specs = cubes();
        let configs = self.settings.ai_configs.clone();
        if dialog
            .model_id
            .is_some_and(|id| !configs.iter().any(|c| c.id == id))
        {
            dialog.model_id = configs.first().map(|c| c.id);
        }
        let q = dialog.puzzle_query.trim().to_lowercase();
        let matches: Vec<usize> = specs
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                q.is_empty()
                    || s.keywords.contains(&q)
                    || s.id.to_lowercase().contains(&q)
                    || s.name.to_lowercase().contains(&q)
                    || s.name_zh.contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        if dialog.highlight.is_none_or(|idx| !matches.contains(&idx)) {
            dialog.highlight = matches.first().copied();
            if dialog.highlight.is_none() {
                dialog.preview = None;
            }
        }
        if let Some(idx) = dialog.highlight {
            let loaded = dialog.preview.as_ref().is_some_and(|(i, _, _)| *i == idx);
            if !loaded {
                if let Ok(board) = std::panic::catch_unwind(|| Board::load(idx)) {
                    let surfaces = board.observe();
                    dialog.preview = Some((idx, board, surfaces));
                } else {
                    dialog.preview = None;
                }
            }
        }
        let selected_cfg = dialog.model_id;
        let mut new_model: Option<u64> = None;
        let mut new_highlight: Option<usize> = None;

        Window::new("agent_new_dialog")
            .id(Id::new("agent_new_dialog_window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_size([w, h])
            .anchor(Align2::CENTER_CENTER, [0., 0.])
            .order(Order::Foreground)
            .frame(
                Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.line_strong))
                    .corner_radius(CornerRadius::same(8)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                ui.set_width(w);
                ui.add_space(14.);
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.label(
                        RichText::new(ui::t(lang, "New Agent instance", "新建 Agent 实例"))
                            .size(19.)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(14.);
                        let (r, resp) = ui.allocate_exact_size(vec2(30., 30.), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 4, pal.hover);
                        }
                        icons::draw(
                            ui.painter(),
                            Icon::Close,
                            r.center(),
                            15.,
                            if resp.hovered() { pal.ink } else { pal.muted },
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            close = true;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.label(
                        RichText::new(ui::t(
                            lang,
                            "Pick a model and a puzzle, then start the run.",
                            "选择模型与魔方，然后开始运行。",
                        ))
                        .size(12.)
                        .color(pal.muted),
                    );
                });

                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.checkbox(
                        &mut dialog.research,
                        ui::t(
                            lang,
                            "Research mode (workspace files + Lua, slower)",
                            "研究模式（工作区文件 + Lua，较慢）",
                        ),
                    );
                });

                // Step 1: model.
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.label(
                        RichText::new(ui::t(lang, "1 · Model", "1 · 选择模型"))
                            .size(13.5)
                            .color(pal.ink),
                    );
                });
                if configs.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(20.);
                        Frame::NONE
                            .fill(pal.field)
                            .stroke(Stroke::new(1.0_f32, pal.line))
                            .corner_radius(6)
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(w - 40.);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(ui::t(
                                            lang,
                                            "No AI configs yet. Add one in Settings first.",
                                            "尚未配置 AI，请先在设置中添加。",
                                        ))
                                        .size(12.5)
                                        .color(pal.muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui::custom_button(
                                            ui,
                                            vec2(104., 30.),
                                            ui::t(lang, "Open settings", "打开设置"),
                                            None,
                                            BtnKind::Primary,
                                            true,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            goto_settings = true;
                                        }
                                    });
                                });
                            });
                    });
                } else {
                    let list_h = (configs.len() as f32 * 42.).min(96.);
                    ui.horizontal(|ui| {
                        ui.add_space(20.);
                        ui.allocate_ui_with_layout(
                            vec2(w - 40., list_h),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("agent_model_list")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = vec2(0., 4.);
                                        for cfg in &configs {
                                            let selected = selected_cfg == Some(cfg.id);
                                            let (r, resp) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), 38.),
                                                Sense::click(),
                                            );
                                            let painter = ui.painter();
                                            if selected {
                                                painter.rect_filled(
                                                    r,
                                                    5,
                                                    ui::with_alpha(pal.accent, 24),
                                                );
                                                painter.rect_stroke(
                                                    r,
                                                    5,
                                                    Stroke::new(1.0_f32, pal.accent),
                                                    StrokeKind::Inside,
                                                );
                                            } else if resp.hovered() {
                                                painter.rect_filled(r, 5, pal.hover);
                                            }
                                            let clip = Rect::from_min_max(
                                                r.min,
                                                pos2(r.right() - 28., r.max.y),
                                            );
                                            ui::label(
                                                &painter.with_clip_rect(clip),
                                                pos2(r.left() + 10., r.center().y - 7.),
                                                Align2::LEFT_CENTER,
                                                cfg.model.clone(),
                                                13.,
                                                if selected { pal.accent } else { pal.ink },
                                            );
                                            let mut meta = cfg.base_url.clone();
                                            if let Some(reason) = &cfg.reasoning {
                                                meta.push_str(ui::t(
                                                    lang,
                                                    " · Reasoning ",
                                                    " · 思考 ",
                                                ));
                                                meta.push_str(ui::reasoning_name(lang, reason));
                                            }
                                            ui::label(
                                                &painter.with_clip_rect(clip),
                                                pos2(r.left() + 10., r.center().y + 8.),
                                                Align2::LEFT_CENTER,
                                                meta,
                                                10.5,
                                                pal.muted,
                                            );
                                            if selected {
                                                icons::draw(
                                                    painter,
                                                    Icon::Check,
                                                    pos2(r.right() - 16., r.center().y),
                                                    13.,
                                                    pal.accent,
                                                );
                                            }
                                            if resp.hovered() {
                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            }
                                            if resp.clicked() {
                                                new_model = Some(cfg.id);
                                                dialog.error = None;
                                            }
                                        }
                                    });
                            },
                        );
                    });
                }

                // Step 2: puzzle.
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.label(
                        RichText::new(ui::t(lang, "2 · Puzzle", "2 · 选择魔方"))
                            .size(13.5)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(20.);
                        ui.label(
                            RichText::new(format!("{} / {}", matches.len(), specs.len()))
                                .size(11.5)
                                .color(pal.muted),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    let field_w = (w - 40.).max(100.);
                    let left = ui.cursor().min.x;
                    let top = ui.cursor().min.y;
                    let resp = ui.add_sized(
                        vec2(field_w, 36.),
                        TextEdit::singleline(&mut dialog.puzzle_query)
                            .id(Id::new("agent_new_puzzle_search"))
                            .hint_text(ui::t(
                                lang,
                                "Search name, series or keyword…",
                                "搜索名称、系列或关键词…",
                            ))
                            .desired_width(field_w)
                            .margin(Margin::symmetric(30, 9))
                            .font(FontId::proportional(13.)),
                    );
                    if dialog.focus_search {
                        resp.request_focus();
                        dialog.focus_search = false;
                    }
                    icons::draw(
                        ui.painter(),
                        Icon::Search,
                        pos2(left + 15., top + 18.),
                        14.,
                        pal.muted,
                    );
                });

                let body_h = (ui.available_height() - 66.).max(140.);
                let preview_w = 196.;
                let list_w = (w - 40. - 16. - preview_w).max(180.);
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.allocate_ui_with_layout(
                        vec2(list_w, body_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            if matches.is_empty() {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new(ui::t(
                                            lang,
                                            "No matching puzzles",
                                            "未找到魔方",
                                        ))
                                        .size(12.5)
                                        .color(pal.muted),
                                    );
                                });
                                return;
                            }
                            ui.spacing_mut().item_spacing = vec2(0., 0.);
                            ScrollArea::vertical()
                                .id_salt("agent_new_puzzle_list")
                                .auto_shrink([false, false])
                                .show_rows(ui, 42., matches.len(), |ui, range| {
                                    for row in range {
                                        let idx = matches[row];
                                        let spec = &specs[idx];
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 42.),
                                            Sense::click(),
                                        );
                                        let painter = ui.painter();
                                        let highlighted = dialog.highlight == Some(idx);
                                        if highlighted {
                                            painter.rect_filled(
                                                r,
                                                4,
                                                ui::with_alpha(pal.accent, 24),
                                            );
                                            painter.rect_stroke(
                                                r,
                                                4,
                                                Stroke::new(1.0_f32, pal.accent),
                                                StrokeKind::Inside,
                                            );
                                        } else if resp.hovered() {
                                            painter.rect_filled(r, 4, pal.hover);
                                        }
                                        let clip = Rect::from_min_max(
                                            r.min,
                                            pos2(r.right() - 26., r.max.y),
                                        );
                                        let tp = painter.with_clip_rect(clip);
                                        ui::label(
                                            &tp,
                                            pos2(r.left() + 10., r.center().y - 7.),
                                            Align2::LEFT_CENTER,
                                            spec.display_name(zh),
                                            13.,
                                            if highlighted { pal.accent } else { pal.ink },
                                        );
                                        ui::label(
                                            &tp,
                                            pos2(r.left() + 10., r.center().y + 9.),
                                            Align2::LEFT_CENTER,
                                            format!(
                                                "{} · {}",
                                                ui::pieces_text(lang, spec.part_count),
                                                spec.display_size(zh)
                                            ),
                                            10.5,
                                            pal.muted,
                                        );
                                        if highlighted {
                                            icons::draw(
                                                painter,
                                                Icon::Check,
                                                pos2(r.right() - 15., r.center().y),
                                                13.,
                                                pal.accent,
                                            );
                                        }
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            new_highlight = Some(idx);
                                            dialog.error = None;
                                        }
                                    }
                                });
                        },
                    );
                    ui.add_space(12.);
                    ui.allocate_ui_with_layout(
                        vec2(preview_w, body_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(6., 6.);
                            let preview_r = ui
                                .allocate_exact_size(
                                    vec2(preview_w, (body_h - 108.).clamp(130., 240.)),
                                    Sense::hover(),
                                )
                                .0;
                            ui.painter().rect_filled(preview_r, 6, pal.field);
                            ui.painter().rect_stroke(
                                preview_r,
                                6,
                                Stroke::new(1.0_f32, pal.line),
                                StrokeKind::Inside,
                            );
                            if let Some((idx, board, surfaces)) = &dialog.preview {
                                let scale = preview_r.width().min(preview_r.height()) * 0.72 / 5.94;
                                let p = ui.painter().with_clip_rect(preview_r);
                                draw_board(
                                    &p,
                                    board,
                                    surfaces,
                                    Camera::default(),
                                    preview_r.center(),
                                    scale,
                                    None,
                                    self.settings.appearance.cut_lines,
                                );
                                let spec = &specs[*idx];
                                ui::label(
                                    &p,
                                    pos2(preview_r.left() + 10., preview_r.bottom() - 28.),
                                    Align2::LEFT_BOTTOM,
                                    spec.display_name(zh),
                                    12.5,
                                    pal.ink,
                                );
                                ui::label(
                                    &p,
                                    pos2(preview_r.left() + 10., preview_r.bottom() - 10.),
                                    Align2::LEFT_BOTTOM,
                                    format!(
                                        "{} · {}",
                                        ui::pieces_text(lang, spec.part_count),
                                        spec.category.label(zh)
                                    ),
                                    10.5,
                                    pal.muted,
                                );
                            } else {
                                ui::label(
                                    &ui.painter().with_clip_rect(preview_r),
                                    preview_r.center(),
                                    Align2::CENTER_CENTER,
                                    ui::t(lang, "Select a puzzle to preview", "选择魔方以查看预览"),
                                    12.,
                                    pal.muted,
                                );
                            }
                            if let Some(idx) = dialog.highlight {
                                let spec = &specs[idx];
                                ui.label(
                                    RichText::new(spec.display_name(zh))
                                        .size(14.)
                                        .color(pal.ink),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{} · {}",
                                            spec.category.label(zh),
                                            ui::pieces_text(lang, spec.part_count)
                                        ))
                                        .size(11.5)
                                        .color(pal.muted),
                                    )
                                    .wrap(),
                                );
                            }
                        },
                    );
                });

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.add_space(20.);
                        if let Some(error) = &dialog.error {
                            ui.label(RichText::new(error).size(12.).color(red()));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(20.);
                            let can_start = selected_cfg.is_some()
                                && dialog.highlight.is_some()
                                && !configs.is_empty();
                            if ui::custom_button(
                                ui,
                                vec2(112., 36.),
                                ui::t(lang, "Start run", "开始运行"),
                                Some(Icon::Bot),
                                BtnKind::Primary,
                                can_start,
                                pal,
                            )
                            .clicked()
                            {
                                start_clicked = true;
                            }
                            ui.add_space(6.);
                            if ui::custom_button(
                                ui,
                                vec2(84., 36.),
                                ui::t(lang, "Cancel", "取消"),
                                None,
                                BtnKind::Secondary,
                                true,
                                pal,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.);
                });
            });

        if let Some(id) = new_model {
            dialog.model_id = Some(id);
        }
        if let Some(idx) = new_highlight {
            dialog.highlight = Some(idx);
        }
        if start_clicked {
            let cfg = dialog
                .model_id
                .and_then(|id| configs.iter().find(|c| c.id == id).cloned());
            let idx = dialog.highlight;
            match (cfg, idx) {
                (Some(cfg), Some(idx)) => {
                    match self.create_agent_instance(&cfg, idx, dialog.research) {
                        Ok(()) => close = true,
                        Err(error) => dialog.error = Some(error),
                    }
                }
                _ => {
                    dialog.error =
                        Some(ui::t(lang, "Choose a model and a puzzle", "请选择模型和魔方").into());
                }
            }
        }
        if goto_settings {
            self.page = Page::Settings;
            close = true;
        }
        if !close {
            self.agent.new_dialog = Some(dialog);
        }
        let _ = now;
    }

    fn agent_history_window(&mut self, ctx: &Context, now: f64, pal: &Palette, lang: Lang) {
        if !self.agent.history_open {
            return;
        }
        let zh = lang.zh();
        let mut open = true;
        let mut restore: Option<u64> = None;
        let mut delete: Option<u64> = None;
        let screen = ctx.screen_rect();
        let q = self.agent.history_query.trim().to_lowercase();
        let filter = self.agent.history_filter;
        let specs = cubes();
        let mut rows: Vec<&AgentInstance> = self
            .agent
            .instances
            .iter()
            .filter(|inst| filter.matches(inst.status))
            .filter(|inst| {
                if q.is_empty() {
                    return true;
                }
                let spec_name = specs
                    .get(inst.puzzle)
                    .map(|s| s.display_name(zh))
                    .unwrap_or("");
                let spec_name_en = specs
                    .get(inst.puzzle)
                    .map(|s| s.display_name(false))
                    .unwrap_or("");
                let status = inst.status.label(Lang::En);
                let status_zh = inst.status.label(Lang::Zh);
                format!(
                    "{} {} {} {} {} {} {} {}",
                    inst.id,
                    spec_name,
                    spec_name_en,
                    inst.model,
                    status,
                    status_zh,
                    inst.puzzle_id,
                    inst.run_dir.display()
                )
                .to_lowercase()
                .contains(&q)
            })
            .collect();
        rows.sort_by(|a, b| b.created_unix.cmp(&a.created_unix).then(b.id.cmp(&a.id)));

        Window::new(ui::t(lang, "Instance history", "实例历史"))
            .id(Id::new("agent_history_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_pos(pos2(
                screen.center().x - 390.,
                (screen.center().y - 280.).max(40.),
            ))
            .default_size(vec2(780., 560.))
            .min_size(vec2(560., 380.))
            .frame(
                Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.line_strong))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                ui.set_min_height(420.);
                // Search.
                let search_w = ui.available_width().max(200.);
                let left = ui.cursor().min.x;
                let top = ui.cursor().min.y;
                ui.add_sized(
                    vec2(search_w, 36.),
                    TextEdit::singleline(&mut self.agent.history_query)
                        .id(Id::new("agent_history_search"))
                        .hint_text(ui::t(
                            lang,
                            "Search puzzle, model, status or folder…",
                            "搜索魔方、模型、状态或目录…",
                        ))
                        .desired_width(search_w)
                        .margin(Margin::symmetric(30, 9))
                        .font(FontId::proportional(13.)),
                );
                icons::draw(
                    ui.painter(),
                    Icon::Search,
                    pos2(left + 15., top + 18.),
                    14.,
                    pal.muted,
                );
                // Filter chips.
                let mut new_filter = filter;
                ui.horizontal(|ui| {
                    for value in [
                        HistoryFilter::All,
                        HistoryFilter::Running,
                        HistoryFilter::Solved,
                        HistoryFilter::Ended,
                        HistoryFilter::Failed,
                    ] {
                        let selected = filter == value;
                        let text = value.label(lang);
                        let width = 26.
                            + text
                                .chars()
                                .map(|c| if c.is_ascii() { 7.4 } else { 13.5 })
                                .sum::<f32>();
                        if ui::custom_button(
                            ui,
                            vec2(width.max(54.), 28.),
                            text,
                            None,
                            if selected {
                                BtnKind::Primary
                            } else {
                                BtnKind::Secondary
                            },
                            true,
                            pal,
                        )
                        .clicked()
                        {
                            new_filter = value;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                rows.len(),
                                self.agent.instances.len()
                            ))
                            .size(11.5)
                            .color(pal.muted),
                        );
                    });
                });
                self.agent.history_filter = new_filter;
                ui.separator();

                if rows.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.);
                        icons::draw(
                            ui.painter(),
                            Icon::History,
                            ui.cursor().center_top() + vec2(0., 0.),
                            0.,
                            pal.faint,
                        );
                        ui.label(
                            RichText::new(if self.agent.instances.is_empty() {
                                ui::t(lang, "No instance history yet", "暂无实例历史记录")
                            } else {
                                ui::t(lang, "No matching records", "没有匹配的记录")
                            })
                            .size(13.5)
                            .color(pal.muted),
                        );
                    });
                    return;
                }

                let row_h = 92.;
                let mut items: Vec<HistoryRow> = Vec::new();
                for inst in &rows {
                    items.push(HistoryRow {
                        id: inst.id,
                        created: inst.created_unix,
                        puzzle: inst.puzzle,
                        model: inst.model.clone(),
                        run_dir: inst.run_dir.to_string_lossy().into_owned(),
                        status: inst.status,
                        steps: inst.steps(),
                        elapsed: inst.elapsed(),
                        tokens: inst.total_tokens(),
                        solved: inst.solved,
                    });
                }
                ScrollArea::vertical()
                    .id_salt("agent_history_list")
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h + 6., items.len(), |ui, range| {
                        for row in range {
                            let HistoryRow {
                                id,
                                created,
                                puzzle,
                                model,
                                run_dir,
                                status,
                                steps,
                                elapsed,
                                tokens,
                                solved,
                                ..
                            } = &items[row];
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), row_h),
                                Sense::hover(),
                            );
                            let painter = ui.painter();
                            painter.rect_filled(r, 6, pal.field);
                            painter.rect_stroke(
                                r,
                                6,
                                Stroke::new(1.0_f32, pal.line),
                                StrokeKind::Inside,
                            );
                            let dot = status_color(*status, pal, now as f32);
                            painter.circle_filled(pos2(r.left() + 18., r.top() + 22.), 4., dot);
                            let spec_name = specs
                                .get(*puzzle)
                                .map(|s| s.display_name(zh))
                                .unwrap_or("?");
                            let title = format!("{spec_name} #{}", id);
                            ui::label(
                                painter,
                                pos2(r.left() + 30., r.top() + 22.),
                                Align2::LEFT_CENTER,
                                title,
                                13.5,
                                pal.ink,
                            );
                            let line2 = format!("{} · {}", model, format_datetime(*created));
                            ui::label(
                                painter,
                                pos2(r.left() + 30., r.top() + 42.),
                                Align2::LEFT_CENTER,
                                line2,
                                11.,
                                pal.muted,
                            );
                            let status_name = if *solved {
                                ui::t(lang, "Solved", "已复原")
                            } else {
                                status.label(lang)
                            };
                            let line3 = format!(
                                "{} · {} {} · {} {} · {} {}",
                                status_name,
                                ui::t(lang, "Steps", "步数"),
                                steps,
                                ui::t(lang, "Time", "用时"),
                                ui::format_time(*elapsed),
                                ui::t(lang, "Tokens", "Token"),
                                format_tokens(*tokens)
                            );
                            let clip3 = Rect::from_min_max(
                                pos2(r.left() + 30., r.top() + 49.),
                                pos2(r.right() - 220., r.top() + 69.),
                            );
                            ui::label(
                                &painter.with_clip_rect(clip3),
                                pos2(r.left() + 30., r.top() + 60.),
                                Align2::LEFT_CENTER,
                                line3,
                                11.,
                                pal.muted,
                            );
                            let clip_dir = Rect::from_min_max(
                                pos2(r.left() + 30., r.top() + 68.),
                                pos2(r.right() - 220., r.bottom() - 4.),
                            );
                            ui::label(
                                &painter.with_clip_rect(clip_dir),
                                pos2(r.left() + 30., r.top() + 79.),
                                Align2::LEFT_CENTER,
                                run_dir.clone(),
                                9.5,
                                pal.faint,
                            );
                            let _ = resp;
                            // Buttons on the right.
                            let delete_r = Rect::from_center_size(
                                pos2(r.right() - 26., r.center().y),
                                vec2(30., 30.),
                            );
                            let delete_resp = ui.interact(
                                delete_r,
                                Id::new(("agent_history_delete", *id)),
                                Sense::click(),
                            );
                            if delete_resp.hovered() {
                                ui.painter().rect_filled(delete_r, 4, pal.hover);
                            }
                            icons::draw(
                                ui.painter(),
                                Icon::Trash,
                                delete_r.center(),
                                14.,
                                if delete_resp.hovered() {
                                    red()
                                } else {
                                    pal.muted
                                },
                            );
                            if delete_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                delete_resp.clone().on_hover_text(ui::t(
                                    lang,
                                    "Delete permanently",
                                    "永久删除",
                                ));
                            }
                            if delete_resp.clicked() {
                                delete = Some(*id);
                            }
                            let already_open = self.agent.open_tabs.contains(id);
                            let btn_w = 112.;
                            let btn_r = Rect::from_min_max(
                                pos2(r.right() - btn_w - 48., r.center().y - 16.),
                                pos2(r.right() - 48., r.center().y + 16.),
                            );
                            let btn_resp = ui.interact(
                                btn_r,
                                Id::new(("agent_history_restore", *id)),
                                Sense::click(),
                            );
                            ui::paint_button_custom(
                                ui,
                                &btn_resp,
                                btn_r,
                                if already_open {
                                    ui::t(lang, "Open tab", "查看标签页")
                                } else {
                                    ui::t(lang, "Restore tab", "恢复标签页")
                                },
                                None,
                                if already_open {
                                    BtnKind::Secondary
                                } else {
                                    BtnKind::Primary
                                },
                                true,
                                pal,
                            );
                            if btn_resp.clicked() {
                                restore = Some(*id);
                            }
                        }
                    });
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            ui::t(lang, "Debug output", "调试输出"),
                            agent_home().join("runs").display()
                        ))
                        .size(10.5)
                        .color(pal.faint),
                    );
                });
            });

        if let Some(id) = restore {
            self.agent.open_tab(id);
            open = false;
            self.page = Page::Agent;
        }
        if let Some(id) = delete {
            self.agent.delete_instance(id);
            self.agent.persist_if_dirty();
        }
        self.agent.history_open = open;
    }
}

fn eui_button_paint(p: &Painter, r: Rect, bg: C, border: C, pal: &Palette) {
    p.rect_filled(r, 4, bg);
    if border != C::TRANSPARENT {
        p.rect_stroke(r, 4, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    }
    let _ = pal;
}

fn render_log_entry(ui: &mut Ui, log: &AgentLog, pal: &Palette, lang: Lang, key: (u64, usize)) {
    match log.kind.as_str() {
        "user" => {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                Frame::NONE
                    .fill(ui::with_alpha(pal.accent, 40))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_max_width((ui.available_width() - 24.).max(80.));
                        ui.add(
                            egui::Label::new(
                                RichText::new(log.text.clone()).size(12.5).color(pal.ink),
                            )
                            .wrap(),
                        );
                    });
            });
        }
        "say" => {
            Frame::NONE
                .fill(pal.field)
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 2.).max(80.));
                    ui.label(
                        RichText::new(ui::t(lang, "Model", "模型"))
                            .size(10.5)
                            .color(pal.accent),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(log.text.clone()).size(12.5).color(pal.ink))
                            .wrap(),
                    );
                });
        }
        "thinking" => {
            Frame::NONE
                .fill(ui::fade(pal.field, 0.55))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 2.).max(80.));
                    ui.label(
                        RichText::new(ui::t(lang, "Thinking", "思考"))
                            .size(10.5)
                            .color(pal.faint),
                    );
                    // The chat history is itself a ScrollArea. Once this block is
                    // below the outer viewport, available height can reach zero;
                    // match the min height to the cap so the content does not
                    // collapse into just the header.
                    ScrollArea::vertical()
                        .id_salt(("agent_thinking", key))
                        .max_height(88.)
                        .min_scrolled_height(88.)
                        .auto_shrink([false, true])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(RichText::new(&log.text).size(11.5).color(pal.muted))
                                    .wrap(),
                            );
                        });
                });
        }
        "tool" => {
            let action = log.action.clone().unwrap_or(Value::Null);
            let receipt = log.receipt.clone().unwrap_or(Value::Null);
            let summary = action_summary(&action);
            let (outcome, color) = receipt_summary(&receipt, lang);
            Frame::NONE
                .fill(pal.field)
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 2.).max(80.));
                    ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
                        ui.spacing_mut().item_spacing = vec2(6., 0.);
                        let (icon_rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        icons::draw(ui.painter(), Icon::Bot, icon_rect.center(), 12., pal.muted);
                        ui.add(
                            egui::Label::new(
                                RichText::new(summary).size(11.5).monospace().color(pal.ink),
                            )
                            .wrap(),
                        );
                    });
                    ui.horizontal(|ui| {
                        Frame::NONE
                            .fill(ui::with_alpha(color, 30))
                            .corner_radius(3)
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(outcome).size(10.5).color(color));
                            });
                        if let Some(deg) = receipt.get("degrees").and_then(Value::as_f64) {
                            ui.label(
                                RichText::new(format!("{deg:.0}°"))
                                    .size(10.5)
                                    .color(pal.muted),
                            );
                        }
                    });
                });
        }
        "error" => {
            Frame::NONE
                .fill(ui::with_alpha(red(), 24))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 2.).max(80.));
                    ui.label(
                        RichText::new(ui::t(lang, "Error", "错误"))
                            .size(10.5)
                            .color(red()),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(log.text.clone()).size(11.5).color(red()))
                            .wrap(),
                    );
                });
        }
        "start" => {
            ui.label(
                RichText::new(if log.text.is_empty() {
                    ui::t(lang, "Instance started", "实例已开始运行").to_owned()
                } else if lang.zh() {
                    format!("已打乱 {} 步", log.text)
                } else {
                    format!("Scrambled in {} moves", log.text)
                })
                .size(11.)
                .color(pal.muted),
            );
        }
        _ => {
            ui.label(RichText::new(log.text.clone()).size(11.5).color(pal.muted));
        }
    }
}

impl AgentMode {
    fn instance_ref(&self, id: u64) -> Option<&AgentInstance> {
        self.instances.iter().find(|inst| inst.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarted_turns_keep_history_and_land_on_the_worker_board() {
        let mut mode = AgentMode::from_store(
            serde_json::from_value(json!({
                "instances": [{"id": 1, "puzzle": 0, "setup_moves": ["F"], "moves": ["R"]}]
            }))
            .unwrap(),
        );
        let inst = &mut mode.instances[0];
        assert!(inst.can_restart());
        inst.run_start = inst.moves.len();
        inst.status = AgentStatus::Running;
        let current = inst.board.clone();
        let first = current.attempt(&"R'".to_owned()).unwrap();
        let last = first.attempt(&"F'".to_owned()).unwrap();
        let event = |board: Board, moves: &[&str]| AgentEvent::Board {
            solved: board.is_solved(),
            board: Box::new(board),
            moves: moves.iter().map(|s| s.to_string()).collect(),
            actions: moves.len() as i64,
            applied: moves.len() as i64,
            blocked: 0,
        };
        mode.apply_event(0, event(current, &[]), 0.);
        assert_eq!(mode.instances[0].moves, ["R"]);
        mode.apply_event(0, event(first, &["R'"]), 0.);
        let inst = &mut mode.instances[0];
        let duration = inst.animation.as_ref().unwrap().duration;
        assert!(inst.animate(duration / 2.));
        assert!((inst.preview.as_ref().unwrap().1.to_degrees().abs() - 45.).abs() < 1e-6);
        assert!(!inst.animate(duration));
        mode.apply_event(0, event(last, &["R'", "F'"]), 1.);
        let inst = &mut mode.instances[0];
        assert!(inst.animation.is_some());
        assert!(!inst.animate(2.));
        assert!(inst.preview.is_none() && inst.board.is_solved());
        assert_eq!(inst.moves, ["R", "R'", "F'"]);
        for (actual, expected) in inst.surfaces.iter().zip(Board::load(0).observe()) {
            assert_eq!(actual.solid, expected.solid);
        }
    }

    #[test]
    fn legacy_history_without_workspace_mode_still_loads_as_visual() {
        let legacy = serde_json::from_value(json!({
            "instances": [{"id": 2, "puzzle": 0, "setup_moves": ["F"], "moves": ["R"]}]
        }))
        .unwrap();
        let mode = AgentMode::from_store(legacy);
        assert_eq!(mode.instances.len(), 1);
        assert!(!mode.instances[0].research);
        assert_eq!(mode.instances[0].moves, ["R"]);

        let research = serde_json::from_value(json!({
            "instances": [{
                "id": 3,
                "puzzle": 0,
                "setup_moves": ["F"],
                "moves": ["R"],
                "research": true
            }]
        }))
        .unwrap();
        let mode = AgentMode::from_store(research);
        assert!(mode.instances[0].research);
    }
}
