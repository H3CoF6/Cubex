//! Stateful construction of convex pieces. The construction mask is independent
//! of the physical assembly, so hiding stock never changes the layer boundaries.
use super::{Axis, Motion, Part, Pose, Solid, V, layers};
use glam::DQuat;
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Keep {
    #[default]
    Both,
    Negative,
    Positive,
}

struct Piece {
    solid: Solid,
    visible: bool,
}

struct Turn {
    axis: usize,
    selected: Vec<bool>,
    angle: f64,
    follow: bool,
}

/// Geometry and axes are in the same world coordinates during construction.
/// The finished geometry becomes the home pose for play.
#[derive(Default)]
pub struct Builder {
    pieces: Vec<Piece>,
    axes: Vec<Axis>,
    phases: Vec<Vec<f64>>,
    history: Vec<Turn>,
}

type Result<T = ()> = std::result::Result<T, &'static str>;

fn unit(v: V) -> Result<V> {
    v.try_normalize()
        .filter(|n| n.is_normalized())
        .ok_or("invalid construction normal")
}

fn span(axis: &Axis, piece: &Piece) -> RangeInclusive<usize> {
    let (lo, hi) = layers::projection(
        std::slice::from_ref(&piece.solid),
        Pose::HOME,
        axis.normal,
        axis.pivot,
    );
    axis.span(lo, hi)
}

impl Builder {
    pub fn new(mut axes: Vec<Axis>) -> Result<Self> {
        for axis in &mut axes {
            // A follow_part index names a piece after cutting.
            axis.validate(usize::MAX)?;
        }
        Ok(Self {
            phases: axes.iter().map(|a| vec![0.; a.stops.len()]).collect(),
            axes,
            ..Self::default()
        })
    }

    pub fn add(&mut self, solid: Solid) -> Result {
        if matches!(solid.0.len(), 0 | 2 | 3)
            || solid.0.iter().any(|f| {
                f.vertices.len() < 3
                    || !f.normal.is_normalized()
                    || f.vertices.iter().any(|v| !v.is_finite())
            })
        {
            return Err("invalid construction solid");
        }
        self.pieces.push(Piece {
            solid,
            visible: true,
        });
        Ok(())
    }

    pub fn visible(&self) -> impl Iterator<Item = &Solid> {
        self.pieces.iter().filter(|p| p.visible).map(|p| &p.solid)
    }

    pub fn set_visible(&mut self, visible: bool) {
        for p in &mut self.pieces {
            p.visible = visible;
        }
    }

    pub fn invert_visibility(&mut self) {
        for p in &mut self.pieces {
            p.visible = !p.visible;
        }
    }

    /// Only visible pieces can be hidden or removed by a spatial predicate.
    pub fn hide_where(&mut self, mut test: impl FnMut(&Solid) -> bool) {
        for p in &mut self.pieces {
            if p.visible && test(&p.solid) {
                p.visible = false;
            }
        }
    }

    pub fn remove_where(&mut self, mut test: impl FnMut(&Solid) -> bool) {
        self.pieces.retain(|p| !p.visible || !test(&p.solid));
    }

    pub fn remove_bare(&mut self) {
        self.remove_where(|s| s.0.iter().all(|f| f.sticker.is_none()));
    }

    pub fn hide_negative(&mut self, point: V, normal: V) -> Result {
        let n = unit(normal)?;
        if !point.is_finite() {
            return Err("invalid construction point");
        }
        self.hide_where(|s| {
            s.0.iter()
                .flat_map(|f| &f.vertices)
                .all(|&v| (v - point).dot(n) <= super::EPS)
        });
        Ok(())
    }

    /// A range requires full containment. A layer mask may instead hide a
    /// straddling piece if any of its layers match.
    pub fn hide_layers(&mut self, axis: usize, layers: &[usize], any: bool) -> Result {
        let axis = self.axes.get(axis).ok_or("unknown construction axis")?;
        let selected = mask(axis, layers)?;
        for p in &mut self.pieces {
            let hits = &selected[span(axis, p)];
            if if any {
                hits.contains(&true)
            } else {
                !hits.contains(&false)
            } {
                p.visible = false;
            }
        }
        Ok(())
    }

