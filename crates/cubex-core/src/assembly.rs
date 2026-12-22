//! Rigid puzzles with fixed or moving axes and puzzle-defined signed moves.
//! Each part may be a union of convex solids. Geometry stays in the home
//! frame so successive turns only accumulate error in one rigid pose.
use crate::{Puzzle, geometry::Solid, sweep};
use glam::{DQuat, DVec3 as V};
use std::{collections::BTreeMap, sync::Arc};

mod builder;
mod snapshot;
pub use snapshot::{Replay, ReplayError, Snapshot};
mod layers;
pub use builder::{Builder, Keep};
mod solved;
pub use layers::{Axis, Motion, Selection};
pub use solved::SolvedRule;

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
    WholePuzzle,
    FixedLayer {
        layer: usize,
    },
    NoStop,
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

/// A layer axis in its current world frame.
pub struct LayerAxisView {
    pub normal: V,
    pub pivot: V,
    pub distances: Vec<f64>,
}

/// Requested regions before resolving rigid connections, stops or collisions.
/// Distances are measured from the pivot along the current world axis.
#[derive(Clone, Debug)]
pub struct Grip {
    pub axis: V,
    pub pivot: V,
    pub bands: Vec<(f64, f64)>,
    pub motion: Motion,
}

/// A selected path in world coordinates, including any coupled layers.
#[derive(Debug)]
pub struct TurnPlan {
    pub axis: V,
    pub pivot: V,
    pub angle: f64,
    pub moving: Vec<usize>,
    pub layers: Vec<usize>,
    pub follow: bool,
    relative: Option<(usize, Vec<usize>)>,
}

#[derive(Debug)]
pub struct TurnTrace {
    pub plan: TurnPlan,
    pub contact: Option<Block>,
    pub stop: Option<(String, f64)>,
}

