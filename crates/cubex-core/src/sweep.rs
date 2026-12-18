//! Continuous rotation of one convex polyhedron against another.
//! All contact events are vertex/face or edge/edge coplanarity events.
//! Between consecutive events the interiors either overlap throughout or
//! remain disjoint, so one separating-axis test per interval suffices.
use crate::geometry::Solid;
use glam::{DQuat, DVec3 as V};
use std::f64::consts::TAU;

const EPS: f64 = 1e-9;

pub(super) struct Hull {
    axial: (f64, f64),
    points: Vec<V>,
    faces: Vec<(V, V)>,
    edges: Vec<(V, V)>,
    general: bool,
}

impl Hull {
    pub(super) fn new(s: &Solid, pivot: V, axis: V) -> Self {
        let mut hull = Self {
            axial: (0., 0.),
            points: vec![],
            faces: vec![],
            edges: vec![],
            general: s.is_general(),
        };
        for face in &s.0 {
            let vs = &face.vertices;
            if vs.len() < 3 {
                continue;
            }
            hull.faces.push((vs[0] - pivot, face.normal));
            for (&a, &b) in vs.iter().zip(vs.iter().cycle().skip(1)) {
                if !hull.points.contains(&(a - pivot)) {
                    hull.points.push(a - pivot);
                }
                // Closed hulls have each edge twice, with opposite windings.
                if (s.0.len() == 1 || a.to_array() < b.to_array())
                    && let Some(d) = (b - a).try_normalize()
                {
                    hull.edges.push((a - pivot, d));
                }
            }
        }
        hull.axial = span(&hull.points, axis);
        hull
    }

    fn overlaps(&self, other: &Self, q: DQuat) -> bool {
        let axes = self
            .faces
            .iter()
            .map(|&(_, n)| q * n)
            .chain(other.faces.iter().map(|&(_, n)| n))
            .chain(self.edges.iter().flat_map(|&(_, u)| {
                other.edges.iter().filter_map(move |&(_, v)| {
                    let n = (q * u).cross(v);
                    (n.length_squared() > 1e-24).then(|| n.normalize())
                })
            }));
        axes.into_iter().all(|n| {
            let (a, b) = span(&self.points, q.conjugate() * n);
            let (c, d) = span(&other.points, n);
            b > c + EPS && d > a + EPS
        })
    }
}

fn span(points: &[V], axis: V) -> (f64, f64) {
    points
        .iter()
        .map(|v| v.dot(axis))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        })
}

// Evaluate A cos(t) + B sin(t) + C at 0, pi/2 and pi to recover
// its coefficients. Include both roots over one full revolution.
fn roots(events: &mut Vec<f64>, limit: f64, values: [f64; 3]) {
    let [zero, quarter, half] = values;
    let c = (zero + half) * 0.5;
    let a = zero - c;
    let b = quarter - c;
    let amplitude = a.hypot(b);
    if amplitude == 0. || c.abs() > amplitude {
        return;
    }
    let phase = b.atan2(a);
    let delta = (-c / amplitude).acos();
    for t in [phase - delta, phase + delta] {
        let t = t.rem_euclid(TAU);
        if t > 0. && t < limit {
            events.push(t);
        }
    }
}

/// First signed contact angle followed by penetration. Sliding and isolated
/// tangencies are allowed. Inputs are closed convex solids and a unit axis.
pub(super) fn contact(a: &Hull, b: &Hull, axis: V, angle: f64) -> Option<f64> {
    if a.general || b.general {
        return None;
    }
    let axis = axis * angle.signum();
    let (lo, hi) = a.axial;
    let (l, h) = b.axial;
    if hi <= l + EPS || h <= lo + EPS {
        return None;
    }
    let limit = angle.abs().min(TAU);
    let mut events = vec![0., limit];
    let samples = [
        DQuat::IDENTITY,
        DQuat::from_axis_angle(axis, TAU / 4.),
        DQuat::from_axis_angle(axis, TAU / 2.),
    ];
    for &v in &a.points {
        for &(p, n) in &b.faces {
            roots(&mut events, limit, samples.map(|q| (q * v - p).dot(n)));
        }
    }
    for &v in &b.points {
        for &(p, n) in &a.faces {
            roots(
                &mut events,
                limit,
                samples.map(|q| (q.conjugate() * v - p).dot(n)),
            );
        }
    }
    for &(p, u) in &a.edges {
        for &(r, v) in &b.edges {
            // Expand (Rp-r) . (Ru x v) using invariance of cross products
            // under rotation. This leaves only first-order sin/cos terms.
            roots(
                &mut events,
                limit,
                samples.map(|q| (q * p.cross(u)).dot(v) - r.dot((q * u).cross(v))),
            );
        }
    }
    events.sort_unstable_by(f64::total_cmp);
    events.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    for interval in events.windows(2) {
        let mid = (interval[0] + interval[1]) * 0.5;
        if a.overlaps(b, DQuat::from_axis_angle(axis, mid)) {
            return Some(interval[0] * angle.signum());
        }
    }
    None
}