    pub fn cut(&mut self, point: V, normal: V, keep: Keep, stickers: [Option<usize>; 2]) -> Result {
        self.cut_with_rims(point, normal, keep, stickers, [false; 2])
    }

    pub fn cut_with_rims(
        &mut self,
        point: V,
        normal: V,
        keep: Keep,
        stickers: [Option<usize>; 2],
        hide_rim: [bool; 2],
    ) -> Result {
        let n = unit(normal)?;
        if !point.is_finite() {
            return Err("invalid cut plane");
        }
        let mut result = Vec::with_capacity(self.pieces.len());
        for p in self.pieces.drain(..) {
            if !p.visible {
                result.push(p);
                continue;
            }
            let halves = p.solid.split(point, n);
            let split = halves.len() == 2;
            for (side, mut solid) in halves.into_iter().enumerate() {
                let positive = if split {
                    if solid.0.len() > 1 {
                        solid.0.last_mut().unwrap().sticker = stickers[side];
                    }
                    if hide_rim[side] {
                        for face in &mut solid.0 {
                            let vs = &face.vertices;
                            for (i, (&a, &b)) in
                                vs.iter().zip(vs.iter().cycle().skip(1)).enumerate()
                            {
                                if (a - point).dot(n).abs() <= 1e-9
                                    && (b - point).dot(n).abs() <= 1e-9
                                    && !face.hidden_edges.contains(&i)
                                {
                                    face.hidden_edges.push(i);
                                }
                            }
                        }
                    }
                    side == 1
                } else {
                    (solid.center() - point).dot(n) > 0.
                };
                if keep == Keep::Both || (keep == Keep::Positive) == positive {
                    result.push(Piece {
                        solid,
                        visible: true,
                    });
                }
            }
        }
        self.pieces = result;
        Ok(())
    }

    pub fn cut_axis(
        &mut self,
        axis: usize,
        plane: usize,
        keep: Keep,
        stickers: [Option<usize>; 2],
    ) -> Result {
        self.cut_axis_with_rims(axis, plane, keep, stickers, [false; 2])
    }

    pub fn cut_axis_with_rims(
        &mut self,
        axis: usize,
        plane: usize,
        keep: Keep,
        stickers: [Option<usize>; 2],
        hide_rim: [bool; 2],
    ) -> Result {
        let a = self.axes.get(axis).ok_or("unknown construction axis")?;
        let d = *a.distances.get(plane).ok_or("unknown construction plane")?;
        self.cut_with_rims(a.pivot + d * a.normal, a.normal, keep, stickers, hide_rim)
    }

    pub fn split_by_axes(&mut self) -> Result {
        for i in 0..self.axes.len() {
            for j in 0..self.axes[i].distances.len() {
                self.cut_axis(i, j, Keep::Both, [None; 2])?;
            }
        }
        Ok(())
    }

    /// A construction turn does not sweep for collisions against unfinished stock.
    pub fn turn(&mut self, axis: usize, layers: &[usize], angle: f64) -> Result {
        self.turn_inner(axis, layers, angle, false)
    }

    /// Snap a macro turn to the closest shared stop. Fixed selections and
    /// zero turns leave the undo stack unchanged.
    pub fn turn_nearest(&mut self, axis: usize, layers: &[usize], angle: f64) -> Result {
        self.turn_inner(axis, layers, angle, true)
    }