impl Pose {
    const HOME: Self = Self {
        rotation: DQuat::IDENTITY,
        offset: V::ZERO,
    };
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
    goal: solved::Goal,
    rules: Option<Arc<layers::Rules>>,
    phases: Vec<Vec<f64>>,
    winding: Vec<Vec<f64>>,
    frame: Pose,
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
        let mut puzzle = Self::base(parts)?;
        puzzle.moves = Arc::new(moves);
        Ok(puzzle)
    }

    fn base(parts: Vec<Part>) -> Result<Self, &'static str> {
        if parts.is_empty() {
            return Err("empty assembly");
        }
        for part in &parts {
            if part.logical.is_empty() || part.collision.is_empty() {
                return Err("empty part");
            }
            for s in part.logical.iter().chain(&part.collision) {
                if s.0.is_empty()
                    || (!s.1 && matches!(s.0.len(), 2 | 3))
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
            poses: vec![Pose::HOME; parts.len()],
            parts: parts.into(),
            unmarked: BTreeMap::new(),
            goal: solved::Goal::default(),
            moves: Arc::default(),
            rules: None,
            phases: Vec::new(),
            winding: Vec::new(),
            frame: Pose::HOME,
        })
    }

    /// A plain center may spin about its home axis without changing its identity.
    pub fn with_unmarked_center(mut self, part: usize, axis: V) -> Result<Self, &'static str> {
        if part >= self.parts.len() {
            return Err("unknown part");
        }
        match self.goal.rule {
            SolvedRule::Strict => (),
            SolvedRule::Rigid => {
                if !self.unmarked.contains_key(&part) && self.unmarked.len() + 1 == self.parts.len()
                {
                    return Err("rigid goal requires a marked reference part");
                }
            }
            _ => return Err("unmarked centers apply only to pose goals"),
        }
        self.unmarked
            .insert(part, axis.try_normalize().ok_or("invalid center axis")?);
        Ok(self)
    }

    /// Host import of a snapshot for puzzles with a common origin.
    pub fn with_rotations(mut self, rotations: &[DQuat]) -> Result<Self, &'static str> {
        if self.rules.is_some() {
            return Err("layered snapshots require axis frame and stop angles");
        }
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

    /// Rotation of the layer axes relative to the initial puzzle frame.
    pub fn frame_rotation(&self) -> DQuat {
        self.frame.rotation
    }

    /// Current frame pose for host export.
    pub fn frame_pose(&self) -> (DQuat, V) {
        (self.frame.rotation, self.frame.offset)
    }

    /// Current part pose for host export.
    pub fn part_poses(&self) -> Vec<(DQuat, V)> {
        self.poses
            .iter()
            .map(|pose| (pose.rotation, pose.offset))
            .collect()
    }

    /// Unconditional control vocabulary. Even a blocked grip has a drawing.
    pub fn grips(&self) -> BTreeMap<String, Grip> {
        if let Some(rules) = &self.rules {
            return rules
                .moves
                .iter()
                .map(|(name, selection)| {
                    let axis = &rules.axes[selection.axis];
                    let cuts = &axis.distances;
                    let bands = selection
                        .layers
                        .iter()
                        .map(|&i| {
                            let lo = if i == 0 {
                                f64::NEG_INFINITY
                            } else {
                                cuts[i - 1]
                            };
                            let hi = cuts.get(i).copied().unwrap_or(f64::INFINITY);
                            (lo, hi)
                        })
                        .collect();
                    (
                        name.clone(),
                        Grip {
                            axis: self.frame.rotation * axis.normal,
                            pivot: self.frame.apply(axis.pivot),
                            bands,
                            motion: selection.motion,
                        },
                    )
                })
                .collect();
        }
        self.moves
            .iter()
            .map(|(name, t)| {
                (
                    name.clone(),
                    Grip {
                        axis: t.axis,
                        pivot: t.pivot,
                        bands: vec![(t.min, t.max)],
                        motion: Motion::Exact(t.angle),
                    },
                )
            })
            .collect()
    }

    /// Current world placement of each layered axis for geometric picking.
    pub fn layer_axes(&self) -> Vec<LayerAxisView> {
        let Some(rules) = &self.rules else {
            return Vec::new();
        };
        rules
            .axes
            .iter()
            .map(|axis| LayerAxisView {
                normal: self.frame.rotation * axis.normal,
                pivot: self.frame.apply(axis.pivot),
                distances: axis.distances.clone(),
            })
            .collect()
    }

    /// Restore the initial mechanical state. A custom goal may be unsatisfied there.
    pub fn solved(&self) -> Self {
        let mut result = self.clone();
        result.poses.fill(Pose::HOME);
        result.frame = Pose::HOME;
        for axis in &mut result.phases {
            axis.fill(0.);
        }
        for axis in &mut result.winding {
            axis.fill(0.);
        }
        result
    }

    /// Check exact mechanical reset separately from the puzzle's visual goal.
    /// Includes unmarked parts, the moving axis frame and every stop angle.
    pub fn is_home(&self) -> bool {
        self.poses
            .iter()
            .chain([&self.frame])
            .all(|p| p.offset.length() < EPS && p.rotation.xyz().length() < EPS)
            && self
                .phases
                .iter()
                .flatten()
                .all(|a| a.abs() < EPS || (a - std::f64::consts::TAU).abs() < EPS)
            && self.winding.iter().flatten().all(|a| {
                (a - (a / std::f64::consts::TAU).round() * std::f64::consts::TAU).abs() < EPS
            })
    }

    /// Inspect a move without changing any pose. The earliest contact is
    /// measured along the requested direction, even for negative angles.
    pub fn preview(&self, name: &str) -> Result<Vec<usize>, Block> {
        Ok(self.plan(name)?.moving)
    }

    /// Number of rigid parts, including hidden and compound parts.
    pub fn part_count(&self) -> usize {
        self.parts.len()
    }

    /// Home-frame part geometry for host export.
    pub fn parts_data(&self) -> &[Part] {
        &self.parts
    }

    /// Layered axes (when the assembly uses puzzle-defined layers).
    pub fn rules_axes(&self) -> Option<&[layers::Axis]> {
        self.rules.as_ref().map(|rules| rules.axes.as_slice())
    }

    /// Named layered selections (axis index, layers, motion).
    pub fn rules_moves(&self) -> Option<&BTreeMap<String, layers::Selection>> {
        self.rules.as_ref().map(|rules| &rules.moves)
    }

    /// Named strict moves when the assembly has no layered rules.
    pub fn strict_moves(&self) -> Option<&BTreeMap<String, LayerTurn>> {
        self.rules.is_none().then_some(&*self.moves)
    }

    /// Current layer phases and winding for host export.
    pub fn phases_winding(&self) -> (&[Vec<f64>], &[Vec<f64>]) {
        (&self.phases, &self.winding)
    }

    /// Solved rule name for host export.
    pub fn solved_rule_name(&self) -> &'static str {
        match self.goal.rule {
            solved::SolvedRule::Strict => "strict",
            solved::SolvedRule::Rigid => "rigid",
            solved::SolvedRule::ColorDirections => "color_directions",
            solved::SolvedRule::ColorAxes => "color_axes",
            solved::SolvedRule::PlaneCount(_) => "plane_count",
            solved::SolvedRule::DirectionsOrPlaneCount(_) => "directions_or_plane_count",
            solved::SolvedRule::MonochromePlanes => "monochrome_planes",
            solved::SolvedRule::DistinctColors => "distinct_colors",
            solved::SolvedRule::Pattern => "pattern",
            solved::SolvedRule::ColorPattern => "color_pattern",
            solved::SolvedRule::SavedPatterns => "saved_patterns",
            solved::SolvedRule::AdjoiningSameColors => "adjoining_same_colors",
            solved::SolvedRule::RowsColsDistinct => "rows_cols_distinct",
            solved::SolvedRule::RowsColsDiagDistinct => "rows_cols_diag_distinct",
            solved::SolvedRule::Never => "never",
        }
    }

    /// Host-side identities remain stable across poses, even for compound parts.
    pub fn surfaces(&self) -> impl Iterator<Item = (usize, usize, Solid)> + '_ {
        self.parts
            .iter()
            .zip(&self.poses)
            .enumerate()
            .flat_map(|(part, (p, pose))| {
                p.surface
                    .iter()
                    .enumerate()
                    .map(move |(sub, s)| (part, sub, pose.transform(s)))
            })
    }

    /// Resolve layer membership for picking, without testing the sweep.
    pub fn select_turn(&self, name: &str) -> Result<TurnPlan, Block> {
        match &self.rules {
            Some(rules) => self.select(rules, name),
            None => self.strict(self.moves.get(name).ok_or(Block::UnknownTurn)?),
        }
    }

    /// Only fully traversable moves can be committed by the session.
    pub fn plan(&self, name: &str) -> Result<TurnPlan, Block> {
        let plan = self.select_turn(name)?;
        self.check_path(&plan)?;
        Ok(plan)
    }

    /// For interactive motion, retain the selected parts even when the path
    /// ends in contact. The optional stop is a replayable prefix on this
    /// same path, including a stop exactly at the onset of penetration.
    pub fn trace(&self, name: &str) -> Result<TurnTrace, Block> {
        let plan = self.select_turn(name)?;
        let contact = self.check_path(&plan).err();
        let mut stop = None;
        if let Some(Block::Contact { angle, .. }) = contact
            && angle.abs() > EPS
        {
            // Filter the catalog before recomputing any layer membership.
            let strict = self.moves.iter().filter_map(|(key, t)| {
                (t.axis == plan.axis
                    && t.pivot == plan.pivot
                    && t.angle.signum() == plan.angle.signum()
                    && t.angle.abs() <= angle.abs() + EPS)
                    .then_some(key)
            });
            let layered = self.rules.iter().flat_map(|rules| {
                rules.moves.iter().filter_map(|(key, selection)| {
                    (selection.axis == rules.moves[name].axis).then_some(key)
                })
            });
            let mut best = 0.;
            for key in strict.chain(layered) {
                if key == name {
                    continue;
                }
                let Ok(candidate) = self.select_turn(key) else {
                    continue;
                };
                let distance = candidate.angle * plan.angle.signum();
                if distance > best
                    && distance <= angle.abs() + EPS
                    && candidate.axis == plan.axis
                    && candidate.pivot == plan.pivot
                    && candidate.moving == plan.moving
                    && candidate.relative == plan.relative
                    && candidate.follow == plan.follow
                    && (distance < angle.abs() - EPS || self.check_path(&candidate).is_ok())
                {
                    best = distance;
                    stop = Some((key.clone(), candidate.angle));
                }
            }
        }
        Ok(TurnTrace {
            plan,
            contact,
            stop,
        })
    }

    fn strict(&self, t: &LayerTurn) -> Result<TurnPlan, Block> {
        let mut moving = Vec::new();

        for (i, part) in self.parts.iter().enumerate() {
            let mut inside = false;
            let mut outside = false;
            for s in &part.logical {
                let (lo, hi) =
                    layers::projection(std::slice::from_ref(s), self.poses[i], t.axis, t.pivot);
                inside |= hi > t.min + EPS && lo < t.max - EPS;
                outside |= lo < t.min - EPS || hi > t.max + EPS;
            }
            if inside && outside {
                return Err(Block::Straddles { part: i });
            }
            if inside {
                moving.push(i);
            }
        }
        if moving.is_empty() {
            return Err(Block::EmptyLayer);
        }
        Ok(TurnPlan {
            axis: t.axis,
            pivot: t.pivot,
            angle: t.angle,
            moving,
            layers: Vec::new(),
            follow: false,
            relative: None,
        })
    }

    fn check_path(&self, t: &TurnPlan) -> Result<(), Block> {
        let fixed: Vec<_> = (0..self.parts.len())
            .filter(|i| t.moving.binary_search(i).is_err())
            .collect();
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
        for &i in &t.moving {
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
            None => Ok(()),
        }
    }
}

impl Puzzle for Assembly {
    type Action = String;
    type Observation = Vec<Solid>;
    fn observe(&self) -> Vec<Solid> {
        self.surfaces().map(|(_, _, solid)| solid).collect()
    }
    fn is_solved(&self) -> bool {
        self.check_goal()
    }
    fn attempt(&self, action: &String) -> Option<Self> {
        let t = self.plan(action).ok()?;
        let q = DQuat::from_axis_angle(t.axis, t.angle);
        let mut next = self.clone();
        if t.follow {
            next.frame.rotate(q, t.pivot);
        }
        if let Some((axis, relative)) = t.relative {
            // When the frame moves, stationary layers turn backwards in it.
            let delta = if t.follow { -t.angle } else { t.angle };
            for i in relative {
                let phase = &mut next.phases[axis][i];
                *phase = (*phase + delta).rem_euclid(std::f64::consts::TAU);
                next.winding[axis][i] += delta;
            }
        }
        for i in t.moving {
            next.poses[i].rotate(q, t.pivot);
        }
        Some(next)
    }
}
