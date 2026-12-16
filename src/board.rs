use cubex_core::{
    Puzzle,
    assembly::{Assembly, Block},
    cube::{Cube, Turn},
    geometry::Solid,
};
use glam::DVec3 as V;

#[derive(Clone)]
pub enum Board {
    Classic(Cube),
    Puppet(Assembly),
    Wall(Assembly),
    Bagua(Assembly),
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
            _ => Self::Classic(Cube::default()),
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
        }
    }

    pub fn frame(&self) -> glam::DQuat {
        match self {
            Self::Bagua(a) => a.frame_rotation(),
            _ => glam::DQuat::IDENTITY,
        }
    }

    pub fn drag_name(&self, axis: usize, point: V, positive: bool, half: bool) -> Option<String> {
        let layer = (self.frame().inverse() * point)[axis];
        if matches!(self, Self::Bagua(_)) {
            let index = [-0.225, 0.225].partition_point(|&cut| layer > cut);
            return Some(pcubes_name(axis, index, 3, positive));
        }
        if matches!(self, Self::Wall(_)) {
            return Some(wall_name(axis, layer * 6., positive));
        }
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
        }
    }
    fn is_solved(&self) -> bool {
        match self {
            Self::Classic(c) => c.is_solved(),
            Self::Puppet(a) | Self::Wall(a) | Self::Bagua(a) => a.is_solved(),
        }
    }
    fn attempt(&self, name: &String) -> Option<Self> {
        match self {
            Self::Classic(c) => c.attempt(&Turn::parse(name)?).map(Self::Classic),
            Self::Puppet(a) => a.attempt(name).map(Self::Puppet),
            Self::Bagua(a) => a.attempt(name).map(Self::Bagua),
            Self::Wall(a) => a.attempt(name).map(Self::Wall),
        }
    }
}
