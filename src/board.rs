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
}

pub struct Surface {
    pub part: usize,
    pub sub: usize,
    pub solid: Solid,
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
            Self::Puppet(a) | Self::Wall(a) => {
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
            Self::Wall(_) => Some(wall_name(t.axis, 2.5 * t.layer as f64, t.quarters > 0)),
        }
    }

    pub fn drag_name(&self, axis: usize, point: V, positive: bool, half: bool) -> Option<String> {
        let layer = point[axis];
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
            Self::Wall(_) => (0..3)
                .flat_map(|a| (0..6).map(move |l| format!("A{a}L{l}")))
                .collect(),
        };
        names.extend_from_within(..);
        let mid = names.len() / 2;
        for name in &mut names[mid..] {
            name.push('\'');
        }
        names
    }
}

// pCubes uses X, -Z, Y. Each axis has six selection intervals.
fn wall_name(axis: usize, offset: f64, positive: bool) -> String {
    let layer = (if axis == 2 { -offset } else { offset } + 3.)
        .floor()
        .clamp(0., 5.) as usize;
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
                    solid,
                })
                .collect(),
            Self::Puppet(a) | Self::Wall(a) => a
                .surfaces()
                .map(|(part, sub, solid)| Surface { part, sub, solid })
                .collect(),
        }
    }
    fn is_solved(&self) -> bool {
        match self {
            Self::Classic(c) => c.is_solved(),
            Self::Puppet(a) | Self::Wall(a) => a.is_solved(),
        }
    }
    fn attempt(&self, name: &String) -> Option<Self> {
        match self {
            Self::Classic(c) => c.attempt(&Turn::parse(name)?).map(Self::Classic),
            Self::Puppet(a) => a.attempt(name).map(Self::Puppet),
            Self::Wall(a) => a.attempt(name).map(Self::Wall),
        }
    }
}
