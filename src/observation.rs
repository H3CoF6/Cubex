//! Host-side adapter. Only the PNG and receipt cross the player boundary.
mod axes;
mod markers;

use crate::{
    Board,
    board::Surface,
    scene::{Camera, PALETTE, Scene},
};
use cubex_core::{
    Outcome, Puzzle, Session,
    assembly::{Grip, Motion},
};
use eframe::egui::{Color32, Pos2, Vec2, pos2, vec2};
use glam::{DMat3, DQuat, DVec3 as V};
use serde::Deserialize;
use serde_json::{Value, json};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Look,
    Sheet,
    Axes,
    Face {
        axis: String,
        side: i8,
    },
    Hold {
        axis: String,
        region: usize,
        degrees: Option<f64>,
        steps: Option<i32>,
    },
    Twist {
        axis: String,
        region: usize,
        degrees: Option<f64>,
        steps: Option<i32>,
    },
    Reference,
    Controls,
    Grip {
        name: String,
    },
    Along {
        name: String,
    },
    Orbit {
        yaw: f64,
        pitch: f64,
    },
    Opposite,
    Zoom {
        x: f32,
        y: f32,
        factor: f32,
    },
    ResetView,
    Turn {
        name: String,
    },
}

pub struct Frame {
    pub png: Vec<u8>,
    pub receipt: Value,
}

pub struct Table {
    axes: axes::Axes,
    session: Session<Board>,
    reference_board: Board,
    reference: Vec<Surface>,
    palette: Vec<Color32>,
    size: u32,
    scale: f32,
    camera: Camera,
    offset: Vec2,
    initial_moves: Vec<String>,
}

fn sign(g: &Grip) -> f64 {
    match g.motion {
        Motion::Exact(a) => a.signum(),
        Motion::Steps(n) => n.signum() as f64,
    }
}

// Face the selected end. Central slices use the positive end.
fn end(g: &Grip) -> V {
    if g.bands
        .iter()
        .all(|&(lo, hi)| hi <= 0. || (lo == f64::NEG_INFINITY && hi.is_finite()))
    {
        -g.axis
    } else {
        g.axis
    }
}

fn along(normal: V) -> DQuat {
    let up = if normal.y.abs() > 0.999 {
        -V::Z * normal.y.signum()
    } else {
        V::Y
    };
    let right = up.cross(normal).normalize();
    DQuat::from_mat3(&DMat3::from_cols(right, normal.cross(right), normal)).inverse()
}

/// Public twist/hold action parameters for every named grip of `board`.
pub(crate) fn public_actions(board: &Board) -> std::collections::BTreeMap<String, Value> {
    let axes = axes::Axes::new(board);
    let grips = board.grips();
    axes.public_actions(&grips)
}

impl Table {
    /// Host setup. Initial moves are never included in observations.
    pub fn new(id: &str, size: u32, setup: &[String]) -> Result<Self, String> {
        let index = crate::cubes()
            .iter()
            .position(|spec| spec.id == id)
            .ok_or("unknown puzzle")?;
        let reference = Board::load(index);
        let mut board = reference.clone();
        for name in setup {
            board = board
                .attempt(name)
                .ok_or_else(|| format!("invalid or blocked setup: {name}"))?;
        }
        let mut table = Self::from_boards(reference, board, size)?;
        table.initial_moves = setup.to_vec();
        Ok(table)
    }

    /// Build an observation table from a solved reference shape and a live
    /// board state of the same puzzle. This lets the simulator UI and MCP share
    /// one authoritative state without replaying host setup moves.
    pub fn from_boards(reference_board: Board, board: Board, size: u32) -> Result<Self, String> {
        if !(256..=1536).contains(&size) {
            return Err("size outside 256..1536".into());
        }
        let axes = axes::Axes::new(&reference_board);
        let reference = reference_board.observe();
        let reference_board_state = reference_board.clone();
        let palette = reference_board
            .palette()
            .map(|rgb| {
                rgb.into_iter()
                    .map(|[r, g, b]| Color32::from_rgb(r, g, b))
                    .collect()
            })
            .unwrap_or_else(|| PALETTE.to_vec());
        let radius = reference
            .iter()
            .flat_map(|s| &s.solid.0)
            .flat_map(|f| &f.vertices)
            .map(|v| v.length())
            .fold(0., f64::max) as f32;
        if !radius.is_finite() || radius <= 0. {
            return Err("empty geometry".into());
        }
        Ok(Self {
            axes,
            session: Session::new(board),
            reference_board: reference_board_state,
            reference,
            palette,
            size,
            scale: size as f32 * 0.46 / radius,
            camera: Camera::default(),
            offset: Vec2::ZERO,
            initial_moves: Vec::new(),
        })
    }

