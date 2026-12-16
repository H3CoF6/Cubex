mod scene;
mod ui;

use cubex_core::{
    Session,
    cube::{Cube, Turn},
};
use eframe::egui::{self, Pos2, Vec2};
use scene::{Camera, Hit};
use std::{
    collections::VecDeque,
    io::Write,
    time::{SystemTime, UNIX_EPOCH},
};

struct Drag {
    start: Pos2,
    hit: Option<Hit>,
    locked: Option<(Turn, Vec2)>,
}
struct Animation {
    turn: Turn,
    from: f64,
    target: f64,
    started: f64,
    duration: f64,
}
#[derive(Clone, Copy)]
enum Command {
    Move(Turn),
    Undo,
    Redo,
}
struct Cubex {
    session: Session<Cube>,
    cam: Camera,
    drag: Option<Drag>,
    preview: Option<(Turn, f64)>,
    animation: Option<Animation>,
    queue: VecDeque<Command>,
    moves: Vec<Turn>,
    undone: Vec<Turn>,
    message: Option<(String, f64)>,
}
impl Default for Cubex {
    fn default() -> Self {
        Self {
            session: Session::new(Cube::default()),
            cam: Camera::default(),
            drag: None,
            preview: None,
            animation: None,
            queue: VecDeque::new(),
            moves: vec![],
            undone: vec![],
            message: None,
        }
    }
}

impl Cubex {
    fn reset(&mut self) {
        *self = Self {
            cam: self.cam,
            ..Self::default()
        };
    }

    fn scramble(&mut self) {
        self.reset();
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
            self.session.play(t);
            self.moves.push(t);
            previous = axis;
        }
    }

    fn animate(&mut self, cmd: Command, from: f64, now: f64) {
        let t = match cmd {
            Command::Move(t) => {
                if t.quarters != 0 {
                    self.undone.clear();
                    self.moves.push(t);
                }
                t
            }
            Command::Undo => {
                let Some(t) = self.moves.pop() else { return };
                self.undone.push(t);
                t.inverse()
            }
            Command::Redo => {
                let Some(t) = self.undone.pop() else { return };
                self.moves.push(t);
                t
            }
        };
        self.animation = Some(Animation {
            turn: t,
            from,
            target: t.angle(),
            started: now,
            duration: if self.queue.is_empty() { 0.155 } else { 0.085 },
        });
    }

    fn tick(&mut self, now: f64) {
        if let Some(anim) = &self.animation {
            let u = ((now - anim.started) / anim.duration).clamp(0., 1.);
            self.preview = Some((
                anim.turn,
                anim.from + (anim.target - anim.from) * (1. - (1. - u).powi(3)),
            ));
            if u >= 1. {
                if anim.turn.quarters != 0 {
                    self.session.play(anim.turn);
                }
                self.preview = None;
                self.animation = None;
            }
        }
        if self.drag.is_none() && self.animation.is_none() {
            while let Some(cmd) = self.queue.pop_front() {
                self.animate(cmd, 0., now);
                if self.animation.is_some() {
                    break;
                }
            }
        }
    }

    fn export(&mut self, now: f64) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = format!("cubex-{stamp}.png");
        let result = scene::snapshot(&self.session.observe(), self.cam).and_then(|data| {
            let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
            file.write_all(&data).map_err(|e| e.to_string())
        });
        let text = match result {
            Ok(()) => format!("已保存到当前目录   {path}"),
            Err(e) => format!("保存失败  {e}"),
        };
        self.message = Some((text, now + 4.));
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1152., 754.])
            .with_min_inner_size([810., 580.]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Cubex",
        options,
        Box::new(|cc| {
            ui::fonts(&cc.egui_ctx);
            Ok(Box::<Cubex>::default())
        }),
    )
}
