mod board;
use board::{Board, Path};
mod icons;
#[allow(dead_code)]
mod scene;
mod ui;

use cubex_core::{Puzzle, Session, assembly::Block, cube::Turn};
use eframe::egui::{self, Pos2, Vec2};
use scene::{Camera, Hit};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fs, path::PathBuf};

pub struct CubeSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub size: &'static str,
    pub keywords: &'static str,
}

pub const CUBES: &[CubeSpec] = &[
    CubeSpec {
        id: "3x3",
        name: "经典三阶",
        size: "3 × 3 × 3",
        keywords: "3x3 三阶 classic cube",
    },
    CubeSpec {
        id: "puppet",
        name: "傀儡 1 号",
        size: "Puppet I · 异形三阶",
        keywords: "puppet i puppet 1 异形三阶 傀儡一号 傀儡 1 号 傀儡1号",
    },
    CubeSpec {
        id: "wallcube",
        name: "Wallcube",
        size: "3 × 3 × 4",
        keywords: "3x3x4 pcubes",
    },
    CubeSpec {
        id: "bagua",
        name: "大雁八卦",
        size: "Bagua · 45°",
        keywords: "dayan bagua da yan ba gua 大雁八卦魔方 异形 pcubes",
    },
    CubeSpec {
        id: "skewb",
        name: "斜转魔方",
        size: "Skewb · 120°",
        keywords: "skewb 斜转魔方 异形 pcubes",
    },
    CubeSpec {
        id: "pyraminx",
        name: "金字塔魔方",
        size: "Pyraminx · 120°",
        keywords: "pyraminx 金字塔魔方 异形 pcubes",
    },
    CubeSpec {
        id: "megaminx",
        name: "五魔方",
        size: "Megaminx · 12 色",
        keywords: "megaminx 五魔方 十二面体 异形 pcubes",
    },
    CubeSpec {
        id: "mastermorphix",
        name: "变形金字塔",
        size: "Mastermorphix · 四面体",
        keywords: "mastermorphix morphix 变形金字塔 异形 pcubes",
    },
    CubeSpec {
        id: "axis",
        name: "轴魔方",
        size: "Axis Cube · 异形三阶",
        keywords: "axis cube 轴魔方 异形三阶 pcubes",
    },
    CubeSpec {
        id: "mirror",
        name: "镜面魔方",
        size: "Mirror Cube · 单色",
        keywords: "mirror cube bump 镜面魔方 异形三阶 pcubes",
    },
    CubeSpec {
        id: "ghost",
        name: "鬼魔方",
        size: "Ghost Cube · 单色",
        keywords: "ghost cube 鬼魔方 异形三阶 pcubes",
    },
    CubeSpec {
        id: "curvy",
        name: "曲线直升机",
        size: "Curvy Copter · 摇移",
        keywords: "curvy copter 曲线直升机 直升机魔方 异形 pcubes",
    },
    CubeSpec {
        id: "helicopter",
        name: "直升机魔方",
        size: "Helicopter Cube · 摇移",
        keywords: "helicopter cube 直升机魔方 异形 pcubes",
    },
];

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
    pub locked: Option<(usize, Vec2)>,
}

pub struct Queued {
    pub turn: String,
    pub user: bool,
}

