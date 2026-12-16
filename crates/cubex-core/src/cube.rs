use crate::{Puzzle, geometry::Solid};
use glam::{DQuat, DVec3 as V};
use std::f64::consts::FRAC_PI_2;

/// Right-handed quarter turns around a positive world axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub axis: usize,
    pub layer: i8,
    pub quarters: i8,
}

impl Turn {
    pub fn inverse(self) -> Self {
        Self {
            quarters: -self.quarters,
            ..self
        }
    }
    pub fn angle(self) -> f64 {
        self.quarters as f64 * FRAC_PI_2
    }
    pub fn rotation(self, angle: f64) -> DQuat {
        DQuat::from_axis_angle(V::AXES[self.axis], angle)
    }
    pub fn includes(self, center: V) -> bool {
        center[self.axis].round() as i8 == self.layer
    }

    const NAMES: [[char; 3]; 3] = [['L', 'M', 'R'], ['D', 'E', 'U'], ['B', 'S', 'F']];
    fn clockwise(axis: usize, layer: i8) -> i8 {
        match layer {
            0 if axis == 2 => -1,
            0 => 1,
            _ => -layer,
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        let mut chars = s.chars();
        let name = chars.next()?;
        let factor = match chars.as_str() {
            "" => 1,
            "'" => -1,
            "2" => 2,
            "2'" => -2,
            _ => return None,
        };
        for (axis, row) in Self::NAMES.iter().enumerate() {
            if let Some(index) = row.iter().position(|c| *c == name) {
                let layer = index as i8 - 1;
                return Some(Self {
                    axis,
                    layer,
                    quarters: Self::clockwise(axis, layer) * factor,
                });
            }
        }
        None
    }
}
impl std::fmt::Display for Turn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = Self::NAMES[self.axis][(self.layer + 1) as usize];
        let suffix = match self.quarters * Self::clockwise(self.axis, self.layer) {
            1 => "",
            -1 => "'",
            2 => "2",
            _ => "2'",
        };
        write!(f, "{name}{suffix}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cube(Vec<Solid>);
impl Default for Cube {
    fn default() -> Self {
        let mut parts = vec![Solid::cube(1.5)];
        for axis in V::AXES {
            for d in [-0.5, 0.5] {
                parts = parts
                    .into_iter()
                    .flat_map(|s| s.split(axis * d, axis))
                    .collect();
            }
        }
        parts.retain(|s| s.0.iter().any(|f| f.sticker.is_some()));
        Self(parts)
    }
}

impl Puzzle for Cube {
    type Action = Turn;
    type Observation = Vec<Solid>;
    fn observe(&self) -> Self::Observation {
        self.0.clone()
    }
    fn is_solved(&self) -> bool {
        let mut normals = [None; 6];
        for face in self.0.iter().flat_map(|s| &s.0) {
            if let Some(i) = face.sticker
                && *normals[i].get_or_insert(face.normal) != face.normal
            {
                return false;
            }
        }
        true
    }
    fn attempt(&self, t: &Turn) -> Option<Self> {
        if t.axis >= 3 || !(-1..=1).contains(&t.layer) || !matches!(t.quarters, -2 | -1 | 1 | 2) {
            return None;
        }
        let mut next = self.clone();
        let rot = t.rotation(t.angle());
        for part in &mut next.0 {
            if t.includes(part.center()) {
                for face in &mut part.0 {
                    face.normal = (rot * face.normal).round();
                    for p in &mut face.vertices {
                        // The three-by-three lies on an exact half-unit lattice.
                        *p = ((rot * *p) * 2.).round() * 0.5;
                    }
                }
            }
        }
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Outcome, Session};
    #[test]
    fn exterior_and_notation() {
        let c = Cube::default();
        assert_eq!(c.0.len(), 26);
        assert_eq!(
            c.0.iter()
                .flat_map(|s| &s.0)
                .filter(|f| f.sticker.is_some())
                .count(),
            54
        );
        for name in "U F L B R D M E S R' D2 F2'".split_whitespace() {
            let t = Turn::parse(name).unwrap();
            assert_eq!(t.to_string(), name);
            let moved = c.attempt(&t).unwrap();
            assert!(!moved.is_solved());
            assert_eq!(moved.attempt(&t.inverse()).unwrap(), c);
        }
    }

    #[test]
    fn replay_and_exact_return() {
        let mut live = Session::new(Cube::default());
        let bad = Turn {
            axis: 0,
            layer: 3,
            quarters: 1,
        };
        assert_eq!(live.play(bad).outcome, Outcome::Blocked);
        assert!(live.is_solved());
        for i in 1..=6 {
            for name in ["R", "U", "R'", "U'"] {
                live.play(Turn::parse(name).unwrap());
            }
            assert_eq!(live.is_solved(), i == 6);
        }
        let mut replay = Session::new(Cube::default());
        for e in live.events() {
            assert_eq!(replay.play(e.action), e);
        }
        assert_eq!(replay.observe(), Cube::default().observe());
    }
}
