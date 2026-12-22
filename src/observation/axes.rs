//! Stable axis and grip IDs. Resolve against the unconditional vocabulary only.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Axes(BTreeMap<String, Vec<Vec<String>>>);

fn degrees(a: f64) -> f64 {
    (-a.to_degrees() * 1e6).round() / 1e6
}

impl Axes {
    pub fn new(board: &Board) -> Self {
        let grips = board.grips();
        let mut axes: Vec<Vec<Vec<String>>> = vec![];
        for (name, g) in &grips {
            let axis = axes
                .iter()
                .position(|groups| {
                    let h = &grips[&groups[0][0]];
                    g.axis.distance(h.axis) < 1e-7 && g.pivot.distance(h.pivot) < 1e-7
                })
                .unwrap_or_else(|| {
                    axes.push(vec![]);
                    axes.len() - 1
                });
            let groups = &mut axes[axis];
            if let Some(group) = groups
                .iter_mut()
                .find(|group| grips[&group[0]].bands == g.bands)
            {
                group.push(name.clone());
            } else {
                groups.push(vec![name.clone()]);
            }
        }
        if matches!(board, Board::Classic(_)) {
            axes.sort_by_key(|groups| grips[&groups[0][0]].axis.max_position());
        }
        let mut result = Self::default();
        for (i, mut groups) in axes.into_iter().enumerate() {
            let label = if i < 26 {
                ((b'A' + i as u8) as char).to_string()
            } else {
                format!("X{}", i + 1)
            };
            // Start at the positive tip. At the same depth show narrower grips first.
            groups.sort_by(|a, b| {
                let extent = |names: &Vec<String>| {
                    grips[&names[0]]
                        .bands
                        .iter()
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &(x, y)| {
                            (l.min(x), h.max(y))
                        })
                };
                let (l, h) = extent(a);
                let (x, y) = extent(b);
                y.total_cmp(&h).then(x.total_cmp(&l))
            });
            result.0.insert(label, groups);
        }
        result
    }

    pub fn names(&self, axis: &str, region: usize) -> Result<&[String], String> {
        self.0
            .get(axis)
            .and_then(|g| g.get(region.wrapping_sub(1)))
            .map(Vec::as_slice)
            .ok_or("unknown axis or region".into())
    }

    pub fn legend(
        &self,
        grips: &BTreeMap<String, Grip>,
        camera: Camera,
    ) -> (Value, Vec<(String, Grip)>) {
        let mut legend = json!({});
        let mut marks = vec![];
        for (label, groups) in &self.0 {
            let mut g = grips[&groups[0][0]].clone();
            let side = if (camera.q * g.axis).z >= 0. {
                "+"
            } else {
                "-"
            };
            g.motion = Motion::Steps(-1);
            marks.push((format!("{label}{side}"), g));
            let mut regions = vec![];
            for names in groups {
                let mut deg = vec![];
                let mut steps = vec![];
                for name in names {
                    match grips[name].motion {
                        Motion::Exact(a) => deg.push(degrees(a)),
                        Motion::Steps(n) => steps.push(-n),
                    }
                }
                deg.sort_by(f64::total_cmp);
                steps.sort();
                let mut entry = json!({"region":regions.len()+1});
                if !deg.is_empty() {
                    entry["degrees"] = json!(deg);
                }
                if !steps.is_empty() {
                    entry["steps"] = json!(steps);
                }
                regions.push(entry);
            }
            legend[label] = json!(regions);
        }
        (legend, marks)
    }

    /// Executable public action mapping for every unconditional grip name:
    /// axis label, region index and signed `degrees` or `steps` accepted by
    /// `twist` / `hold`. This is the same mapping `resolve` uses.
    pub(crate) fn public_actions(&self, grips: &BTreeMap<String, Grip>) -> BTreeMap<String, Value> {
        let mut result = BTreeMap::new();
        for (label, groups) in &self.0 {
            for (region, names) in groups.iter().enumerate() {
                for name in names {
                    let mut entry = json!({"axis": label, "region": region + 1});
                    match grips[name].motion {
                        Motion::Exact(a) => {
                            entry["degrees"] = json!(degrees(a));
                        }
                        Motion::Steps(n) => {
                            entry["steps"] = json!(-n);
                        }
                    }
                    result.insert(name.clone(), entry);
                }
            }
        }
        result
    }

    pub fn resolve(
        &self,
        board: &Board,
        axis: &str,
        region: usize,
        angle: Option<f64>,
        steps: Option<i32>,
    ) -> Result<String, String> {
        let names = self.names(axis, region)?;
        let grips = board.grips();
        if angle.is_some() == steps.is_some() || angle == Some(0.) || steps == Some(0) {
            return Err("provide one signed nonzero degrees or steps".into());
        }
        let mut fixed = vec![];
        for name in names {
            match grips[name].motion {
                Motion::Exact(a) => {
                    if angle.is_some_and(|v| (v - degrees(a)).abs() < 1e-6) {
                        return Ok(name.clone());
                    }
                    fixed.push((degrees(a), name));
                }
                Motion::Steps(n) if steps == Some(-n) => return Ok(name.clone()),
                _ => (),
            }
        }
        // For regular cuts a single detent is the smallest declared increment.
        if let Some(s) = steps
            && s.unsigned_abs() == 1
            && fixed.len() == names.len()
            && let Some((_, name)) = fixed
                .into_iter()
                .filter(|(d, _)| d.signum() == s as f64)
                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
        {
            return Ok(name.clone());
        }
        Err("unsupported rotation for this region, consult axes".into())
    }
}