pub struct Animation {
    pub turn: Path,
    pub from: f64,
    pub target: f64,
    pub started: f64,
    pub duration: f64,
    pub user: bool,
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

#[derive(Clone, Serialize, Deserialize)]
pub struct AppearanceSettings {
    #[serde(default = "default_cut_lines")]
    pub cut_lines: f32,
}

fn default_cut_lines() -> f32 {
    0.5
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            cut_lines: default_cut_lines(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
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
        Self {
            tab: SettingsTab::General,
            appearance,
            ai_configs,
            next_id,
            draft: None,
            notice: None,
            appearance_notice: None,
            metadata_notice: None,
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
    pub queue: VecDeque<Queued>,
    pub scramble_moves: Vec<String>,
    pub user_moves: Vec<String>,
    pub phase: Phase,
    pub started_at: Option<f64>,
    pub elapsed: f64,
    pub show_scramble: bool,
    pub show_moves: bool,
    pub cube_query: String,
    pub settings: SettingsState,
}

impl Default for Cubex {
    fn default() -> Self {
        Self {
            page: Page::Simulator,
            dark: false,
            sidebar_open: true,
            sidebar_t: 1.,
            cube: 0,
            session: Session::new(Board::load(0)),
            blocked: None,
            cam: Camera::default(),
            drag: None,
            preview: None,
            animation: None,
            queue: VecDeque::new(),
            scramble_moves: vec![],
            user_moves: vec![],
            phase: Phase::Idle,
            started_at: None,
            elapsed: 0.,
            show_scramble: false,
            show_moves: false,
            cube_query: String::new(),
            settings: SettingsState::load(),
        }
    }
}

impl Cubex {
    fn reset_cube(&mut self) {
        self.session = Session::new(Board::load(self.cube));
        self.blocked = None;
        self.drag = None;
        self.preview = None;
        self.animation = None;
        self.queue.clear();
        self.scramble_moves.clear();
        self.user_moves.clear();
        self.phase = Phase::Idle;
        self.started_at = None;
        self.elapsed = 0.;
    }

    fn scramble(&mut self) {
        self.reset_cube();
        let mut state = self.session.puzzle().clone();
        let mut options = state.scramble_options();
        let axis_of = |name: &String| {
            if name.starts_with('A') {
                name.as_bytes()[1]
            } else {
                Turn::parse(&name.to_uppercase()).unwrap().axis as u8
            }
        };
        let mut previous = None;
        let turns = (state.part_count() * 3 / 4).max(20);
        for _ in 0..turns {
            fastrand::shuffle(&mut options);
            // Prefer a new axis, but allow constrained puzzles to stay on one.
            options.sort_by_key(|name| Some(axis_of(name)) == previous);
            let Some((name, next)) = options.iter().find_map(|name| {
                let next = state.attempt(name)?;
                (!next.is_solved()).then_some((name, next))
            }) else {
                break;
            };
            previous = Some(axis_of(name));
            state = next;
            self.queue.push_back(Queued {
                turn: name.clone(),
                user: false,
            });
        }
        self.phase = Phase::Scrambling;
    }

    fn solve_reset(&mut self) {
        self.reset_cube();
    }

    fn select_cube(&mut self, index: usize) {
        self.cube = index.min(CUBES.len() - 1);
        self.reset_cube();
        self.cube_query.clear();
    }

    fn start_animation(&mut self, turn: Path, from: f64, now: f64, user: bool, commit: bool) {
        self.preview = Some((turn.clone(), from));
        self.animation = Some(Animation {
            target: if commit { turn.angle } else { 0. },
            turn,
            from,
            started: now,
            duration: if self.queue.is_empty() { 0.15 } else { 0.075 },
            user,
        });
    }

    fn enqueue_user(&mut self, turn: String) {
        self.queue.push_back(Queued { turn, user: true });
    }

    fn tick(&mut self, now: f64) {
        if let Some(anim) = &self.animation {
            let u = ((now - anim.started) / anim.duration).clamp(0., 1.);
            self.preview = Some((
                anim.turn.clone(),
                anim.from + (anim.target - anim.from) * (1. - (1. - u).powi(3)),
            ));
            if u >= 1. {
                let anim = self.animation.take().unwrap();
                self.preview = None;
                if anim.target != 0. {
                    let name = anim.turn.name;
                    self.session.play(name.clone());
                    if !anim.user {
                        self.scramble_moves.push(name.clone());
                    }
                    if anim.user && self.phase == Phase::Playing {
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
                match self.session.puzzle().plan(&queued.turn) {
                    Ok(path) => {
                        self.blocked = None;
                        self.start_animation(path, 0., now, queued.user, true);
                    }
                    Err(reason) => {
                        self.session.play(queued.turn.clone());
                        self.blocked = Some((queued.turn, reason));
                    }
                }
                if self.animation.is_some() {
                    break;
                }
            }
        }
        if self.phase == Phase::Scrambling && self.animation.is_none() && self.queue.is_empty() {
            self.phase = Phase::Playing;
            self.started_at = Some(now);
            self.elapsed = 0.;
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
}

#[cfg(test)]
mod desktop_tests;

fn main() -> eframe::Result {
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
