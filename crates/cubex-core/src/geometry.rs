//! Plane clipping of convex polyhedra. Winding is counterclockwise from outside.
use glam::DVec3 as V;

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub vertices: Vec<V>,
    pub normal: V,
    /// Indices of outgoing edges omitted from the outline.
    pub hidden_edges: Vec<usize>,
    /// Index in the puzzle palette. Newly cut faces are bare.
    pub sticker: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solid(pub Vec<Face>);

impl Solid {
    pub fn cube(radius: f64) -> Self {
        Self(
            [V::X, -V::X, V::Y, -V::Y, V::Z, -V::Z]
                .into_iter()
                .enumerate()
                .map(|(i, n)| {
                    let u = if n.x == 0.0 { V::X } else { V::Y };
                    let v = n.cross(u);
                    Face {
                        normal: n,
                        hidden_edges: vec![],
                        sticker: Some(i),
                        vertices: [n - u - v, n + u - v, n + u + v, n - u + v]
                            .map(|p| p * radius)
                            .to_vec(),
                    }
                })
                .collect(),
        )
    }

    /// Build a closed convex mesh from zero-based polygon loops. Input winding
    /// may vary. Faces must be planar with their corners in boundary order.
    pub fn convex(
        vertices: &[V],
        polygons: impl IntoIterator<Item = (Vec<usize>, Option<usize>)>,
    ) -> Result<Self, &'static str> {
        use std::collections::HashSet;
        const EPS: f64 = 1e-9;
        if vertices.len() < 4 || vertices.iter().any(|p| !p.is_finite()) {
            return Err("invalid convex vertices");
        }
        for (i, p) in vertices.iter().enumerate() {
            if vertices[..i].iter().any(|q| p.distance(*q) <= EPS) {
                return Err("duplicate convex vertex");
            }
        }
        let center = vertices.iter().sum::<V>() / vertices.len() as f64;
        let mut faces = Vec::new();
        let mut edges = HashSet::new();
        let mut used = vec![false; vertices.len()];
        for (mut ids, sticker) in polygons {
            if ids.len() < 3
                || ids.iter().any(|&i| i >= vertices.len())
                || ids.iter().collect::<HashSet<_>>().len() != ids.len()
            {
                return Err("invalid face indices");
            }
            let a = vertices[ids[0]];
            let area = ids[1..]
                .windows(2)
                .map(|pair| (vertices[pair[0]] - a).cross(vertices[pair[1]] - a))
                .sum::<V>();
            let mut n = area.try_normalize().ok_or("degenerate face")?;
            if n.dot(center - a) > 0. {
                ids.reverse();
                n = -n;
            }
            if !n.is_normalized()
                || !center.is_finite()
                || n.dot(a - center) <= EPS
                || ids.iter().any(|&i| n.dot(vertices[i] - a).abs() > EPS)
                || vertices.iter().any(|&v| n.dot(v - a) > EPS)
            {
                return Err("flat, non-planar or non-convex mesh");
            }
            for (&i, &j) in ids.iter().zip(ids.iter().cycle().skip(1)) {
                // A turn-sign test alone accepts self-crossing star polygons.
                let inward = n.cross((vertices[j] - vertices[i]).normalize());
                if ids
                    .iter()
                    .any(|&k| inward.dot(vertices[k] - vertices[i]) < -EPS)
                {
                    return Err("invalid convex face boundary");
                }
                if !edges.insert((i, j)) {
                    return Err("duplicate directed edge");
                }
                used[i] = true;
            }
            faces.push(Face {
                normal: n,
                vertices: ids.into_iter().map(|i| vertices[i]).collect(),
                hidden_edges: vec![],
                sticker,
            });
        }
        if used.contains(&false)
            || vertices.len() + faces.len() != edges.len() / 2 + 2
            || edges.iter().any(|&(i, j)| !edges.contains(&(j, i)))
        {
            return Err("convex mesh must be closed");
        }
        Ok(Self(faces))
    }

    /// Plane through `point` with a nonzero normal. Tangency does not split a solid.
    /// On a split, the negative half precedes the positive half and each
    /// half has its new cap last.
    pub fn split(self, point: V, normal: V) -> Vec<Self> {
        const EPS: f64 = 1e-9;
        let n = normal.normalize();
        let dist = |p: V| (p - point).dot(n);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &p in self.0.iter().flat_map(|f| &f.vertices) {
            lo = lo.min(dist(p));
            hi = hi.max(dist(p));
        }
        if lo >= -EPS || hi <= EPS {
            return vec![self];
        }
        let flat = self.0.len() == 1;
        let mut halves = [Self(Vec::new()), Self(Vec::new())];
        let mut rim = Vec::new();
        for face in self.0 {
            let mut sides = [Vec::new(), Vec::new()];
            let mut hidden = [vec![], vec![]];
            let vs = &face.vertices;
            for (i, (&a, &b)) in vs.iter().zip(vs.iter().cycle().skip(1)).enumerate() {
                let (da, db) = (dist(a), dist(b));
                // A clipped edge starts at its old vertex or at the intersection
                // when entering the half. The new chord starts out visible.
                if face.hidden_edges.contains(&i) {
                    for (side, sign) in [-1., 1.].into_iter().enumerate() {
                        if sign * db > EPS
                            || sign * da > EPS
                            || (da.abs() <= EPS && db.abs() <= EPS)
                        {
                            hidden[side].push(sides[side].len());
                        }
                    }
                }
                if da <= EPS {
                    sides[0].push(a);
                }
                if da >= -EPS {
                    sides[1].push(a);
                }
                if da.abs() <= EPS {
                    rim.push(a);
                } else if db.abs() > EPS && da.signum() != db.signum() {
                    let p = a.lerp(b, da / (da - db));
                    for side in &mut sides {
                        side.push(p);
                    }
                    rim.push(p);
                }
            }
            for ((piece, vertices), hidden_edges) in halves.iter_mut().zip(sides).zip(hidden) {
                if vertices.len() >= 3 {
                    piece.0.push(Face {
                        vertices,
                        hidden_edges,
                        normal: face.normal,
                        sticker: face.sticker,
                    });
                }
            }
        }
        if flat {
            return halves.into();
        }
        let center = rim.iter().sum::<V>() / rim.len() as f64;
        let u = n.any_orthonormal_vector();
        let v = n.cross(u);
        let angle = |p: V| (p - center).dot(v).atan2((p - center).dot(u));
        rim.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
        rim.dedup_by(|a, b| a.distance(*b) < EPS);
        if rim.first().unwrap().distance(*rim.last().unwrap()) < EPS {
            rim.pop();
        }
        halves[0].0.push(Face {
            normal: n,
            vertices: rim.clone(),
            hidden_edges: vec![],
            sticker: None,
        });
        rim.reverse();
        halves[1].0.push(Face {
            normal: -n,
            vertices: rim,
            hidden_edges: vec![],
            sticker: None,
        });
        halves.into()
    }

    /// pCubes starts the cap with the reversed first section segment in
    /// source face order. Each half has its own starting vertex and winding.
    pub(crate) fn mask_rim(&mut self, point: V, n: V, mask: u64) {
        let on_plane = |p: V| (p - point).dot(n).abs() <= 1e-9;
        let hidden = |i: usize| mask == u64::MAX || (i < 64 && mask & (1 << i) != 0);
        let (cap, sides) = self.0.split_last_mut().unwrap();
        if sides.is_empty() {
            if hidden(0) {
                let vs = &cap.vertices;
                for (i, (&a, &b)) in vs.iter().zip(vs.iter().cycle().skip(1)).enumerate() {
                    if on_plane(a) && on_plane(b) {
                        cap.hidden_edges.push(i);
                    }
                }
            }
            return;
        }
        let mut start = None;
        for side in sides {
            let vs = &side.vertices;
            for (i, (&a, &b)) in vs.iter().zip(vs.iter().cycle().skip(1)).enumerate() {
                if !on_plane(a) || !on_plane(b) {
                    continue;
                }
                let Some(j) = cap.vertices.iter().position(|p| p.distance(b) < 1e-9) else {
                    continue;
                };
                let origin = *start.get_or_insert(j);
                let index = (j + cap.vertices.len() - origin) % cap.vertices.len();
                side.hidden_edges.retain(|&e| e != i);
                if hidden(index) {
                    side.hidden_edges.push(i);
                    cap.hidden_edges.push(j);
                }
            }
        }
    }

    /// A point on a shared boundary belongs to both closed solids.
    pub fn contains(&self, point: V) -> bool {
        if let [face] = self.0.as_slice() {
            let vs = &face.vertices;
            return vs.len() >= 3
                && (point - vs[0]).dot(face.normal).abs() <= 1e-9
                && vs.iter().zip(vs.iter().cycle().skip(1)).all(|(&a, &b)| {
                    face.normal.cross((b - a).normalize()).dot(point - a) >= -1e-9
                });
        }
        !self.0.is_empty()
            && self.0.iter().all(|face| {
                face.vertices
                    .first()
                    .is_some_and(|&v| (point - v).dot(face.normal) <= 1e-9)
            })
    }

    pub fn center(&self) -> V {
        let mut vs = self.0.iter().flat_map(|f| &f.vertices);
        let count = vs.clone().count();
        vs.by_ref().sum::<V>() / count as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_rim_starts_on_first_intersected_face_of_each_half() {
        for mut piece in Solid::cube(1.).split(V::ZERO, V::Z) {
            piece.mask_rim(V::ZERO, V::Z, 3);
            let (cap, sides) = piece.0.split_last().unwrap();
            assert_eq!(cap.hidden_edges.len(), 2);
            assert_eq!(sides[0].hidden_edges.len(), 1);
            let i = sides[0].hidden_edges[0];
            let j = cap.hidden_edges[0];
            assert_eq!(cap.vertices[j], sides[0].vertices[(i + 1) % 4]);
            assert_eq!(cap.hidden_edges[1], (j + 1) % 4);
            assert_eq!(sides.iter().map(|s| s.hidden_edges.len()).sum::<usize>(), 2);
        }
    }

    #[test]
    fn diagonal_cut_preserves_volume_and_outward_winding() {
        let pieces = Solid::cube(1.).split(V::ZERO, V::ONE);
        assert_eq!(pieces.len(), 2);
        for part in pieces {
            assert_eq!(part.0.last().unwrap().vertices.len(), 6);
            let mut volume = 0.;
            for f in part.0 {
                let a = f.vertices[0];
                for bc in f.vertices[1..].windows(2) {
                    let area = (bc[0] - a).cross(bc[1] - a);
                    assert!(area.dot(f.normal) > 0.);
                    volume += area.dot(a) / 6.;
                }
            }
            assert!((volume - 4.).abs() < 1e-9);
        }
    }
}
