//! Layer numbers run from negative to positive along the axis.
use super::{Assembly, Block, EPS, Pose, TurnPlan};
use glam::DVec3 as V;
use std::{collections::BTreeMap, f64::consts::TAU};

const ANGLE_EPS: f64 = 1e-8;

/// Stop angles are absolute radians in the moving frame. An empty list locks a layer.
pub struct Axis {
    pub normal: V,
    pub pivot: V,
    pub distances: Vec<f64>,
    pub stops: Vec<Vec<f64>>,
    pub connected: Vec<Vec<usize>>,
    pub follow_layer: Option<usize>,
    pub follow_part: Option<usize>,
    /// Cumulative turn limits per layer in radians. Empty means unrestricted.
    pub limits: Vec<Option<(f64, f64)>>,
}

#[derive(Clone, Copy, Debug)]
pub enum Motion {
    Exact(f64),
    /// Signed number of common stops to traverse, within one revolution.
    Steps(i32),
}

pub struct Selection {
    pub axis: usize,
    pub layers: Vec<usize>,
    pub motion: Motion,
}

pub(super) struct Rules {
    pub axes: Vec<Axis>,
    pub moves: BTreeMap<String, Selection>,
}

fn near_zero(a: f64) -> bool {
    (a - (a / TAU).round() * TAU).abs() < ANGLE_EPS
}

