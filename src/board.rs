use cubex_core::{
    Puzzle,
    assembly::{Assembly, Block},
    cube::{Cube, Turn},
    geometry::Solid,
};
use glam::DVec3 as V;
use serde_json::Value;
use std::collections::BTreeMap;

const PCUBES_PALETTE: [[u8; 3]; 6] = [
    [200, 0, 0],
    [255, 128, 10],
    [0, 0, 200],
    [0, 150, 0],
    [255, 255, 0],
    [255, 255, 255],
];

#[derive(Clone)]
pub struct Pcubes {
    pub assembly: Assembly,
    pub palette: Vec<[u8; 3]>,
    drag_moves: BTreeMap<(usize, usize, bool), String>,
    drag_steps: BTreeMap<(usize, usize, bool), String>,
    moves: Vec<String>,
}

#[derive(Clone)]
pub enum Board {
    Classic(Cube),
    Puppet(Assembly),
    Wall(Assembly),
    Bagua(Assembly),
    Pcubes(Pcubes),
}

pub struct Surface {
    pub part: usize,
    pub sub: usize,
    pub solid: Solid,
    pub trigram_rotation: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub name: String,
    pub moving: Vec<usize>,
    pub axis: V,
    pub pivot: V,
    pub angle: f64,
}

fn load_pcubes(json: &'static str) -> Pcubes {
    let (assembly, palette) =
        cubex_format::load_with_palette(json).expect("embedded pCubes definition");
    let palette = palette
        .iter()
        .map(|rgb| {
            assert!(rgb.len() == 6, "expected RRGGBB palette entry");
            let byte = |at: usize| u8::from_str_radix(&rgb[at..at + 2], 16).expect("hex color");
            [byte(0), byte(2), byte(4)]
        })
        .collect();
    let root: Value = serde_json::from_str(json).expect("embedded pCubes metadata");
    let mut drag_moves: BTreeMap<(usize, usize, bool), String> = BTreeMap::new();
    let mut drag_steps: BTreeMap<(usize, usize, bool), String> = BTreeMap::new();
    let mut moves = Vec::new();
    if let Some(selections) = root.get("selections").and_then(Value::as_object) {
        for (name, selection) in selections {
            moves.push(name.clone());
            let Some(axis) = selection.get("axis").and_then(Value::as_u64) else {
                continue;
            };
            let exact = selection.get("degrees").and_then(Value::as_f64);
            let steps = selection.get("steps").and_then(Value::as_i64);
            let positive = match (exact, steps) {
                (Some(degrees), _) if degrees != 0. => degrees > 0.,
                (_, Some(steps)) if steps != 0 => steps > 0,
                _ => continue,
            };
            let Some(layers) = selection.get("layers").and_then(Value::as_array) else {
                continue;
            };
            for layer in layers.iter().filter_map(Value::as_u64) {
                let key = (axis as usize, layer as usize, positive);
                if steps.is_some() {
                    drag_steps.entry(key).or_insert_with(|| name.clone());
                } else {
                    drag_moves.insert(key, name.clone());
                }
            }
        }
    }
    Pcubes {
        assembly,
        palette,
        drag_moves,
        drag_steps,
        moves,
    }
}

impl Board {
    pub fn load(index: usize) -> Self {
        match index {
            1 => Self::Puppet(
                cubex_twistylab::puppet(include_str!(
                    "../crates/cubex-twistylab/tests/puppet.code"
                ))
                .expect("embedded Puppet I")
                .solved(),
            ),
            2 => Self::Wall(
                cubex_format::load(include_str!("../assets/wallcube.json"))
                    .expect("embedded Wallcube"),
            ),
            3 => Self::Bagua(
                cubex_format::load(include_str!("../assets/bagua.json")).expect("embedded Bagua"),
            ),
            4 => Self::Pcubes(load_pcubes(include_str!("../assets/skewb.json"))),
            5 => Self::Pcubes(load_pcubes(include_str!("../assets/pyraminx.json"))),
            6 => Self::Pcubes(load_pcubes(include_str!("../assets/megaminx.json"))),
            7 => Self::Pcubes(load_pcubes(include_str!("../assets/mastermorphix.json"))),
            8 => Self::Pcubes(load_pcubes(include_str!("../assets/axis_cube.json"))),
            9 => Self::Pcubes(load_pcubes(include_str!("../assets/mirror_cube.json"))),
            10 => Self::Pcubes(load_pcubes(include_str!("../assets/ghost_cube.json"))),
            11 => Self::Pcubes(load_pcubes(include_str!("../assets/curvy_copter.json"))),
            12 => Self::Pcubes(load_pcubes(include_str!("../assets/helicopter_cube.json"))),
            _ => Self::Classic(Cube::default()),
        }
    }

