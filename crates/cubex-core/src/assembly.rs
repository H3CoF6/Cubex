//! Rigid puzzles with arbitrary fixed axes and puzzle-defined signed moves.
//! Each part may be a union of convex solids. Geometry stays in the home
//! frame so successive turns only accumulate error in one rigid pose.
use crate::{Puzzle, geometry::Solid, sweep};
use glam::{DQuat, DVec3 as V};
use std::{collections::BTreeMap, sync::Arc};

const EPS: f64 = 1e-9;

pub struct Part {
    /// Volumes that must lie wholly in or wholly outside a selected layer.
    pub logical: Vec<Solid>,
    /// Closed, outward-wound convex components, possibly protruding.
    pub collision: Vec<Solid>,
    pub surface: Vec<Solid>,
}

#[derive(Clone, Copy)]
pub struct LayerTurn {
    pub pivot: V,
    pub axis: V,
    /// Distances along the normalized axis relative to the pivot.
    pub min: f64,
    pub max: f64,
    /// Right-handed radians. Opposite half turns are distinct moves.
    pub angle: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Block {
    UnknownTurn,
    EmptyLayer,
    Straddles {
        part: usize,
    },
    Contact {
        moving: usize,
        fixed: usize,
        angle: f64,
    },
}

#[derive(Clone, Copy)]
struct Pose {
    rotation: DQuat,
    offset: V,
}

impl Pose {
    fn apply(self, point: V) -> V {
        self.rotation * point + self.offset
    }
    fn transform(self, solid: &Solid) -> Solid {
        let mut result = solid.clone();
        for f in &mut result.0 {
            f.normal = self.rotation * f.normal;
            for v in &mut f.vertices {
                *v = self.apply(*v);
            }
        }
        result
    }
    fn rotate(&mut self, q: DQuat, pivot: V) {
        self.rotation = (q * self.rotation).normalize();
        self.offset = pivot + q * (self.offset - pivot);
    }
}

#[derive(Clone)]
pub struct Assembly {
    parts: Arc<[Part]>,
    poses: Vec<Pose>,
    moves: Arc<BTreeMap<String, LayerTurn>>,
    unmarked: BTreeMap<usize, V>,
}

impl Assembly {
    pub fn new(
        parts: Vec<Part>,
        mut moves: BTreeMap<String, LayerTurn>,
    ) -> Result<Self, &'static str> {
        if parts.is_empty() || moves.is_empty() {
            return Err("empty assembly");
        }
        for t in moves.values_mut() {
            t.axis = t.axis.try_normalize().ok_or("invalid axis")?;
            if !t.pivot.is_finite()
                || !t.angle.is_finite()
                || t.angle == 0.
                || t.min.is_nan()
                || t.max.is_nan()
                || t.min >= t.max
            {
                return Err("invalid turn");
            }
        }
        for part in &parts {
            if part.logical.is_empty() || part.collision.is_empty() {
                return Err("empty part");
            }
            for s in part.logical.iter().chain(&part.collision) {
                if s.0.len() < 4
                    || s.0.iter().any(|f| {
                        f.vertices.len() < 3
                            || !f.normal.is_normalized()
                            || f.vertices.iter().any(|v| !v.is_finite())
                    })
                {
                    return Err("invalid solid");
                }
            }
        }
        Ok(Self {
            poses: vec![
                Pose {
                    rotation: DQuat::IDENTITY,
                    offset: V::ZERO
                };
                parts.len()
            ],
            parts: parts.into(),
            unmarked: BTreeMap::new(),
            moves: Arc::new(moves),
        })
    }