    /// Record the host setup moves used before this table was created so
    /// research exports can rebuild discrete models without reading history.
    pub fn set_initial_moves(&mut self, moves: Vec<String>) {
        self.initial_moves = moves;
    }

    pub fn initial_moves(&self) -> &[String] {
        &self.initial_moves
    }

    pub(crate) fn last_turn(&self) -> Option<&str> {
        self.session
            .events()
            .last()
            .map(|event| event.action.as_str())
    }

    pub fn board(&self) -> &Board {
        self.session.puzzle()
    }

    /// Solved reference shape of this table.
    pub fn reference_board(&self) -> &Board {
        &self.reference_board
    }

    /// Names of all moves that actually changed the board, in order.
    pub fn applied_moves(&self) -> Vec<String> {
        self.session
            .events()
            .iter()
            .filter(|event| matches!(event.outcome, Outcome::Applied))
            .map(|event| event.action.clone())
            .collect()
    }

    /// Replace the live puzzle position while preserving the observation
    /// camera, solved reference and image settings.
    pub fn sync_board(&mut self, board: Board) {
        self.session = Session::new(board);
    }

    pub fn is_solved(&self) -> bool {
        self.session.is_solved()
    }

    pub(crate) fn sheet_data(&self, render: bool, matrices: bool) -> Result<Frame, String> {
        if !matches!(self.board(), Board::Classic(_)) {
            return Err("sheet is for 3x3".into());
        }
        let parts = self.session.observe();
        let n = self.size / 2;
        let mut image = if render {
            let mut img = Pixmap::new(3 * n, 2 * n).ok_or("image allocation failed")?;
            img.fill(tiny_skia::Color::from_rgba8(235, 240, 248, 255));
            Some(img)
        } else {
            None
        };
        let mut receipt =
            json!({"rows":[["B+","C+","A+"],["B-","C-","A-"]],"solved":self.is_solved()});
        if matrices {
            receipt["legend"] = json!(
                "R红 O橙 W白 Y黄 G绿 B蓝。faces 从上到下每行从左到右，edges 按上右下左排列。"
            );
        }
        let faces = [
            ("U", V::Y),
            ("F", V::Z),
            ("R", V::X),
            ("D", -V::Y),
            ("B", -V::Z),
            ("L", -V::X),
        ];
        for (i, (name, normal)) in faces.into_iter().enumerate() {
            let camera = Camera {
                q: along(normal),
                zoom: 1.,
            };
            let edges = [V::Y, V::X, -V::Y, -V::X].map(|dir| {
                faces
                    .iter()
                    .find(|(_, v)| (camera.q * *v).dot(dir) > 0.99)
                    .unwrap()
                    .0
            });
            if matrices {
                let mut rows = [['?'; 3]; 3];
                for part in &parts {
                    for face in &part.solid.0 {
                        if face.normal == normal
                            && let Some(color) = face.sticker
                        {
                            let point = camera.q * part.solid.center();
                            rows[(1. - point.y).round() as usize]
                                [(1. + point.x).round() as usize] =
                                ['R', 'O', 'W', 'Y', 'G', 'B'][color];
                        }
                    }
                }
                receipt["faces"][name] = json!(rows.map(|row| row.into_iter().collect::<String>()));
                receipt["edges"][name] = json!(edges);
            }
            if let Some(img) = &mut image {
                let c = n as f32 / 2.;
                let scene = Scene::new(
                    &parts,
                    camera,
                    pos2(c, c),
                    n as f32 * 0.26,
                    None,
                    &self.palette,
                );
                let panel = scene.raster_grip(n, None)?;
                let x = (n * (i as u32 % 3)) as i32;
                let y = (n * (i as u32 / 3)) as i32;
                img.draw_pixmap(
                    x,
                    y,
                    panel.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                let center = pos2(x as f32 + c, y as f32 + c);
                markers::letter(img, center - vec2(0.88, 0.88) * c, name, c * 0.22);
                for (edge, dir) in edges
                    .into_iter()
                    .zip([-Vec2::Y, Vec2::X, Vec2::Y, -Vec2::X])
                {
                    markers::letter(img, center + dir * (0.89 * c), edge, c * 0.15);
                }
            }
        }
        Ok(Frame {
            png: match image {
                Some(img) => img.encode_png().map_err(|e| e.to_string())?,
                None => Vec::new(),
            },
            receipt,
        })
    }

    pub(crate) fn twist(
        &mut self,
        axis: &str,
        region: usize,
        degrees: Option<f64>,
        steps: Option<i32>,
    ) -> Result<Value, String> {
        let board = self.board();
        let name = self.axes.resolve(board, axis, region, degrees, steps)?;
        let angle = board
            .plan(&name)
            .ok()
            .map(|p| (-p.angle.to_degrees() * 1e6).round() / 1e6);
        let mut receipt = self.play(name);
        if let Some(d) = angle {
            receipt["degrees"] = json!(d);
        }
        Ok(receipt)
    }

    fn play(&mut self, name: String) -> Value {
        let outcome = match self.session.play(name).outcome {
            Outcome::Blocked => "blocked",
            Outcome::Applied => "applied",
        };
        json!({"outcome":outcome,"solved":self.is_solved()})
    }

    pub fn apply(&mut self, command: Command) -> Result<Frame, String> {
        let mut receipt = json!({});
        let center = self.size as f32 * 0.5;
        let mut reference = false;
        let mut controls = false;
        let mut geometry = false;
        let mut grip = None;
        if matches!(&command, Command::Axes | Command::Hold { .. }) {
            receipt["direction"] = json!(
                "degrees 和 steps 符号始终相对轴正端，与 region 无关。正值从正端看顺时针，从负端看逆时针。"
            );
        }
        match command {
            Command::Look => (),
            Command::Sheet => return self.sheet_data(true, true),
            Command::Axes => {
                controls = true;
                geometry = true;
            }
            Command::Face { axis, side } => {
                if !matches!(side, -1 | 1) {
                    return Err("side must be 1 or -1".into());
                }
                let name = &self.axes.names(&axis, 1)?[0];
                self.camera = Camera {
                    q: along(self.session.puzzle().grips()[name].axis * side as f64),
                    zoom: 1.,
                };
                self.offset = Vec2::ZERO;
            }
            Command::Hold {
                axis,
                region,
                degrees,
                steps,
            } => {
                let board = self.session.puzzle();
                let name = self.axes.resolve(board, &axis, region, degrees, steps)?;
                grip = Some((
                    format!("{axis}{region}"),
                    board.grips().remove(&name).unwrap(),
                ));
            }
            Command::Twist {
                axis,
                region,
                degrees,
                steps,
            } => {
                receipt = self.twist(&axis, region, degrees, steps)?;
            }
            Command::Reference => reference = true,
            Command::Controls => controls = true,
            Command::Grip { name } => {
                let g = self
                    .session
                    .puzzle()
                    .grips()
                    .remove(&name)
                    .ok_or("unknown move")?;
                grip = Some((name, g));
            }
            Command::Along { name } => {
                let g = self
                    .session
                    .puzzle()
                    .grips()
                    .remove(&name)
                    .ok_or("unknown move")?;
                self.camera = Camera {
                    q: along(end(&g)),
                    zoom: 1.,
                };
                self.offset = Vec2::ZERO;
            }
            Command::Orbit { yaw, pitch } => {
                if !yaw.is_finite() || !pitch.is_finite() {
                    return Err("invalid angle".into());
                }
                self.camera.q = (DQuat::from_rotation_x(pitch.to_radians())
                    * DQuat::from_rotation_y(-yaw.to_radians())
                    * self.camera.q)
                    .normalize();
                self.offset = Vec2::ZERO;
            }
            Command::Opposite => {
                self.camera.q =
                    (DQuat::from_rotation_y(std::f64::consts::PI) * self.camera.q).normalize();
                self.offset.x *= -1.;
            }
            Command::Zoom { x, y, factor } => {
                if ![x, y].iter().all(|v| (0.0..=1.).contains(v)) || !(1.0..=6.).contains(&factor) {
                    return Err("expected normalized x,y and zoom factor 1..6".into());
                }
                // Focus on a point in the *current* image, with absolute magnification.
                let offset = (self.offset - vec2(x - 0.5, y - 0.5) * self.size as f32)
                    * (factor / self.camera.zoom);
                if offset.length() > center * factor {
                    return Err("focus outside the puzzle viewport".into());
                }
                self.offset = offset;
                self.camera.zoom = factor;
            }
            Command::ResetView => {
                self.camera = Camera::default();
                self.offset = Vec2::ZERO;
            }
            Command::Turn { name } => {
                if !self.session.puzzle().grips().contains_key(&name) {
                    return Err("unknown move".into());
                }
                receipt = self.play(name);
            }
        }
        receipt["solved"] = json!(self.session.is_solved());
        let current;
        let parts = if reference {
            &self.reference
        } else {
            current = self.session.observe();
            &current
        };
        let origin = pos2(center, center) + self.offset;
        let scale = self.scale * self.camera.zoom;
        let scene = Scene::new(parts, self.camera, origin, scale, None, &self.palette);
        let layer = scene.raster_grip(self.size, grip.as_ref().map(|(_, g)| g))?;
        let mut image = Pixmap::new(self.size, self.size).ok_or("image allocation failed")?;
        image.fill(tiny_skia::Color::from_rgba8(235, 240, 248, 255));
        image.draw_pixmap(
            0,
            0,
            layer.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        if controls || grip.is_some() {
            let marks = if let Some((name, g)) = grip {
                vec![(name, g)]
            } else if geometry {
                let (legend, marks) = self
                    .axes
                    .legend(&self.session.puzzle().grips(), self.camera);
                receipt["axes"] = legend;
                marks
            } else {
                let mut axes: Vec<Vec<(String, Grip)>> = vec![];
                for (name, g) in self.session.puzzle().grips() {
                    if let Some(group) = axes.iter_mut().find(|group| {
                        let other = &group[0].1;
                        other.axis.distance(g.axis) < 1e-7 && other.pivot.distance(g.pivot) < 1e-7
                    }) {
                        group.push((name, g));
                    } else {
                        axes.push(vec![(name, g)]);
                    }
                }
                let mut legend = json!({});
                let mut labels = Vec::new();
                for mut group in axes {
                    // Prefer the nearest outer layer and the unsuffixed name.
                    let facing = (self.camera.q * group[0].1.axis).z >= 0.;
                    group.sort_by(|(a, g), (b, h)| {
                        let depth = |g: &Grip| {
                            g.bands
                                .iter()
                                .map(|&(lo, hi)| if facing { lo } else { -hi })
                                .fold(f64::INFINITY, f64::min)
                        };
                        depth(h)
                            .total_cmp(&depth(g))
                            .then(a.len().cmp(&b.len()))
                            .then(a.cmp(b))
                    });
                    legend[&group[0].0] = json!(group.iter().map(|(n, _)| n).collect::<Vec<_>>());
                    labels.push(group.remove(0));
                }
                receipt["axes"] = legend;
                labels
            };
            let view = self.camera.q.inverse() * V::Z;
            let mut occupied = Vec::new();
            for (name, g) in marks {
                let dot = view.dot(g.axis);
                let normal = if dot < 0. { -g.axis } else { g.axis };
                let point = axis_surface(parts, g.pivot, normal);
                let anchor = origin + self.camera.vector(point) * scale;
                let dir = if dot.abs() < 1e-6 {
                    None
                } else {
                    Some(sign(&g) * dot < 0.)
                };
                let tangent = self.camera.vector(g.axis.cross(view) * sign(&g));
                markers::draw(&mut image, anchor, &name, dir, tangent, &mut occupied);
                if !controls {
                    receipt["move"] = json!(name);
                    receipt["direction"] = json!(match dir {
                        Some(true) => "cw",
                        Some(false) => "ccw",
                        None => "edge_on",
                    });
                    match g.motion {
                        Motion::Exact(r) => {
                            receipt["degrees"] = json!((r.to_degrees().abs() * 1e4).round() / 1e4)
                        }
                        Motion::Steps(n) => receipt["steps"] = json!(n.unsigned_abs()),
                    }
                }
            }
        }
        Ok(Frame {
            png: image.encode_png().map_err(|e| e.to_string())?,
            receipt,
        })
    }
}

// Intersect the control axis with the outermost outward-facing polygon.
// A tip, an edge and an offset face all use the same projection.
fn axis_surface(parts: &[Surface], pivot: V, normal: V) -> V {
    let distance = parts
        .iter()
        .flat_map(|s| &s.solid.0)
        .filter_map(|f| {
            let dot = f.normal.dot(normal);
            if dot < 1e-7 {
                return None;
            }
            let d = (f.vertices[0] - pivot).dot(f.normal) / dot;
            let p = pivot + normal * d;
            f.vertices
                .iter()
                .zip(f.vertices.iter().cycle().skip(1))
                .all(|(&a, &b)| (b - a).cross(p - a).dot(f.normal) >= -1e-8)
                .then_some(d)
        })
        .max_by(f64::total_cmp)
        .unwrap_or(0.);
    pivot + normal * distance
}
