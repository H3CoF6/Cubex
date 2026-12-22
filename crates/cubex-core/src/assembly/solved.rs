//! Solved checks use only home geometry and current poses. No move history or
//! solution sequence is needed. A session shares the sticker table across turns.
use super::{Assembly, EPS, Pose, V};
use std::collections::BTreeMap;
use std::sync::Arc;

// pCubes TVector.IsNear and TPlane.IsNear use different tolerances.
const NEAR: f64 = 1e-4;
const PLANE_DISTANCE: f64 = 4e-7;

fn near(a: V, b: V) -> bool {
    (a - b).abs().element_sum() < NEAR
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolvedRule {
    /// Each marked part must return to its exact home pose.
    #[default]
    Strict,
    /// As above, allowing a common rigid motion of the whole puzzle.
    Rigid,
    ColorDirections,
    ColorAxes,
    PlaneCount(usize),
    DirectionsOrPlaneCount(usize),
    MonochromePlanes,
    DistinctColors,
    /// Home sticker centers, normals and colors in the moving frame.
    Pattern,
    /// As for Pattern, allowing one global permutation of colors.
    ColorPattern,
    /// Matches any state recorded by SaveSolvedState during construction.
    SavedPatterns,
    /// Colored faces of different parts that share an edge must match.
    AdjoiningSameColors,
    /// Sudoku cube: equal colors cannot share a row or column on a face plane.
    RowsColsDistinct,
    /// Sudoku cube: also rejects equal colors on face diagonals.
    RowsColsDiagDistinct,
    /// pCubes CheckSavedStates with no saved state never matches.
    Never,
}

#[derive(Clone, Copy)]
struct Sticker {
    part: usize,
    center: V,
    normal: V,
    color: usize,
}

impl Sticker {
    fn moved(self, pose: Pose) -> Self {
        Self {
            center: pose.apply(self.center),
            normal: pose.rotation * self.normal,
            ..self
        }
    }

    fn same_plane(self, other: Self) -> bool {
        near(self.normal, other.normal)
            && (self.normal.dot(self.center) - other.normal.dot(other.center)).abs()
                < PLANE_DISTANCE
    }

    fn same_slot(self, other: Self) -> bool {
        near(self.center, other.center) && near(self.normal, other.normal)
    }
}

#[derive(Clone)]
struct SavedPattern {
    stickers: Arc<[Sticker]>,
    overlapping: bool,
}

#[derive(Default, Clone)]
pub(super) struct Goal {
    pub(super) rule: SolvedRule,
    stickers: Arc<[Sticker]>,
    overlapping: bool,
    saved: Vec<SavedPattern>,
}

impl Assembly {
    /// Select a goal relative to the original geometry, even on a scrambled puzzle.
    pub fn with_solved_rule(mut self, rule: SolvedRule) -> Result<Self, &'static str> {
        use SolvedRule::*;
        if matches!(rule, Strict | Rigid) {
            if rule == Rigid && self.unmarked.len() == self.parts.len() {
                return Err("rigid goal requires a marked reference part");
            }
            self.goal = Goal {
                rule,
                ..Goal::default()
            };
            return Ok(self);
        }
        if !self.unmarked.is_empty() {
            return Err("unmarked centers apply only to pose goals");
        }
        let mut stickers = Vec::new();
        for (part, body) in self.parts.iter().enumerate() {
            for face in body.surface.iter().flat_map(|s| &s.0) {
                if !face.hidden_edges.is_empty()
                    && !matches!(
                        rule,
                        DistinctColors
                            | Pattern
                            | ColorPattern
                            | SavedPatterns
                            | AdjoiningSameColors
                            | RowsColsDistinct
                            | RowsColsDiagDistinct
                    )
                {
                    continue;
                }
                let Some(color) = face.sticker else { continue };
                let center = face.vertices.iter().copied().sum::<V>() / face.vertices.len() as f64;
                if face.vertices.len() < 3 || !center.is_finite() || !face.normal.is_normalized() {
                    return Err("invalid sticker geometry");
                }
                stickers.push(Sticker {
                    part,
                    center,
                    normal: face.normal,
                    color,
                });
            }
        }
        if stickers.is_empty() {
            return Err("surface goal requires stickers");
        }
        if let PlaneCount(n) | DirectionsOrPlaneCount(n) = rule
            && !(1..=stickers.len()).contains(&n)
        {
            return Err("invalid plane count");
        }
        let mut overlapping = false;
        if matches!(rule, Pattern | ColorPattern) {
            // Bound candidate lookup by the x coordinate without rounding positions
            // into buckets that could split nearly coincident coordinates.
            stickers.sort_by(|a, b| a.center.x.total_cmp(&b.center.x));
            for (i, s) in stickers.iter().enumerate() {
                if stickers[i + 1..]
                    .iter()
                    .take_while(|t| t.center.x <= s.center.x + NEAR)
                    .any(|t| s.same_slot(*t))
                {
                    overlapping = true;
                    break;
                }
            }
        }
        self.goal = Goal {
            rule,
            stickers: stickers.into(),
            overlapping,
            saved: Vec::new(),
        };
        Ok(self)
    }

    /// Install construction-time patterns for the SavedPatterns goal.
    /// Each entry stores center, normal and palette index in home coordinates.
    pub fn with_saved_states(
        mut self,
        states: Vec<Vec<(V, V, usize)>>,
    ) -> Result<Self, &'static str> {
        if self.goal.rule != SolvedRule::SavedPatterns || states.is_empty() {
            return Err("invalid saved solved states");
        }
        let mut saved = Vec::with_capacity(states.len());
        for state in states {
            if state.is_empty() {
                return Err("empty saved solved state");
            }
            let mut stickers: Vec<Sticker> = state
                .into_iter()
                .map(|(center, normal, color)| Sticker {
                    part: 0,
                    center,
                    normal,
                    color,
                })
                .collect();
            if stickers
                .iter()
                .any(|s| !s.center.is_finite() || !s.normal.is_normalized())
            {
                return Err("invalid saved sticker geometry");
            }
            // Stickers of parts hidden before finishing have no surface slot.
            let visible: Vec<_> = stickers
                .iter()
                .filter(|s| self.goal.stickers.iter().any(|t| s.same_slot(*t)))
                .copied()
                .collect();
            if !visible.is_empty() {
                stickers = visible;
            }
            stickers.sort_by(|a, b| a.center.x.total_cmp(&b.center.x));
            let mut overlapping = false;
            for (i, s) in stickers.iter().enumerate() {
                if stickers[i + 1..]
                    .iter()
                    .take_while(|t| t.center.x <= s.center.x + NEAR)
                    .any(|t| s.same_slot(*t))
                {
                    overlapping = true;
                    break;
                }
            }
            saved.push(SavedPattern {
                stickers: stickers.into(),
                overlapping,
            });
        }
        self.goal.saved = saved;
        Ok(self)
    }

    /// Full solved rule for host export (parameters preserved).
    pub fn solved_rule(&self) -> SolvedRule {
        self.goal.rule
    }

    /// Saved construction-time solved patterns for host export.
    pub fn saved_patterns(&self) -> Vec<Vec<(V, V, usize)>> {
        self.goal
            .saved
            .iter()
            .map(|pattern| {
                pattern
                    .stickers
                    .iter()
                    .map(|sticker| (sticker.center, sticker.normal, sticker.color))
                    .collect()
            })
            .collect()
    }

    pub(super) fn check_goal(&self) -> bool {
        use SolvedRule::*;
        match self.goal.rule {
            Strict => self.check_poses(Pose::HOME),
            Rigid => self
                .poses
                .iter()
                .enumerate()
                .find(|(i, _)| !self.unmarked.contains_key(i))
                .is_some_and(|(_, &reference)| self.check_poses(reference)),
            ColorDirections => self.direction_conflict(false).is_none(),
            ColorAxes => self.direction_conflict(true).is_none(),
            PlaneCount(n) => self.plane_count(n),
            DirectionsOrPlaneCount(n) => {
                self.direction_conflict(false).is_none() || self.plane_count(n)
            }
            MonochromePlanes => self.plane_colors(false),
            DistinctColors => self.plane_colors(true),
            Pattern => self.pattern(false),
            ColorPattern => self.pattern(true),
            SavedPatterns => self
                .goal
                .saved
                .iter()
                .any(|p| self.match_pattern(&p.stickers, p.overlapping, true)),
            AdjoiningSameColors => self.adjoining_same_colors(),
            RowsColsDistinct => self.rows_cols_distinct(false),
            RowsColsDiagDistinct => self.rows_cols_distinct(true),
            Never => false,
        }
    }

    fn check_poses(&self, reference: Pose) -> bool {
        self.poses.iter().enumerate().all(|(i, p)| {
            p.offset.distance(reference.offset) < EPS
                && match self.unmarked.get(&i) {
                    Some(&axis) => (p.rotation * axis).distance(reference.rotation * axis) < EPS,
                    None => (reference.rotation.conjugate() * p.rotation).xyz().length() < EPS,
                }
        })
    }

    /// A direction rule cannot detect any turn if every color occurs
    /// on just one rigid part and the rule already holds.
    pub fn invariant_color_directions(&self) -> bool {
        if !matches!(
            self.goal.rule,
            SolvedRule::ColorDirections | SolvedRule::ColorAxes
        ) || self.conflicting_color().is_some()
        {
            return false;
        }
        let mut owners = BTreeMap::new();
        self.goal
            .stickers
            .iter()
            .all(|s| *owners.entry(s.color).or_insert(s.part) == s.part)
    }

    /// First conflicting sticker color for a same-direction goal.
    pub fn conflicting_color(&self) -> Option<usize> {
        match self.goal.rule {
            SolvedRule::ColorDirections => self.direction_conflict(false),
            SolvedRule::ColorAxes => self.direction_conflict(true),
            _ => None,
        }
    }

    fn adjoining_same_colors(&self) -> bool {
        let faces: Vec<(usize, usize, Option<usize>, Vec<V>)> = self
            .parts
            .iter()
            .enumerate()
            .flat_map(|(part, body)| {
                let pose = self.poses[part];
                body.surface.iter().flat_map(move |solid| {
                    solid.0.iter().filter_map(move |face| {
                        face.sticker.map(|color| {
                            (
                                part,
                                color,
                                Some(face.sticker.unwrap()),
                                face.vertices
                                    .iter()
                                    .map(|&v| pose.apply(v))
                                    .collect::<Vec<_>>(),
                            )
                        })
                    })
                })
            })
            .collect();
        for (i, (part1, color1, _, vs1)) in faces.iter().enumerate() {
            for (part2, color2, _, vs2) in &faces[i + 1..] {
                if part1 == part2 || color1 == color2 {
                    continue;
                }
                for (a, &p1) in vs1.iter().enumerate() {
                    let p1next = vs1[(a + 1) % vs1.len()];
                    for (b, &p2) in vs2.iter().enumerate() {
                        if !near(p1, p2) {
                            continue;
                        }
                        let p2prev = vs2[(b + vs2.len() - 1) % vs2.len()];
                        if near(p1next, p2prev) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    fn part_coords(&self) -> Vec<Option<[Option<usize>; 3]>> {
        let Some(rules) = &self.rules else {
            return vec![None; self.parts.len()];
        };
        let axes: Vec<_> = rules.axes.iter().take(3).collect();
        if axes.len() < 3 {
            return vec![None; self.parts.len()];
        }
        let mut result = Vec::with_capacity(self.parts.len());
        for (part, pose) in self.parts.iter().zip(&self.poses) {
            let mut coords = [None; 3];
            let mut valid = true;
            for (index, axis) in axes.iter().enumerate() {
                let normal = self.frame.rotation * axis.normal;
                let pivot = self.frame.apply(axis.pivot);
                let (lo, hi) = super::layers::projection(&part.logical, *pose, normal, pivot);
                let span = axis.span(lo, hi);
                if span.start() == span.end() {
                    coords[index] = Some(*span.start());
                } else {
                    valid = false;
                }
            }
            result.push(valid.then_some(coords));
        }
        result
    }

    fn rows_cols_distinct(&self, diagonal: bool) -> bool {
        let coords = self.part_coords();
        let stickers: Vec<_> = self
            .goal
            .stickers
            .iter()
            .map(|s| s.moved(self.poses[s.part]))
            .collect();
        for (i, a) in stickers.iter().enumerate() {
            let Some(ca) = coords.get(a.part).copied().flatten() else {
                continue;
            };
            for b in &stickers[i + 1..] {
                if a.part == b.part || a.color != b.color || !a.same_plane(*b) {
                    continue;
                }
                let Some(cb) = coords.get(b.part).copied().flatten() else {
                    continue;
                };
                for (i0, i1, i2) in [(0usize, 1usize, 2usize), (1, 2, 0), (2, 0, 1)] {
                    let (Some(a0), Some(a1), Some(a2)) = (ca[i0], ca[i1], ca[i2]) else {
                        continue;
                    };
                    let (Some(b0), Some(b1), Some(b2)) = (cb[i0], cb[i1], cb[i2]) else {
                        continue;
                    };
                    if a0 != b0 {
                        continue;
                    }
                    let same = a1 == b1
                        || a2 == b2
                        || (diagonal
                            && ((a1 == a2 && b1 == b2)
                                || (a1 + a2 == 3 && b1 + b2 == 3 && a1 == 3 - a2 && b1 == 3 - b2)));
                    if same {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn direction_conflict(&self, opposite: bool) -> Option<usize> {
        let mut normals = BTreeMap::new();
        self.goal.stickers.iter().find_map(|s| {
            let normal = self.poses[s.part].rotation * s.normal;
            let first = *normals.entry(s.color).or_insert(normal);
            (!(near(normal, first) || (opposite && near(normal, -first)))).then_some(s.color)
        })
    }

    fn stickers(&self) -> impl Iterator<Item = Sticker> + '_ {
        self.goal
            .stickers
            .iter()
            .map(|s| s.moved(self.poses[s.part]))
    }

    fn plane_count(&self, target: usize) -> bool {
        let mut planes = Vec::new();
        for s in self.stickers() {
            if !planes.iter().any(|p| s.same_plane(*p)) {
                planes.push(s);
                if planes.len() > target {
                    return false;
                }
            }
        }
        planes.len() == target
    }

    fn plane_colors(&self, distinct: bool) -> bool {
        let mut planes: Vec<(Sticker, std::collections::BTreeSet<usize>)> = Vec::new();
        for s in self.stickers() {
            if let Some((_, colors)) = planes.iter_mut().find(|(p, _)| s.same_plane(*p)) {
                let new_color = colors.insert(s.color);
                if new_color != distinct {
                    return false;
                }
            } else {
                planes.push((s, [s.color].into()));
            }
        }
        true
    }

    // Coincident stickers have no stable ordering. Compare each color's
    // multiset of occupied slots, retaining repeated occurrences.
    fn overlapping_pattern(&self, home: &[Sticker], recolor: bool) -> bool {
        let inverse = self.frame.rotation.conjugate();
        let slots = |stickers: &[Sticker]| {
            let mut result = BTreeMap::<usize, Vec<usize>>::new();
            for s in stickers {
                let start = home.partition_point(|t| t.center.x < s.center.x - NEAR);
                let index = home[start..]
                    .iter()
                    .take_while(|t| t.center.x <= s.center.x + NEAR)
                    .position(|t| s.same_slot(*t))?;
                result.entry(s.color).or_default().push(start + index);
            }
            for ids in result.values_mut() {
                ids.sort_unstable();
            }
            let mut groups: Vec<_> = result
                .into_iter()
                .map(|(color, ids)| ((!recolor).then_some(color), ids))
                .collect();
            groups.sort_unstable();
            Some(groups)
        };
        let moved: Vec<_> = self
            .stickers()
            .map(|mut s| {
                s.center = inverse * (s.center - self.frame.offset);
                s.normal = inverse * s.normal;
                s
            })
            .collect();
        if moved.len() != home.len() {
            return false;
        }
        slots(home) == slots(&moved)
    }

    fn pattern(&self, recolor: bool) -> bool {
        self.match_pattern(&self.goal.stickers, self.goal.overlapping, recolor)
    }

    fn match_pattern(&self, home: &[Sticker], overlapping: bool, recolor: bool) -> bool {
        let debug = std::env::var_os("CUBEX_DEBUG_SAVED").is_some();
        if overlapping {
            return self.overlapping_pattern(home, recolor);
        }
        if self.stickers().count() != home.len() {
            if debug {
                eprintln!(
                    "pattern count {} vs {}",
                    self.stickers().count(),
                    home.len()
                );
            }
            return false;
        }
        let mut used = vec![false; home.len()];
        let mut colors = BTreeMap::new();
        let inverse = self.frame.rotation.conjugate();
        for mut s in self.stickers() {
            s.center = inverse * (s.center - self.frame.offset);
            s.normal = inverse * s.normal;
            let start = home.partition_point(|t| t.center.x < s.center.x - NEAR);
            let Some((index, target)) = home
                .iter()
                .enumerate()
                .skip(start)
                .take_while(|(_, t)| t.center.x <= s.center.x + NEAR)
                .find(|(i, t)| !used[*i] && s.same_slot(**t))
            else {
                if debug {
                    eprintln!(
                        "pattern miss at center {:?} normal {:?} color {}",
                        s.center, s.normal, s.color
                    );
                }
                return false;
            };
            used[index] = true;
            // Every target is used once and both sides have the same palette,
            // so a consistent map from current to target is a bijection.
            let expected = if recolor {
                *colors.entry(s.color).or_insert(target.color)
            } else {
                s.color
            };
            if expected != target.color {
                if debug {
                    eprintln!("pattern color miss {} vs {}", expected, target.color);
                }
                return false;
            }
        }
        true
    }
}
