use board::{Board, Path};
use cubex::mcp::{McpConfig, McpInit, McpRuntime};
use cubex::{Category, board, cubes, scene};
mod agent_mode;
mod icons;

mod ui;

use cubex_core::{Puzzle, Session, assembly::Block, cube::Turn};
use eframe::egui::{self, Pos2, Vec2};
use scene::{Camera, Hit};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Simulator,
    Agent,
    Race,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Scrambling,
    Playing,
    Solved,
}

pub struct Drag {
    pub start: Pos2,
    pub hit: Option<Hit>,
    locked: Option<DragAxis>,
}

#[derive(Clone, Copy)]
struct DragAxis {
    axis: usize,
    tangent: Vec2,
    puppet_layer: Option<i8>,
}

impl DragAxis {
    fn pick(board: &Board, hit: Hit, cam: Camera, delta: Vec2, half: bool) -> Option<Self> {
        let mut axes = board.drag_axes();
        // Rank only moves that actually carry the grabbed sticker. Edge
        // puzzles have many nearly parallel screen tangents on distant cuts.
        if let Board::Twistylab(t) = board
            && t.has_3d
        {
            axes.retain(|&(id, normal, pivot)| {
                let name = &t.moves[id];
                if !t.moving[name].contains(&hit.part) {
                    return false;
                }
                let positive = cam.vector(normal.cross(hit.point - pivot)).dot(delta) > 0.;
                board
                    .drag_name(id, hit.point, positive, half)
                    .is_some_and(|name| t.preview(&name).is_ok())
            });
        }
        if let Board::Pcubes(p) = board {
            axes.retain(|&(id, normal, pivot)| {
                let positive = cam.vector(normal.cross(hit.point - pivot)).dot(delta) > 0.;
                board
                    .drag_name(id, hit.point, positive, half)
                    .is_some_and(|name| {
                        p.assembly
                            .select_turn(&name)
                            .is_ok_and(|plan| plan.moving.contains(&hit.part))
                    })
            });
        }
        let Board::Puppet(assembly) = board else {
            let (axis, tangent) = hit.drag_axis(cam, delta, &axes)?;
            return Some(Self {
                axis,
                tangent,
                puppet_layer: None,
            });
        };
        // An overhang can lie outside its own layer. Test the picked body
        // against the mechanism, preferring a single slice when it can move.
        let mut best = None;
        let mut score = 0.72;
        let direction = delta.normalized();
        for (axis, normal, pivot) in axes {
            let velocity = cam.vector(normal.cross(hit.point - pivot));
            if velocity.length() < 1e-5 {
                continue;
            }
            let mut tangent = velocity.normalized();
            let mut alignment = direction.dot(tangent).abs();
            // A straight swipe along the sticker is also a natural gesture.
            // Give it priority over a nearly parallel twist of the face.
            let across = cam.vector(normal.cross(hit.normal));
            if across.length() > 1e-5 && across.dot(velocity) > 0. {
                let along_face = direction.dot(across.normalized()).abs();
                if along_face > alignment {
                    alignment = along_face;
                    tangent = across.normalized();
                }
                alignment += 0.015;
            }
            if alignment <= score {
                continue;
            }
            for layer in [1, -1] {
                let name = board.key(
                    Turn {
                        axis,
                        layer,
                        quarters: 1,
                    },
                    false,
                )?;
                if assembly
                    .select_turn(&name)
                    .is_ok_and(|p| p.moving.contains(&hit.part))
                {
                    score = alignment;
                    best = Some(Self {
                        axis,
                        tangent,
                        puppet_layer: Some(layer),
                    });
                    break;
                }
            }
        }
        best
    }

    fn name(self, board: &Board, hit: Hit, positive: bool, half: bool) -> Option<String> {
        if let Some(layer) = self.puppet_layer {
            board.key(
                Turn {
                    axis: self.axis,
                    layer,
                    quarters: if positive { 1 } else { -1 },
                },
                half,
            )
        } else {
            board.drag_name(self.axis, hit.point, positive, half)
        }
    }
}