    pub fn palette(&self) -> Option<Vec<[u8; 3]>> {
        match self {
            Self::Classic(_) | Self::Puppet(_) => None,
            Self::Wall(_) | Self::Bagua(_) => Some(PCUBES_PALETTE.to_vec()),
            Self::Pcubes(p) => Some(p.palette.clone()),
        }
    }

    pub fn plan(&self, name: &str) -> Result<Path, Block> {
        match self {
            Self::Classic(c) => {
                let t = Turn::parse(name).ok_or(Block::UnknownTurn)?;
                let moving = c
                    .observe()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| t.includes(s.center()).then_some(i))
                    .collect();
                Ok(Path {
                    name: name.into(),
                    moving,
                    axis: V::AXES[t.axis],
                    pivot: V::ZERO,
                    angle: t.angle(),
                })
            }
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => {
                let p = a.plan(name)?;
                Ok(Path {
                    name: name.into(),
                    moving: p.moving,
                    axis: p.axis,
                    pivot: p.pivot,
                    angle: p.angle,
                })
            }
            Self::Pcubes(p) => {
                let plan = p.assembly.plan(name)?;
                Ok(Path {
                    name: name.into(),
                    moving: plan.moving,
                    axis: plan.axis,
                    pivot: plan.pivot,
                    angle: plan.angle,
                })
            }
        }
    }

    pub fn key(&self, t: Turn, half: bool) -> Option<String> {
        let mut t = t;
        match self {
            Self::Classic(_) => Some(t.to_string()),
            Self::Puppet(_) => {
                if t.layer == 0 {
                    return None;
                }
                let wide = t.layer < 0;
                t.layer = 1;
                if half {
                    t.quarters *= 2;
                }
                let name = t.to_string();
                Some(if wide { name.to_lowercase() } else { name })
            }
            Self::Bagua(_) => Some(pcubes_name(
                t.axis,
                (t.layer + 1) as usize,
                3,
                t.quarters > 0,
            )),
            Self::Wall(_) => Some(wall_name(t.axis, 2.5 * t.layer as f64, t.quarters > 0)),
            Self::Pcubes(_) => None,
        }
    }

    pub fn frame(&self) -> glam::DQuat {
        match self {
            Self::Bagua(a) => a.frame_rotation(),
            Self::Pcubes(p) => p.assembly.frame_rotation(),
            _ => glam::DQuat::IDENTITY,
        }
    }

    /// World-space candidate rotation axes for drag picking.
    pub fn drag_axes(&self) -> Vec<(usize, V, V)> {
        match self {
            Self::Classic(_) | Self::Puppet(_) => {
                (0..3).map(|i| (i, V::AXES[i], V::ZERO)).collect()
            }
            Self::Wall(_) | Self::Bagua(_) => {
                let frame = self.frame();
                (0..3).map(|i| (i, frame * V::AXES[i], V::ZERO)).collect()
            }
            Self::Pcubes(p) => p
                .assembly
                .layer_axes()
                .into_iter()
                .enumerate()
                .map(|(i, a)| (i, a.normal, a.pivot))
                .collect(),
        }
    }

    pub fn drag_name(&self, axis: usize, point: V, positive: bool, half: bool) -> Option<String> {
        match self {
            Self::Classic(_) | Self::Puppet(_) => {
                let layer = point[axis];
                let layer = if matches!(self, Self::Puppet(_)) {
                    if layer < -0.5 {
                        return None;
                    }
                    if layer > 0.5 { 1 } else { -1 }
                } else {
                    layer.round() as i8
                };
                self.key(
                    Turn {
                        axis,
                        layer,
                        quarters: if positive { 1 } else { -1 },
                    },
                    half,
                )
            }
            Self::Bagua(_) => {
                let layer = (self.frame().inverse() * point)[axis];
                let index = [-0.225, 0.225].partition_point(|&cut| layer > cut);
                Some(pcubes_name(axis, index, 3, positive))
            }
            Self::Wall(_) => {
                let layer = (self.frame().inverse() * point)[axis];
                Some(wall_name(axis, layer * 6., positive))
            }
            Self::Pcubes(p) => {
                let axes = p.assembly.layer_axes();
                let a = axes.get(axis)?;
                let distance = (point - a.pivot).dot(a.normal);
                let layer = a.distances.partition_point(|&cut| distance > cut);
                let key = (axis, layer, positive);
                let map = if half { &p.drag_steps } else { &p.drag_moves };
                map.get(&key)
                    .or_else(|| p.drag_steps.get(&key))
                    .or_else(|| p.drag_moves.get(&key))
                    .cloned()
            }
        }
    }

    pub fn part_count(&self) -> usize {
        match self {
            Self::Classic(c) => c.observe().len(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a.part_count(),
            Self::Pcubes(p) => p.assembly.part_count(),
        }
    }

    pub fn scramble_options(&self) -> Vec<String> {
        let mut names = match self {
            Self::Classic(_) => ["R", "U", "F", "L", "D", "B"].map(String::from).to_vec(),
            Self::Puppet(_) => [
                "R", "U", "F", "r", "u", "f", "R2", "U2", "F2", "r2", "u2", "f2",
            ]
            .map(String::from)
            .to_vec(),
            Self::Wall(_) | Self::Bagua(_) => {
                let count = if matches!(self, Self::Wall(_)) { 6 } else { 3 };
                (0..3)
                    .flat_map(|a| (0..count).map(move |l| format!("A{a}L{l}")))
                    .collect()
            }
            Self::Pcubes(p) => return p.moves.clone(),
        };
        names.extend_from_within(..);
        let mid = names.len() / 2;
        for name in &mut names[mid..] {
            name.push('\'');
        }
        names
    }
}