    fn turn_inner(&mut self, axis: usize, layers: &[usize], angle: f64, snap: bool) -> Result {
        let a = self.axes.get(axis).ok_or("unknown construction axis")?;
        if !angle.is_finite() || (!snap && angle == 0.) {
            return Err("invalid construction angle");
        }
        let mut selected = mask(a, layers)?;
        let spans: Vec<_> = self.pieces.iter().map(|p| span(a, p)).collect();
        a.expand(&spans, &mut selected);
        if selected
            .iter()
            .zip(&a.stops)
            .any(|(&yes, stops)| yes && stops.is_empty())
        {
            return if snap {
                Ok(())
            } else {
                Err("fixed construction layer")
            };
        }
        let follow = a.follow_layer.is_some_and(|i| selected[i])
            || a.follow_part
                .is_some_and(|i| spans.get(i).is_some_and(|s| selected[*s.start()]));
        let relative: Vec<_> = (0..selected.len())
            .filter(|&i| selected[i] != follow)
            .collect();
        let sign = if follow { -1. } else { 1. };
        let phase = &self.phases[axis];
        let valid = |delta| {
            a.angle(&Motion::Exact(delta), &relative, phase, sign)
                .is_ok()
        };
        let angle = if snap {
            use std::f64::consts::TAU;
            let Some(&first) = relative.first() else {
                return Ok(());
            };
            let closest = a.stops[first]
                .iter()
                .flat_map(|stop| {
                    let delta = (stop - phase[first]).rem_euclid(TAU);
                    [delta - TAU, delta, delta + TAU]
                })
                .filter(|&d| d.abs() <= TAU + 1e-8 && valid(d * sign))
                .min_by(|a, b| {
                    (a - angle * sign)
                        .abs()
                        .total_cmp(&(b - angle * sign).abs())
                        .then_with(|| a.total_cmp(b))
                })
                .unwrap_or(0.);
            if closest.abs() < 1e-4 {
                return Ok(());
            }
            closest * sign
        } else if valid(angle) {
            angle
        } else {
            return Err("construction turn outside stops");
        };
        let turn = Turn {
            axis,
            selected,
            angle,
            follow,
        };
        self.apply(&turn, angle);
        self.history.push(turn);
        Ok(())
    }

    pub fn undo_depth(&self) -> usize {
        self.history.len()
    }

    /// Replay the inverse layer selection on today's pieces. Any cuts, cap
    /// colors, deletions and visibility changes made since the turn survive.
    pub fn undo(&mut self, count: usize) -> Result {
        if count > self.history.len() {
            return Err("too many construction undos");
        }
        for _ in 0..count {
            let t = self.history.pop().unwrap();
            self.apply(&t, -t.angle);
        }
        Ok(())
    }

    fn apply(&mut self, turn: &Turn, angle: f64) {
        let a = &self.axes[turn.axis];
        let mut transform = Pose::HOME;
        transform.rotate(DQuat::from_axis_angle(a.normal, angle), a.pivot);
        for p in &mut self.pieces {
            if turn.selected[span(a, p)].contains(&true) {
                p.solid = transform.transform(&p.solid);
            }
        }
        for (&selected, phase) in turn.selected.iter().zip(&mut self.phases[turn.axis]) {
            if selected != turn.follow {
                *phase += if turn.follow { -angle } else { angle };
            }
        }
        if turn.follow {
            self.transform_axes(transform);
        }
    }

    fn transform_axes(&mut self, t: Pose) {
        for a in &mut self.axes {
            a.normal = t.rotation * a.normal;
            a.pivot = t.apply(a.pivot);
        }
    }

    /// Move the stock and the entire axis frame together.
    pub fn transform(&mut self, rotation: DQuat, offset: V) -> Result {
        if !rotation.is_normalized() || !offset.is_finite() {
            return Err("invalid construction transform");
        }
        let t = Pose {
            rotation: rotation.normalize(),
            offset,
        };
        for p in &mut self.pieces {
            p.solid = t.transform(&p.solid);
        }
        self.transform_axes(t);
        Ok(())
    }

    pub fn finish(mut self) -> Result<(Vec<Part>, Vec<Axis>)> {
        if self.pieces.is_empty() {
            return Err("empty construction");
        }
        for (axis, phases) in self.axes.iter_mut().zip(self.phases) {
            for (row, phase) in axis.stops.iter_mut().zip(phases) {
                for stop in row {
                    *stop -= phase;
                }
            }
            axis.validate(self.pieces.len())?;
        }
        let parts = self
            .pieces
            .into_iter()
            .map(|p| Part {
                logical: vec![p.solid.clone()],
                collision: vec![p.solid.clone()],
                surface: if p.visible { vec![p.solid] } else { vec![] },
            })
            .collect();
        Ok((parts, self.axes))
    }
}

fn mask(axis: &Axis, layers: &[usize]) -> Result<Vec<bool>> {
    let mut selected = vec![false; axis.stops.len()];
    if layers.is_empty() {
        return Err("empty construction selection");
    }
    for &i in layers {
        *selected.get_mut(i).ok_or("unknown construction layer")? = true;
    }
    Ok(selected)
}
