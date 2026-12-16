mod icons;
#[allow(dead_code)]
mod scene;
mod ui;

use cubex_core::{
    Session,
    cube::{Cube, Turn},
};
use eframe::egui::{self, Pos2, Vec2};
use scene::{Camera, Hit};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
};

pub struct CubeSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub size: &'static str,
    pub keywords: &'static str,
}

pub const CUBES: &[CubeSpec] = &[CubeSpec {
    id: "3x3",
    name: "经典三阶",
    size: "3 × 3 × 3",
    keywords: "3x3 三阶 classic cube",
}];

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
    pub locked: Option<(Turn, Vec2)>,
}

pub struct Queued {
    pub turn: Turn,
    pub user: bool,
}

pub struct Animation {
    pub turn: Turn,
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

pub struct SettingsState {
    pub ai_configs: Vec<AiConfig>,
    pub next_id: u64,
    pub draft: Option<AiDraft>,
    pub notice: Option<String>,
    pub metadata_notice: Option<String>,
}

fn config_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return PathBuf::from(dir).join("cubex").join("ai.json");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".config").join("cubex").join("ai.json");
    }
    if let Ok(app) = std::env::var("APPDATA")
        && !app.is_empty()
    {
        return PathBuf::from(app).join("cubex").join("ai.json");
    }
    PathBuf::from("cubex-ai.json")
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
    let path = config_path();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(configs).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

impl SettingsState {
    fn load() -> Self {
        let ai_configs = load_ai_configs().unwrap_or_default();
        let next_id = ai_configs.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        Self {
            ai_configs,
            next_id,
            draft: None,
            notice: None,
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
    pub session: Session<Cube>,
    pub cam: Camera,
    pub drag: Option<Drag>,
    pub preview: Option<(Turn, f64)>,
    pub animation: Option<Animation>,
    pub queue: VecDeque<Queued>,
    pub scramble_moves: Vec<Turn>,
    pub user_moves: Vec<Turn>,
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
            session: Session::new(Cube::default()),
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
        self.session = Session::new(Cube::default());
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
        let mut previous = 3;
        for _ in 0..20 {
            let axis = if previous == 3 {
                fastrand::usize(0..3)
            } else {
                (previous + fastrand::usize(1..3)) % 3
            };
            let t = Turn {
                axis,
                layer: if fastrand::bool() { 1 } else { -1 },
                quarters: if fastrand::bool() { 1 } else { -1 },
            };
            self.scramble_moves.push(t);
            self.queue.push_back(Queued { turn: t, user: false });
            previous = axis;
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

    fn start_animation(&mut self, turn: Turn, from: f64, now: f64, user: bool) {
        self.animation = Some(Animation {
            turn,
            from,
            target: turn.angle(),
            started: now,
            duration: if self.queue.is_empty() { 0.15 } else { 0.075 },
            user,
        });
    }

    fn enqueue_user(&mut self, turn: Turn) {
        if turn.quarters != 0 {
            self.queue.push_back(Queued { turn, user: true });
        }
    }

    fn tick(&mut self, now: f64) {
        if let Some(anim) = &self.animation {
            let u = ((now - anim.started) / anim.duration).clamp(0., 1.);
            self.preview = Some((
                anim.turn,
                anim.from + (anim.target - anim.from) * (1. - (1. - u).powi(3)),
            ));
            if u >= 1. {
                let anim = self.animation.take().unwrap();
                self.preview = None;
                if anim.turn.quarters != 0 {
                    self.session.play(anim.turn);
                    if anim.user && self.phase == Phase::Playing {
                        self.user_moves.push(anim.turn);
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
                self.start_animation(queued.turn, 0., now, queued.user);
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
}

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