fn wall_name(axis: usize, offset: f64, positive: bool) -> String {
    let layer = (offset + 3.).floor().clamp(0., 5.) as usize;
    pcubes_name(axis, layer, 6, positive)
}

// pCubes uses X, -Z, Y. Reverse both layer order and direction along Z.
fn pcubes_name(axis: usize, layer: usize, count: usize, positive: bool) -> String {
    let layer = if axis == 2 { count - 1 - layer } else { layer };
    let suffix = if positive ^ (axis == 2) { "'" } else { "" };
    format!("A{}L{layer}{suffix}", [0, 2, 1][axis])
}

impl Puzzle for Board {
    type Observation = Vec<Surface>;
    type Action = String;
    fn observe(&self) -> Vec<Surface> {
        match self {
            Self::Classic(c) => c
                .observe()
                .into_iter()
                .enumerate()
                .map(|(part, solid)| Surface {
                    part,
                    sub: 0,
                    trigram_rotation: None,
                    solid,
                })
                .collect(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a
                .surfaces()
                .map(|(part, sub, solid)| Surface {
                    part,
                    sub,
                    solid,
                    trigram_rotation: if matches!(self, Self::Bagua(_)) {
                        match part {
                            22 | 70 => Some(3),
                            56 => Some(7),
                            75 | 123 => Some(1),
                            89 => Some(5),
                            _ => None,
                        }
                    } else {
                        None
                    },
                })
                .collect(),
            Self::Pcubes(p) => p
                .assembly
                .surfaces()
                .map(|(part, sub, solid)| Surface {
                    part,
                    sub,
                    solid,
                    trigram_rotation: None,
                })
                .collect(),
        }
    }
    fn is_solved(&self) -> bool {
        match self {
            Self::Classic(c) => c.is_solved(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a.is_solved(),
            Self::Pcubes(p) => p.assembly.is_solved(),
        }
    }
    fn attempt(&self, name: &String) -> Option<Self> {
        match self {
            Self::Classic(c) => c.attempt(&Turn::parse(name)?).map(Self::Classic),
            Self::Puppet(a) => a.attempt(name).map(Self::Puppet),
            Self::Bagua(a) => a.attempt(name).map(Self::Bagua),
            Self::Wall(a) => a.attempt(name).map(Self::Wall),
            Self::Pcubes(p) => {
                let mut next = p.clone();
                next.assembly = p.assembly.attempt(name)?;
                Some(Self::Pcubes(next))
            }
        }
    }
}