impl Axis {
    pub(super) fn validate(&mut self, parts: usize) -> Result<(), &'static str> {
        self.normal = self.normal.try_normalize().ok_or("invalid axis")?;
        let n = self.stops.len();
        if !self.pivot.is_finite()
            || self.distances.is_empty()
            || self.distances.iter().any(|d| !d.is_finite())
            || self.distances.windows(2).any(|d| d[1] - d[0] <= 2. * EPS)
            || n != self.distances.len() + 1
            || self.follow_layer.is_some_and(|i| i >= n)
            || self.follow_part.is_some_and(|i| i >= parts)
            || self
                .connected
                .iter()
                .any(|g| g.len() < 2 || g.iter().any(|&i| i >= n))
            || (!self.limits.is_empty() && self.limits.len() != n)
            || self
                .limits
                .iter()
                .flatten()
                .any(|(lo, hi)| !lo.is_finite() || !hi.is_finite() || lo > hi)
        {
            return Err("invalid layered axis");
        }
        for stops in &mut self.stops {
            if stops.is_empty() {
                continue;
            }
            if stops.iter().any(|a| !a.is_finite()) || !stops.iter().any(|&a| near_zero(a)) {
                return Err("stop angles must include the home position");
            }
            for a in stops.iter_mut() {
                *a = if near_zero(*a) { 0. } else { a.rem_euclid(TAU) };
            }
            stops.sort_by(f64::total_cmp);
            stops.dedup_by(|a, b| (*a - *b).abs() < ANGLE_EPS);
        }
        Ok(())
    }

    pub(super) fn accepts_phases(&self, phases: &[f64]) -> bool {
        phases.len() == self.stops.len()
            && phases.iter().zip(&self.stops).all(|(&angle, stops)| {
                (0.0..=TAU).contains(&angle)
                    && if stops.is_empty() {
                        near_zero(angle)
                    } else {
                        stops.iter().any(|&s| near_zero(angle - s))
                    }
            })
    }

    pub(super) fn span(&self, lo: f64, hi: f64) -> std::ops::RangeInclusive<usize> {
        let start = self.distances.partition_point(|d| *d <= lo + EPS);
        let end = self.distances.partition_point(|d| *d < hi - EPS);
        start..=end.max(start)
    }

    pub(super) fn expand(&self, spans: &[std::ops::RangeInclusive<usize>], selected: &mut [bool]) {
        loop {
            let mut changed = false;
            for span in spans {
                let slice = &mut selected[span.clone()];
                if slice.contains(&true) && slice.contains(&false) {
                    slice.fill(true);
                    changed = true;
                }
            }
            for group in &self.connected {
                if group.iter().any(|&i| selected[i]) {
                    for &i in group {
                        changed |= !selected[i];
                        selected[i] = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    pub(super) fn angle(
        &self,
        motion: &Motion,
        relative: &[usize],
        phase: &[f64],
        winding: Option<&[f64]>,
        sign: f64,
    ) -> Result<f64, Block> {
        // A locked layer selected directly is rejected above. When it is only
        // carried by a following frame it still rotates relative to that frame
        // in pCubes, where its base turning angles remain available.
        let valid = |delta: f64| {
            relative.iter().all(|&i| {
                let within_limits = match (winding, self.limits.get(i)) {
                    (Some(w), Some(Some((lo, hi)))) => {
                        let next = w[i] + sign * delta;
                        next >= *lo - 1e-7 && next <= *hi + 1e-7
                    }
                    _ => true,
                };
                within_limits
                    && (self.stops[i].is_empty()
                        || self.stops[i]
                            .iter()
                            .any(|&stop| near_zero(phase[i] + sign * delta - stop)))
            })
        };
        match motion {
            Motion::Exact(a) => valid(*a).then_some(*a).ok_or(Block::NoStop),
            Motion::Steps(steps) => {
                let dir = steps.signum() as f64;
                let Some(&first) = relative.iter().find(|&&i| !self.stops[i].is_empty()) else {
                    return Err(Block::NoStop);
                };
                let mut candidates: Vec<_> = self.stops[first]
                    .iter()
                    .map(|&a| ((a - phase[first]) * dir * sign).rem_euclid(TAU))
                    .filter(|&a| !near_zero(a) && valid(a * dir))
                    .collect();
                candidates.sort_by(f64::total_cmp);
                candidates
                    .get(steps.unsigned_abs() as usize - 1)
                    .map(|a| a * dir)
                    .ok_or(Block::NoStop)
            }
        }
    }
}

impl Assembly {
    pub fn layered(
        parts: Vec<super::Part>,
        mut axes: Vec<Axis>,
        moves: BTreeMap<String, Selection>,
    ) -> Result<Self, &'static str> {
        if moves.is_empty() {
            return Err("missing layer moves");
        }
        for axis in &mut axes {
            axis.validate(parts.len())?;
        }
        for (name, selection) in &moves {
            let axis = axes.get(selection.axis).ok_or("unknown axis")?;
            if name.trim().is_empty()
                || selection.layers.is_empty()
                || selection.layers.iter().any(|&i| i >= axis.stops.len())
                || matches!(selection.motion, Motion::Steps(0))
                || matches!(selection.motion, Motion::Exact(a) if !a.is_finite() || a.abs()<ANGLE_EPS || a.abs()>=TAU)
            {
                return Err("invalid layer selection");
            }
        }
        let mut result = Self::base(parts)?;
        result.phases = axes.iter().map(|a| vec![0.; a.stops.len()]).collect();
        result.winding = axes.iter().map(|a| vec![0.; a.stops.len()]).collect();
        result.rules = Some(std::sync::Arc::new(Rules { axes, moves }));
        Ok(result)
    }

    pub(super) fn select(&self, rules: &Rules, name: &str) -> Result<TurnPlan, Block> {
        let selection = rules.moves.get(name).ok_or(Block::UnknownTurn)?;
        let axis = &rules.axes[selection.axis];
        let normal = self.frame.rotation * axis.normal;
        let pivot = self.frame.apply(axis.pivot);
        let mut selected = vec![false; axis.stops.len()];
        for &i in &selection.layers {
            selected[i] = true;
        }

        // Recompute spans in the current pose. A rigid part couples all cuts
        // between its extremes, including gaps between its logical components.
        let spans: Vec<_> = self
            .parts
            .iter()
            .zip(&self.poses)
            .map(|(p, pose)| {
                let (lo, hi) = projection(&p.logical, *pose, normal, pivot);
                axis.span(lo, hi)
            })
            .collect();
        axis.expand(&spans, &mut selected);
        let layers: Vec<_> = (0..selected.len()).filter(|&i| selected[i]).collect();
        for &i in &layers {
            if axis.stops[i].is_empty() {
                return Err(Block::FixedLayer { layer: i });
            }
        }
        if layers.len() == selected.len() {
            return Err(Block::WholePuzzle);
        }
        let moving: Vec<_> = spans
            .iter()
            .enumerate()
            .filter_map(|(i, s)| selected[*s.start()].then_some(i))
            .collect();
        if moving.is_empty() {
            return Err(Block::EmptyLayer);
        }
        let follow = axis.follow_layer.is_some_and(|i| selected[i])
            || axis.follow_part.is_some_and(|i| moving.contains(&i));
        let relative: Vec<_> = (0..selected.len())
            .filter(|&i| selected[i] != follow)
            .collect();
        let sign = if follow { -1. } else { 1. };
        let angle = axis.angle(
            &selection.motion,
            &relative,
            &self.phases[selection.axis],
            Some(&self.winding[selection.axis]),
            sign,
        )?;
        Ok(TurnPlan {
            axis: normal,
            pivot,
            angle,
            moving,
            layers,
            follow,
            relative: Some((selection.axis, relative)),
        })
    }
}

pub(super) fn projection(
    solids: &[crate::geometry::Solid],
    pose: Pose,
    axis: V,
    pivot: V,
) -> (f64, f64) {
    solids
        .iter()
        .flat_map(|s| &s.0)
        .flat_map(|f| &f.vertices)
        .map(|&v| (pose.apply(v) - pivot).dot(axis))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| {
            (lo.min(d), hi.max(d))
        })
}