const SCRAMBLE_SECONDS: f64 = 2.;

pub struct Animation {
    pub turn: Path,
    pub from: f64,
    pub peak: f64,
    pub target: f64,
    pub started: f64,
    pub duration: f64,
    pub rebound: f64,
}

impl Animation {
    fn new(turn: Path, from: f64, now: f64, commit: bool, speed: f64) -> Self {
        let peak = if commit { turn.limit() } else { 0. };
        let target = if commit && turn.contact.is_some() {
            turn.stop.as_ref().map_or(0., |s| s.1)
        } else {
            peak
        };
        let duration = |delta: f64| {
            if delta.abs() < 1e-8 {
                0.
            } else {
                speed * (0.07 + 0.055 * delta.abs()).min(0.28)
            }
        };
        Self {
            peak,
            target,
            turn,
            from,
            started: now,
            duration: duration(peak - from),
            rebound: duration(target - peak),
        }
    }

    fn angle(&self, elapsed: f64) -> f64 {
        let (from, to, time, duration) = if elapsed < self.duration {
            (self.from, self.peak, elapsed, self.duration)
        } else {
            (
                self.peak,
                self.target,
                elapsed - self.duration,
                self.rebound,
            )
        };
        if duration == 0. {
            return to;
        }
        let t = (time / duration).clamp(0., 1.);
        from + (to - from) * t * t * (3. - 2. * t)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AiConfig {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub reasoning: Option<String>,
}

pub struct AiDraft {
    pub editing: Option<u64>,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub reasoning: Option<String>,
    pub show_key: bool,
    pub error: Option<String>,
    pub focus_url: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Zh,
}

impl Lang {
    pub fn zh(self) -> bool {
        matches!(self, Lang::Zh)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AppearanceSettings {
    #[serde(default = "default_cut_lines")]
    pub cut_lines: f32,
    #[serde(default)]
    pub hide_axes: bool,
    #[serde(default = "default_scramble_ratio")]
    pub scramble_ratio: f32,
    #[serde(default)]
    pub lang: Lang,
}

fn default_cut_lines() -> f32 {
    0.5
}

fn default_scramble_ratio() -> f32 {
    0.75
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            cut_lines: default_cut_lines(),
            hide_axes: false,
            scramble_ratio: default_scramble_ratio(),
            lang: Lang::En,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PickerSort {
    NameAsc,
    NameDesc,
    PartsAsc,
    PartsDesc,
}

pub struct PickerState {
    pub open: bool,
    pub query: String,
    pub category: Option<Category>,
    pub sort: PickerSort,
    pub highlight: Option<usize>,
    pub preview: Option<(usize, Board)>,
    pub focus_search: bool,
}

impl Default for PickerState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            category: None,
            sort: PickerSort::NameAsc,
            highlight: None,
            preview: None,
            focus_search: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Mcp,
}

pub struct SettingsState {
    pub tab: SettingsTab,
    pub appearance: AppearanceSettings,
    pub ai_configs: Vec<AiConfig>,
    pub next_id: u64,
    pub draft: Option<AiDraft>,
    pub notice: Option<String>,
    pub appearance_notice: Option<String>,
    pub metadata_notice: Option<String>,
    pub mcp: McpConfig,
    pub mcp_port_draft: String,
    pub mcp_notice: Option<String>,
}

fn config_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir).join("cubex"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return Some(PathBuf::from(home).join(".config").join("cubex"));
    }
    if let Ok(app) = std::env::var("APPDATA")
        && !app.is_empty()
    {
        return Some(PathBuf::from(app).join("cubex"));
    }
    None
}

fn config_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("ai.json"))
        .unwrap_or_else(|| PathBuf::from("cubex-ai.json"))
}

fn appearance_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("appearance.json"))
        .unwrap_or_else(|| PathBuf::from("cubex-appearance.json"))
}

fn history_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("history.json"))
        .unwrap_or_else(|| PathBuf::from("cubex-history.json"))
}

fn mcp_config_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("mcp.json"))
        .unwrap_or_else(|| PathBuf::from("cubex-mcp.json"))
}