    /// A plain center may spin about its home axis without changing its identity.
    pub fn with_unmarked_center(mut self, part: usize, axis: V) -> Result<Self, &'static str> {
        if part >= self.parts.len() {
            return Err("unknown part");
        }
        self.unmarked
            .insert(part, axis.try_normalize().ok_or("invalid center axis")?);
        Ok(self)
    }

    /// Host import of a snapshot for puzzles with a common origin.
    pub fn with_rotations(mut self, rotations: &[DQuat]) -> Result<Self, &'static str> {
        if rotations.len() != self.poses.len() || rotations.iter().any(|q| !q.is_normalized()) {
            return Err("invalid part rotations");
        }
        for (pose, &rotation) in self.poses.iter_mut().zip(rotations) {
            *pose = Pose {
                rotation: rotation.normalize(),
                offset: V::ZERO,
            };
        }
        Ok(self)
    }

    pub fn solved(&self) -> Self {
        let mut result = self.clone();
        result.poses.fill(Pose {
            rotation: DQuat::IDENTITY,
            offset: V::ZERO,
        });
        result
    }

    /// Inspect a move without changing any pose. The earliest contact is
    /// measured along the requested direction, even for negative angles.
    pub fn preview(&self, name: &str) -> Result<Vec<usize>, Block> {
        let t = self.moves.get(name).ok_or(Block::UnknownTurn)?;
        let mut moving = Vec::new();
        let mut fixed = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
            let mut inside = false;
            let mut outside = false;
            for s in &part.logical {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for &v in s.0.iter().flat_map(|f| &f.vertices) {
                    let d = (self.poses[i].apply(v) - t.pivot).dot(t.axis);
                    lo = lo.min(d);
                    hi = hi.max(d);
                }
                inside |= hi > t.min + EPS && lo < t.max - EPS;
                outside |= lo < t.min - EPS || hi > t.max + EPS;
            }
            if inside && outside {
                return Err(Block::Straddles { part: i });
            }
            if inside {
                moving.push(i);
            } else {
                fixed.push(i);
            }
        }
        if moving.is_empty() {
            return Err(Block::EmptyLayer);
        }
        let hulls: Vec<Vec<_>> = self
            .parts
            .iter()
            .zip(&self.poses)
            .map(|(part, pose)| {
                part.collision
                    .iter()
                    .map(|s| sweep::Hull::new(&pose.transform(s), t.pivot, t.axis))
                    .collect()
            })
            .collect();
        let mut first = None;
        let mut limit = t.angle;
        for &i in &moving {
            for &j in &fixed {
                for a in &hulls[i] {
                    for b in &hulls[j] {
                        if let Some(angle) = sweep::contact(a, b, t.axis, limit) {
                            if angle == 0. {
                                return Err(Block::Contact {
                                    moving: i,
                                    fixed: j,
                                    angle,
                                });
                            }
                            limit = angle;
                            first = Some(Block::Contact {
                                moving: i,
                                fixed: j,
                                angle,
                            });
                        }
                    }
                }
            }
        }
        match first {
            Some(block) => Err(block),
            None => Ok(moving),
        }
    }
}

impl Puzzle for Assembly {
    type Action = String;
    type Observation = Vec<Solid>;
    fn observe(&self) -> Vec<Solid> {
        self.parts
            .iter()
            .zip(&self.poses)
            .flat_map(|(p, pose)| p.surface.iter().map(|s| pose.transform(s)))
            .collect()
    }
    /// By default all parts are marked, including their orientation.
    fn is_solved(&self) -> bool {
        self.poses.iter().enumerate().all(|(i, p)| {
            p.offset.length() < EPS
                && match self.unmarked.get(&i) {
                    Some(&axis) => (p.rotation * axis).distance(axis) < EPS,
                    None => p.rotation.xyz().length() < EPS,
                }
        })
    }
    fn attempt(&self, action: &String) -> Option<Self> {
        let moving = self.preview(action).ok()?;
        let t = self.moves[action];
        let q = DQuat::from_axis_angle(t.axis, t.angle);
        let mut next = self.clone();
        for i in moving {
            next.poses[i].rotate(q, t.pivot);
        }
        Some(next)
    }
}