fn mcp_notes_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("mcp-notes.db"))
        .unwrap_or_else(|| PathBuf::from("cubex-mcp-notes.db"))
}

fn load_history() -> Vec<usize> {
    let Ok(text) = fs::read_to_string(history_path()) else {
        return Vec::new();
    };
    let mut history: Vec<usize> = serde_json::from_str(&text).unwrap_or_default();
    let count = cubes().len();
    let mut seen = std::collections::HashSet::new();
    history.retain(|&i| i < count && seen.insert(i));
    history.truncate(40);
    history
}

fn save_history(history: &[usize]) {
    let _ = save_json(&history_path(), history);
}

fn load_ai_configs() -> Result<Vec<AiConfig>, String> {
    let path = config_path();
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_ai_configs(configs: &[AiConfig]) -> Result<(), String> {
    save_json(&config_path(), configs)
}

fn load_appearance() -> Result<AppearanceSettings, String> {
    let path = appearance_path();
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppearanceSettings::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_appearance(settings: &AppearanceSettings) -> Result<(), String> {
    save_json(&appearance_path(), settings)
}

fn load_mcp_config() -> Result<McpConfig, String> {
    let path = mcp_config_path();
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(McpConfig::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_mcp_config(settings: &McpConfig) -> Result<(), String> {
    save_json(&mcp_config_path(), settings)
}

fn save_json<T: Serialize + ?Sized>(path: &PathBuf, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

impl SettingsState {
    fn load() -> Self {
        let ai_configs = load_ai_configs().unwrap_or_default();
        let next_id = ai_configs.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let mut appearance = load_appearance().unwrap_or_default();
        appearance.cut_lines = appearance.cut_lines.clamp(0., 1.);
        appearance.scramble_ratio = appearance.scramble_ratio.clamp(0.2, 2.);
        let mut mcp = load_mcp_config().unwrap_or_default();
        if mcp.host.trim().is_empty() {
            mcp.host = cubex::mcp::DEFAULT_HOST.into();
        }
        if mcp.port == 0 {
            mcp.port = cubex::mcp::DEFAULT_PORT;
        }
        Self {
            tab: SettingsTab::General,
            appearance,
            ai_configs,
            next_id,
            draft: None,
            notice: None,
            appearance_notice: None,
            metadata_notice: None,
            mcp_port_draft: mcp.port.to_string(),
            mcp,
            mcp_notice: None,
        }
    }
}

pub struct Cubex {
    pub page: Page,
    pub dark: bool,
    pub sidebar_open: bool,
    pub sidebar_t: f32,
    pub cube: usize,
    pub session: Session<Board>,
    pub cam: Camera,
    pub drag: Option<Drag>,
    pub preview: Option<(Path, f64)>,
    pub blocked: Option<(String, Block)>,
    pub animation: Option<Animation>,
    pub queue: VecDeque<String>,
    initial: Board,
    scramble_job: Option<Scramble>,
    pub scramble_moves: Vec<String>,
    pub user_moves: Vec<String>,
    pub phase: Phase,
    pub started_at: Option<f64>,
    pub elapsed: f64,
    pub steps_open: bool,
    pub picker: PickerState,
    pub history: Vec<usize>,
    pub settings: SettingsState,
    pub mcp_server: McpRuntime,
    pub mcp_dirty: bool,
    mcp_target: Option<Board>,
    pub agent: agent_mode::AgentMode,
}

impl Default for Cubex {
    fn default() -> Self {
        let initial = Board::load(0);
        Self {
            page: Page::Simulator,
            dark: false,
            sidebar_open: true,
            sidebar_t: 1.,
            cube: 0,
            session: Session::new(initial.clone()),
            initial,
            blocked: None,
            cam: Camera::default(),
            drag: None,
            preview: None,
            animation: None,
            queue: VecDeque::new(),
            scramble_job: None,
            scramble_moves: vec![],
            user_moves: vec![],
            phase: Phase::Idle,
            started_at: None,
            elapsed: 0.,
            steps_open: false,
            picker: PickerState::default(),
            history: load_history(),
            settings: SettingsState::load(),
            mcp_server: McpRuntime::new(),
            mcp_dirty: false,
            mcp_target: None,
            agent: agent_mode::AgentMode::load(),
        }
    }
}

mod audit;

struct Scramble {
    started: Option<f64>,
    frames: std::sync::mpsc::Receiver<(Session<Board>, Option<Path>)>,
    frame_count: usize,
    next_frame: usize,
}

struct Scrambler {
    options: Vec<(Option<usize>, String)>,
    previous: Option<usize>,
}

impl Scrambler {
    fn new(board: &Board) -> Self {
        let options = board
            .scramble_options()
            .into_iter()
            .map(|name| (board.scramble_axis(&name), name))
            .collect();
        Self {
            options,
            previous: None,
        }
    }

    fn step(&mut self, session: &mut Session<Board>, rng: &mut fastrand::Rng) -> bool {
        rng.shuffle(&mut self.options);
        // Prefer a new axis, but allow constrained puzzles to stay on one.
        for repeat in [false, true] {
            for (axis, name) in &self.options {
                if (*axis == self.previous) == repeat && session.try_scramble_step(name) {
                    self.previous = *axis;
                    return true;
                }
            }
        }
        false
    }
}

fn scramble_path(state: Board, turns: usize, rng: &mut fastrand::Rng) -> (Board, Vec<String>) {
    let mut generator = Scrambler::new(&state);
    let mut session = Session::new(state);
    for _ in 0..turns {
        if !generator.step(&mut session, rng) {
            break;
        }
    }
    let steps = session.events().iter().map(|e| e.action.clone()).collect();
    (session.puzzle().clone(), steps)
}

impl Scramble {
    fn turns(board: &Board, ratio: f32) -> usize {
        let ratio = ratio.clamp(0.05, 4.) as f64;
        ((board.part_count() as f64 * ratio).floor() as usize).max(20) * 3
    }

    fn start(board: Board, ratio: f32) -> Self {
        let turns = Self::turns(&board, ratio);
        let frame_count = turns.min(120);
        // Bound queued snapshots. Resetting drops the receiver and stops the producer.
        let (tx, frames) = std::sync::mpsc::sync_channel(4);
        let mut rng = fastrand::Rng::new();
        std::thread::spawn(move || {
            let mut generator = Scrambler::new(&board);
            let mut session = Session::new(board);
            let mut frame = 0;
            for step in 0..turns {
                // Only retain the poses needed for the two-second animation.
                let snapshot = (step == frame * turns / frame_count).then(|| session.clone());
                if !generator.step(&mut session, &mut rng) {
                    break;
                }
                if let Some(snapshot) = snapshot {
                    let name = &session.events()[step].action;
                    let path = snapshot
                        .puzzle()
                        .plan(name)
                        .expect("accepted scramble step");
                    if tx.send((snapshot, Some(path))).is_err() {
                        return;
                    }
                    frame += 1;
                }
            }
            let _ = tx.send((session, None));
        });
        Self {
            started: None,
            frames,
            frame_count,
            next_frame: 0,
        }
    }
}

impl Cubex {
    fn reset_cube(&mut self) {
        self.session = Session::new(self.initial.clone());
        self.blocked = None;
        self.drag = None;
        self.preview = None;
        self.animation = None;
        self.queue.clear();
        self.mcp_target = None;
        self.scramble_job = None;
        self.scramble_moves.clear();
        self.user_moves.clear();
        self.phase = Phase::Idle;
        self.started_at = None;
        self.elapsed = 0.;
        self.mcp_dirty = true;
    }

    fn scramble(&mut self) {
        self.reset_cube();
        self.record_visited();
        let ratio = self.settings.appearance.scramble_ratio;
        self.scramble_job = Some(Scramble::start(self.initial.clone(), ratio));
        self.phase = Phase::Scrambling;
    }

    fn tick_scramble(&mut self, now: f64) {
        use std::sync::mpsc::TryRecvError;
        let job = self.scramble_job.as_mut().unwrap();
        let start = *job.started.get_or_insert(now);
        let progress = ((now - start) / SCRAMBLE_SECONDS).clamp(0., 1.) * job.frame_count as f64;
        // Cap catch-up work after a slow render or a suspended window.
        for _ in 0..4 {
            if job.next_frame > progress as usize {
                break;
            }
            match job.frames.try_recv() {
                Ok((session, path)) => {
                    self.scramble_moves.extend(
                        session.events()[self.scramble_moves.len()..]
                            .iter()
                            .map(|e| e.action.clone()),
                    );
                    self.session = session;
                    self.mcp_dirty = true;
                    let Some(path) = path else {
                        self.scramble_job = None;
                        self.preview = None;
                        if self.scramble_moves.is_empty() {
                            self.phase = Phase::Idle;
                        } else {
                            self.phase = Phase::Playing;
                            self.started_at = Some(now);
                        }
                        return;
                    };
                    self.preview = Some((path, 0.));
                    job.next_frame += 1;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => return self.reset_cube(),
            }
        }
        if let Some((path, angle)) = &mut self.preview {
            *angle = path.angle * progress.fract();
        }
    }

    fn solve_reset(&mut self) {
        self.reset_cube();
    }

    fn select_cube(&mut self, index: usize) {
        self.cube = index.min(cubes().len() - 1);
        self.initial = Board::load(self.cube);
        self.reset_cube();
        self.picker.query.clear();
        self.record_visited();
    }

    fn record_visited(&mut self) {
        let current = self.cube;
        self.history.retain(|&i| i != current);
        self.history.insert(0, current);
        self.history.truncate(40);
        save_history(&self.history);
    }

    fn start_animation(&mut self, turn: Path, from: f64, now: f64, commit: bool) {
        let speed = if self.queue.is_empty() { 1. } else { 0.5 };
        self.preview = Some((turn.clone(), from));
        self.animation = Some(Animation::new(turn, from, now, commit, speed));
    }

    fn drag_turn(&mut self, hit: Hit, delta: Vec2, scale: f32, half: bool) {
        let drag = self.drag.as_mut().unwrap();
        let board = self.session.puzzle();
        if drag.locked.is_none() {
            if delta.length() <= 6. {
                return;
            }
            drag.locked = DragAxis::pick(board, hit, self.cam, delta, half);
        }
        let Some(lock) = drag.locked else { return };
        let distance = delta.dot(lock.tangent) / (scale * 1.25);
        let previous = self.preview.take();
        self.blocked = None;
        if distance == 0. {
            return;
        }
        let Some(name) = lock.name(board, hit, distance > 0., half) else {
            return;
        };
        // While the pointer follows one directed move the pose is unchanged.
        // Reuse the sweep until the sign or requested move changes.
        let mut path = match previous {
            Some((path, _)) if path.name == name => path,
            _ => match board.trace(&name) {
                Ok(path) if path.moving.contains(&hit.part) => path,
                Ok(_) => return,
                Err(reason) => {
                    self.blocked = Some((name, reason));
                    return;
                }
            },
        };
        // A self-inverse edge move has one discrete name but two arcs.
        // Recompute the sign even when reusing the same preview on reversal.
        if let Board::Twistylab(t) = board
            && t.has_3d
            && (path.angle.abs() - std::f64::consts::PI).abs() < 1e-8
        {
            path.angle = path.angle.copysign(f64::from(distance));
        }
        let requested = path.angle * f64::from(distance.abs().min(1.));
        let angle = if requested.abs() >= path.limit().abs() {
            self.blocked = path.contact.map(|reason| (name, reason));
            path.limit()
        } else {
            requested
        };
        self.preview = Some((path, angle));
    }

    fn release_drag(&mut self, now: f64) {
        let Some((mut path, angle)) = self.preview.take() else {
            return;
        };
        let mut commit = angle.abs() > 0.43;
        if path.contact.is_some() {
            if angle.abs() >= path.limit().abs() {
                commit = true;
            } else {
                // Releasing before contact must not push the piece into it.
                path.contact = None;
                if let Some((name, stop)) = path.stop.take() {
                    path.name = name;
                    path.angle = stop;
                } else {
                    commit = false;
                }
            }
        }
        self.start_animation(path, angle, now, commit);
    }

    fn enqueue_user(&mut self, turn: String) {
        self.queue.push_back(turn);
    }

    fn tick(&mut self, now: f64) {
        if self.phase == Phase::Scrambling {
            return self.tick_scramble(now);
        }
        if let Some(anim) = &self.animation {
            let elapsed = now - anim.started;
            self.preview = Some((anim.turn.clone(), anim.angle(elapsed)));
            if elapsed >= anim.duration
                && let Some(reason) = anim.turn.contact
            {
                self.blocked = Some((anim.turn.name.clone(), reason));
            }
            if elapsed >= anim.duration + anim.rebound {
                let anim = self.animation.take().unwrap();
                self.preview = None;
                // MCP already committed this turn. Never echo an intermediate
                // board back to a server that may be several turns ahead.
                if let Some(board) = self.mcp_target.take() {
                    self.session = Session::new(board);
                    return;
                }
                if anim.turn.contact.is_some() && anim.target == 0. {
                    self.session.play(anim.turn.name.clone());
                }
                if anim.target != 0. {
                    let name = anim.turn.stop.map_or(anim.turn.name, |s| s.0);
                    self.session.play(name.clone());
                    self.mcp_dirty = true;
                    if self.phase == Phase::Playing {
                        self.user_moves.push(name);
                        if self.session.is_solved() {
                            let started = self.started_at.unwrap_or(now);
                            self.elapsed = (now - started).max(0.);
                            self.phase = Phase::Solved;
                        }
                    }
                }
            }
        }
        if self.drag.is_none() && self.animation.is_none() {
            while let Some(queued) = self.queue.pop_front() {
                match self.session.puzzle().trace(&queued) {
                    Ok(path) if path.limit() == 0. => {
                        self.session.play(queued.clone());
                        self.blocked = path.contact.map(|reason| (queued, reason));
                    }
                    Ok(path) => {
                        self.blocked = None;
                        self.start_animation(path, 0., now, true);
                    }
                    Err(reason) => {
                        self.session.play(queued.clone());
                        self.blocked = Some((queued, reason));
                    }
                }
                if self.animation.is_some() {
                    break;
                }
            }
        }
    }

    fn elapsed(&self, now: f64) -> f64 {
        match self.phase {
            Phase::Playing => (now - self.started_at.unwrap_or(now)).max(0.),
            Phase::Solved => self.elapsed,
            _ => 0.,
        }
    }

    fn persist_ai(&mut self) {
        self.settings.notice = save_ai_configs(&self.settings.ai_configs).err();
    }

    fn persist_appearance(&mut self) {
        self.settings.appearance_notice = save_appearance(&self.settings.appearance).err();
    }

    fn persist_mcp(&mut self) {
        self.settings.mcp_notice = save_mcp_config(&self.settings.mcp).err();
    }

    fn animate_mcp_turn(&mut self, name: Option<&str>, board: Board, now: f64) {
        self.preview = None;
        self.animation = None;
        self.drag = None;
        self.queue.clear();
        self.blocked = None;
        if !self.mcp_dirty
            && let Some(name) = name
            && let Ok(path) = self.session.puzzle().plan(name)
        {
            self.start_animation(path, 0., now, true);
            self.mcp_target = Some(board);
        } else {
            self.session = Session::new(board);
        }
        self.mcp_dirty = false;
    }

    /// Start/restart/stop the embedded MCP server from Settings, then mirror
    /// live board changes in both directions between the UI session and MCP.
    fn sync_mcp(&mut self, ctx: &egui::Context) {
        let config = self.settings.mcp.clone();
        if self.mcp_server.needs_apply(&config) {
            if config.enabled {
                let init = McpInit {
                    cube: self.cube,
                    puzzle: cubes()[self.cube].id.clone(),
                    reference: self.initial.clone(),
                    board: self.session.puzzle().clone(),
                    notes_path: mcp_notes_path(),
                };
                if self.mcp_server.start(config.clone(), init).is_ok() {
                    self.mcp_dirty = false;
                }
            } else {
                self.mcp_server.mark_stopped(&config);
            }
        }
        if let Some(shared) = self.mcp_server.shared() {
            let puzzle = cubes()[self.cube].id.clone();
            if let Ok(mut state) = shared.lock() {
                let cube_changed = state.cube() != self.cube || state.puzzle() != puzzle;
                if cube_changed {
                    // A pending board from the previous puzzle must not overwrite
                    // the newly selected cube.
                    let _ = state.sync_from_ui(
                        self.cube,
                        &puzzle,
                        &self.initial,
                        self.session.puzzle().clone(),
                    );
                    self.mcp_dirty = false;
                } else {
                    if self.phase != Phase::Scrambling
                        && self.mcp_target.is_none()
                        && let Some((name, board)) = state.poll_ui_turn()
                    {
                        self.animate_mcp_turn(name.as_deref(), board, ctx.input(|i| i.time));
                    }
                    if self.mcp_dirty {
                        let _ = state.sync_from_ui(
                            self.cube,
                            &puzzle,
                            &self.initial,
                            self.session.puzzle().clone(),
                        );
                        self.mcp_dirty = false;
                    }
                }
            }
        }
        if self.mcp_server.is_running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }
}

#[cfg(test)]
mod desktop_tests;

fn is_home(board: &Board) -> Option<bool> {
    match board {
        Board::Classic(c) => Some(c.is_solved()),
        Board::Puppet(a) | Board::Wall(a) | Board::Bagua(a) => Some(a.is_home()),
        Board::Pcubes(p) => Some(p.assembly.is_home()),
        Board::Twistylab(t) => Some(t.is_solved()),
    }
}

/// Headless self-check of every bundled puzzle: load, open, reverse, return home.
fn check_catalog() -> i32 {
    let specs = cubes();
    let mut failures = 0;
    let mut initially_unsolved = 0;
    let mut checked = 0;
    for (index, spec) in specs.iter().enumerate() {
        let board = match std::panic::catch_unwind(|| Board::load(index)) {
            Ok(board) => board,
            Err(_) => {
                failures += 1;
                eprintln!("load panic: {index} {}", spec.name);
                continue;
            }
        };
        if board.observe().is_empty() {
            failures += 1;
            eprintln!("empty model: {index} {}", spec.name);
            continue;
        }
        let initial = board.is_solved();
        if !initial {
            initially_unsolved += 1;
        }
        let home = is_home(&board);
        let mut verified = false;
        for name in board.scramble_options() {
            let Some(moved) = board.attempt(&name) else {
                continue;
            };
            let inverse = name
                .strip_suffix('\'')
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{name}'"));
            match moved.attempt(&inverse) {
                Some(back) if back.is_solved() == initial && is_home(&back) == home => {
                    verified = true;
                    break;
                }
                Some(_) => {
                    failures += 1;
                    eprintln!("bad reverse: {index} {} ({name})", spec.name);
                    verified = true;
                    break;
                }
                None => {
                    failures += 1;
                    eprintln!("cannot reverse: {index} {} ({name})", spec.name);
                    verified = true;
                    break;
                }
            }
        }
        if !verified {
            failures += 1;
            eprintln!("no verified opening: {index} {}", spec.name);
        }
        checked += 1;
    }
    println!(
        "{checked} puzzles checked ({initially_unsolved} initially unsolved), {failures} failures"
    );
    i32::from(failures > 0)
}

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("--audit-desktop") {
        std::process::exit(audit::run());
    }
    if std::env::args().nth(1).as_deref() == Some("--check-catalog") {
        std::process::exit(check_catalog());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180., 760.])
            .with_min_inner_size([880., 580.]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Cubex",
        options,
        Box::new(|cc| {
            ui::init(&cc.egui_ctx);
            Ok(Box::<Cubex>::default())
        }),
    )
}
