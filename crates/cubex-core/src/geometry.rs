//! Plane clipping of convex and general polyhedral parts. Winding is
//! counterclockwise from outside.
use glam::DVec3 as V;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub vertices: Vec<V>,
    pub normal: V,
    /// Indices of outgoing edges omitted from the outline.
    pub hidden_edges: Vec<usize>,
    /// Index in the puzzle palette. Newly cut faces are bare.
    pub sticker: Option<usize>,
}

/// The second field marks a general polygon-soup mesh that uses pCubes-style
/// polygon clipping instead of the closed convex clipping path.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid(pub Vec<Face>, pub bool);

const EPS: f64 = 1e-9;
const CUT_EPS: f64 = 1e-9;
const QUANT: f64 = 1e6;

fn quant_key(p: V) -> (i64, i64, i64) {
    (
        (p.x * QUANT).round() as i64,
        (p.y * QUANT).round() as i64,
        (p.z * QUANT).round() as i64,
    )
}

#[derive(Default)]
struct PointPool {
    points: Vec<V>,
    map: HashMap<(i64, i64, i64), usize>,
}

impl PointPool {
    fn insert(&mut self, p: V) -> usize {
        let key = quant_key(p);
        if let Some(&id) = self.map.get(&key) {
            return id;
        }
        let id = self.points.len();
        self.points.push(p);
        self.map.insert(key, id);
        id
    }
}

fn newell_normal(vertices: &[V]) -> Option<V> {
    let a = *vertices.first()?;
    let area = vertices[1..]
        .windows(2)
        .map(|pair| (pair[0] - a).cross(pair[1] - a))
        .sum::<V>();
    area.try_normalize()
}

/// pCubes TFace.GetNorm: use the corner at the leftmost point on the
/// longest bounding-box axis, skipping straight angles.
fn pcubes_normal(vertices: &[V]) -> Option<V> {
    let n = vertices.len();
    if n < 3 {
        return None;
    }
    let mut min = vertices[0];
    let mut max = vertices[0];
    let (mut ix, mut iy, mut iz) = (0usize, 0usize, 0usize);
    for (i, &v) in vertices.iter().enumerate().skip(1) {
        if v.x < min.x {
            min.x = v.x;
            ix = i;
        }
        if v.x > max.x {
            max.x = v.x;
        }
        if v.y < min.y {
            min.y = v.y;
            iy = i;
        }
        if v.y > max.y {
            max.y = v.y;
        }
        if v.z < min.z {
            min.z = v.z;
            iz = i;
        }
        if v.z > max.z {
            max.z = v.z;
        }
    }
    let dx = (max.x - min.x).abs();
    let dy = (max.y - min.y).abs();
    let dz = (max.z - min.z).abs();
    let mut base = if dx >= dy && dx >= dz {
        ix
    } else if dy >= dx && dy >= dz {
        iy
    } else {
        iz
    };
    let straight = |idx: usize| -> bool {
        let prev = vertices[(idx + n - 1) % n];
        let cur = vertices[idx];
        let next = vertices[(idx + 1) % n];
        if let (Some(u), Some(w)) = ((cur - prev).try_normalize(), (next - cur).try_normalize()) {
            let d = (u - w).abs();
            d.x + d.y + d.z < 1e-4
        } else {
            false
        }
    };
    for k in 0..n {
        let idx = (base + k) % n;
        if !straight(idx) {
            base = idx;
            break;
        }
    }
    let v0 = vertices[(base + n - 1) % n];
    let v1 = vertices[base];
    let v2 = vertices[(base + 1) % n];
    (v2 - v1).cross(v0 - v1).try_normalize()
}

fn close(a: V, b: V) -> bool {
    a.distance(b) < 1e-7
}

/// Remove repeated, straight and zero-angle points like pCubes TFace.CheckFace.
fn clean_loop(mut vertices: Vec<V>, mut hidden: Vec<bool>) -> (Vec<V>, Vec<usize>) {
    loop {
        let n = vertices.len();
        if n < 3 {
            return (vertices, vec![]);
        }
        let mut remove = None;
        for i in 0..n {
            let prev = vertices[(i + n - 1) % n];
            let cur = vertices[i];
            let next = vertices[(i + 1) % n];
            let same = close(prev, cur);
            let straight = if !same {
                match ((cur - prev).try_normalize(), (next - cur).try_normalize()) {
                    (Some(u), Some(w)) => {
                        let d = (u - w).abs();
                        d.x + d.y + d.z < 1e-4
                    }
                    _ => false,
                }
            } else {
                true
            };
            let zero = if same || straight {
                false
            } else {
                match ((cur - prev).try_normalize(), (cur - next).try_normalize()) {
                    (Some(u), Some(w)) => {
                        let d = (u - w).abs();
                        d.x + d.y + d.z < 1e-4
                    }
                    _ => false,
                }
            };
            if same || straight || zero {
                remove = Some(i);
                break;
            }
        }
        if let Some(i) = remove {
            // pCubes deletes the vertex and its outgoing edge; the previous
            // vertex keeps its own edge visibility.
            vertices.remove(i);
            hidden.remove(i);
        } else {
            break;
        }
    }
    let hidden_edges = hidden
        .iter()
        .enumerate()
        .filter_map(|(i, &h)| h.then_some(i))
        .collect();
    (vertices, hidden_edges)
}

/// Clip one polygon to the half-space `pn . (x - point) <= 0`. A concave
/// polygon may produce several disconnected faces.
fn clip_face(face: &Face, point: V, pn: V) -> Vec<Face> {
    let vs = &face.vertices;
    let m = vs.len();
    if m < 3 {
        return vec![];
    }
    let ds: Vec<f64> = vs
        .iter()
        .map(|&v| {
            let d = (v - point).dot(pn);
            if d.abs() <= CUT_EPS { 0. } else { d }
        })
        .collect();
    let strict_in = ds.iter().any(|&d| d < 0.);
    let strict_out = ds.iter().any(|&d| d > 0.);
    if !strict_out {
        if !strict_in {
            // A face coincident with the cut plane belongs to the side its
            // outward normal points away from, matching pCubes CutPart.
            return if face.normal.dot(pn) > 0. {
                vec![face.clone()]
            } else {
                vec![]
            };
        }
        return vec![face.clone()];
    }
    if !strict_in {
        return vec![];
    }

    let mut pool = PointPool::default();
    let mut edges: Vec<(usize, usize, bool)> = Vec::new();
    let mut exits: Vec<usize> = Vec::new();
    let mut entries: Vec<usize> = Vec::new();
    for i in 0..m {
        let j = (i + 1) % m;
        let a = vs[i];
        let b = vs[j];
        let (da, db) = (ds[i], ds[j]);
        let hid = face.hidden_edges.contains(&i);
        if da <= 0. && db <= 0. {
            let ia = pool.insert(a);
            let ib = pool.insert(b);
            if ia != ib {
                edges.push((ia, ib, hid));
            }
        } else if da <= 0. && db > 0. {
            if da == 0. {
                exits.push(pool.insert(a));
            } else {
                let p = a + (b - a) * (da / (da - db));
                let ia = pool.insert(a);
                let ip = pool.insert(p);
                if ia != ip {
                    edges.push((ia, ip, hid));
                }
                exits.push(ip);
            }
        } else if da > 0. && db <= 0. {
            if db == 0. {
                entries.push(pool.insert(b));
            } else {
                let p = a + (b - a) * (da / (da - db));
                let ip = pool.insert(p);
                let ib = pool.insert(b);
                entries.push(ip);
                if ip != ib {
                    edges.push((ip, ib, hid));
                }
            }
        }
    }

    // Pair exit and entry points along the cut line. The face boundary is
    // directed with its normal outward; the clipped boundary follows the
    // line in the direction face.normal x pn.
    let dir = face.normal.cross(pn).try_normalize().unwrap_or(V::ZERO);
    let mut cuts: Vec<(f64, usize, bool)> = Vec::new();
    for id in exits {
        cuts.push((pool.points[id].dot(dir), id, true));
    }
    for id in entries {
        cuts.push((pool.points[id].dot(dir), id, false));
    }
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut last_exit: Option<usize> = None;
    for (_, id, is_exit) in cuts {
        if is_exit {
            last_exit = Some(id);
        } else if let Some(ex) = last_exit.take()
            && ex != id
        {
            edges.push((ex, id, false));
        }
    }

    let mut used = vec![false; edges.len()];
    let mut result = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (a, b, h0) = edges[start];
        let first = a;
        let mut cur = b;
        let mut vertices = vec![pool.points[a]];
        let mut hidden = vec![h0];
        let mut closed = false;
        loop {
            if cur == first {
                closed = true;
                break;
            }
            let Some(next) = (0..edges.len()).find(|&k| !used[k] && edges[k].0 == cur) else {
                break;
            };
            used[next] = true;
            let (_, to, h) = edges[next];
            vertices.push(pool.points[cur]);
            hidden.push(h);
            cur = to;
        }
        if !closed || vertices.len() < 3 {
            continue;
        }
        let (vertices, hidden_edges) = clean_loop(vertices, hidden);
        if vertices.len() < 3 {
            continue;
        }
        let normal = if vertices == face.vertices {
            face.normal
        } else {
            pcubes_normal(&vertices).unwrap_or(face.normal)
        };
        result.push(Face {
            vertices,
            normal,
            hidden_edges,
            sticker: face.sticker,
        });
    }
    result
}

fn add_caps(faces: &mut Vec<Face>, point: V, pn: V, sticker: Option<usize>, mask: u64) {
    if faces.is_empty() {
        return;
    }
    let on_plane = |p: V| (p - point).dot(pn).abs() <= 1e-7;
    let hidden_bit = |i: usize| mask == u64::MAX || (i < 64 && mask & (1 << i) != 0);
    let mut pool = PointPool::default();
    let mut segments: Vec<(usize, usize)> = Vec::new();
    for face in faces.iter() {
        let vs = &face.vertices;
        for (i, (&a, &b)) in vs.iter().zip(vs.iter().cycle().skip(1)).enumerate() {
            if on_plane(a) && on_plane(b) {
                let ia = pool.insert(a);
                let ib = pool.insert(b);
                if ia != ib {
                    // Reverse the existing face boundary to get cap winding.
                    segments.push((ib, ia));
                    let _ = i;
                }
            }
        }
    }
    if segments.len() <= 2 {
        return;
    }
    // pCubes deletes opposite pairs of segments on the cut plane.
    let mut i = segments.len() as isize - 2;
    while i >= 0 {
        let mut j = segments.len() as isize - 1;
        while j > i {
            let (s1, t1) = segments[i as usize];
            let (s2, t2) = segments[j as usize];
            if s1 == t2 && s2 == t1 {
                segments.remove(j as usize);
                segments.remove(i as usize);
                break;
            }
            j -= 1;
        }
        i -= 1;
    }
    let mut caps: Vec<Face> = Vec::new();
    let mut work = segments;
    while work.len() > 2 {
        let (v0, v2) = work.remove(0);
        let mut vertices = vec![pool.points[v0]];
        let mut hidden = vec![false];
        let mut cur = v2;
        loop {
            if cur == v0 {
                break;
            }
            let Some(pos) = work.iter().position(|&(s, _)| s == cur) else {
                break;
            };
            let (_, to) = work.remove(pos);
            vertices.push(pool.points[cur]);
            hidden.push(false);
            cur = to;
        }
        if cur != v0 || vertices.len() <= 2 {
            continue;
        }
        let (vertices, hidden_edges) = clean_loop(vertices, hidden);
        if vertices.len() <= 2 {
            continue;
        }
        let normal = pcubes_normal(&vertices).unwrap_or(pn);
        caps.push(Face {
            normal,
            vertices,
            hidden_edges,
            sticker,
        });
    }
    if mask != 0 {
        for cap in &mut caps {
            let n = cap.vertices.len();
            for e in 0..n {
                let hide = hidden_bit(e);
                let a = cap.vertices[e];
                let b = cap.vertices[(e + 1) % n];
                if hide {
                    cap.hidden_edges.push(e);
                }
                for face in faces.iter_mut() {
                    let count = face.vertices.len();
                    for j in 0..count {
                        let p = face.vertices[j];
                        let q = face.vertices[(j + 1) % count];
                        if close(p, b) && close(q, a) {
                            face.hidden_edges.retain(|&x| x != j);
                            if hide {
                                face.hidden_edges.push(j);
                            }
                        }
                    }
                }
            }
        }
    }
    faces.extend(caps);
}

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
            false,
        )
    }

    /// Build a general polygon-soup solid. Faces keep their source winding;
    /// non-planar, concave, open and non-manifold shells are allowed.
    pub fn general(
        vertices: &[V],
        polygons: impl IntoIterator<Item = (Vec<usize>, Option<usize>, Vec<usize>)>,
    ) -> Result<Self, &'static str> {
        use std::collections::HashSet;
        if vertices.iter().any(|p| !p.is_finite()) {
            return Err("invalid mesh vertices");
        }
        let mut faces = Vec::new();
        for (ids, sticker, hidden) in polygons {
            if ids.len() < 3
                || ids.iter().any(|&i| i >= vertices.len())
                || ids.iter().collect::<HashSet<_>>().len() != ids.len()
            {
                return Err("invalid face indices");
            }
            if hidden.iter().any(|&i| i >= ids.len()) {
                return Err("invalid hidden edge");
            }
            let pts: Vec<V> = ids.iter().map(|&i| vertices[i]).collect();
            let normal = pcubes_normal(&pts)
                .or_else(|| newell_normal(&pts))
                .ok_or("degenerate face")?;
            faces.push(Face {
                // Keep source winding orientation for general meshes.
                vertices: pts,
                normal,
                hidden_edges: hidden,
                sticker,
            });
        }
        if faces.is_empty() {
            return Err("missing mesh faces");
        }
        Ok(Self(faces, true))
    }

    /// Build a closed convex mesh from zero-based polygon loops. Input winding
    /// may vary. Faces must be planar with their corners in boundary order.
    pub fn convex(
        vertices: &[V],
        polygons: impl IntoIterator<Item = (Vec<usize>, Option<usize>)>,
    ) -> Result<Self, &'static str> {
        use std::collections::HashSet;
        const EPS: f64 = 1e-9;
        if vertices.iter().any(|p| !p.is_finite()) {
            return Err("invalid convex vertices");
        }
        let polygons: Vec<(Vec<usize>, Option<usize>)> = polygons.into_iter().collect();
        if polygons.len() == 1 {
            let (mut ids, sticker) = polygons.into_iter().next().unwrap();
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
            let n = area.try_normalize().ok_or("degenerate face")?;
            // Keep the source winding for flat sticker decals: hidden edge
            // indices and sticker normals follow the author's loop order.
            let _ = &mut ids;
            return Ok(Self(
                vec![Face {
                    normal: n,
                    vertices: ids.into_iter().map(|i| vertices[i]).collect(),
                    hidden_edges: vec![],
                    sticker,
                }],
                false,
            ));
        }
        if vertices.len() < 4 {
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
        Ok(Self(faces, false))
    }

    pub fn is_general(&self) -> bool {
        self.1
    }

    /// Plane through `point` with a nonzero normal. Tangency does not split a solid.
    /// On a split, the negative half precedes the positive half and each
    /// half has its new cap last.
    pub fn split(self, point: V, normal: V) -> Vec<Self> {
        if self.1 {
            let [neg, pos] = self.split_general_with(point, normal, [None; 2], [0; 2]);
            return [neg, pos].into_iter().flatten().collect();
        }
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
        let mut halves = [Self(Vec::new(), false), Self(Vec::new(), false)];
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

    pub(crate) fn split_general_with(
        self,
        point: V,
        normal: V,
        stickers: [Option<usize>; 2],
        hide_rim: [u64; 2],
    ) -> [Option<Self>; 2] {
        let n = normal.try_normalize().unwrap_or(normal);
        let dist = |p: V| (p - point).dot(n);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &p in self.0.iter().flat_map(|f| &f.vertices) {
            lo = lo.min(dist(p));
            hi = hi.max(dist(p));
        }
        if lo >= -EPS || hi <= EPS {
            let positive = (self.center() - point).dot(n) > 0.;
            let mut result = [None, None];
            result[usize::from(positive)] = Some(self);
            return result;
        }
        let mut halves: [Vec<Face>; 2] = [Vec::new(), Vec::new()];
        let planes = [n, -n];
        for face in self.0 {
            for side in 0..2 {
                for clipped in clip_face(&face, point, planes[side]) {
                    halves[side].push(clipped);
                }
            }
        }
        let mut result = [None, None];
        for side in 0..2 {
            add_caps(
                &mut halves[side],
                point,
                planes[side],
                stickers[side],
                hide_rim[side],
            );
            if !halves[side].is_empty() {
                let faces = std::mem::take(&mut halves[side]);
                result[side] = Some(Self(faces, true));
            }
        }
        result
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

    fn polygon_contains(face: &Face, point: V) -> bool {
        let vs = &face.vertices;
        if vs.len() < 3 {
            return false;
        }
        // Convex half-plane test first, then a winding-number fallback for
        // concave polygons in the face plane.
        let convex = vs
            .iter()
            .zip(vs.iter().cycle().skip(1))
            .all(|(&a, &b)| face.normal.cross((b - a).normalize()).dot(point - a) >= -1e-9);
        if convex {
            return true;
        }
        let u = face.normal.any_orthonormal_vector();
        let v = face.normal.cross(u);
        let mut winding = 0i32;
        for (&a, &b) in vs.iter().zip(vs.iter().cycle().skip(1)) {
            let pa = ((a - point).dot(u), (a - point).dot(v));
            let pb = ((b - point).dot(u), (b - point).dot(v));
            if pa.1 <= 0. {
                if pb.1 > 0. && pa.0 * pb.1 - pb.0 * pa.1 > 0. {
                    winding += 1;
                }
            } else if pb.1 <= 0. && pa.0 * pb.1 - pb.0 * pa.1 < 0. {
                winding -= 1;
            }
        }
        winding != 0
    }

    /// A point on a shared boundary belongs to both closed solids.
    pub fn contains(&self, point: V) -> bool {
        if self.1 {
            return self.contains_general(point);
        }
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

    fn contains_general(&self, point: V) -> bool {
        const DELTA: f64 = 2e-4;
        if self.0.is_empty() {
            return false;
        }
        let mut lo = V::splat(f64::INFINITY);
        let mut hi = V::splat(f64::NEG_INFINITY);
        for &v in self.0.iter().flat_map(|f| &f.vertices) {
            lo = lo.min(v);
            hi = hi.max(v);
        }
        if point.x > hi.x + DELTA
            || point.x < lo.x - DELTA
            || point.y > hi.y + DELTA
            || point.y < lo.y - DELTA
            || point.z > hi.z + DELTA
            || point.z < lo.z - DELTA
        {
            return false;
        }
        let vertices: Vec<V> = self
            .0
            .iter()
            .flat_map(|f| f.vertices.iter().copied())
            .collect();
        for face in &self.0 {
            let Some(origin) = face.vertices.first().copied() else {
                continue;
            };
            let d = |v: V| (v - origin).dot(face.normal);
            let mut has_in = false;
            let mut has_out = false;
            for &v in &vertices {
                let x = d(v);
                if x < -DELTA {
                    has_in = true;
                }
                if x > DELTA {
                    has_out = true;
                }
            }
            if has_in && has_out {
                continue;
            }
            if !has_in && !has_out {
                // Flat part: accept points in any of its coplanar faces.
                if d(point).abs() > DELTA {
                    return false;
                }
                return self.0.iter().any(|f| Self::polygon_contains(f, point));
            }
            if has_in && d(point) > DELTA {
                return false;
            }
        }
        true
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
    fn general_cut_preserves_hidden_edges() {
        let vertices = [
            V::new(-1., -1., -1.),
            V::new(1., -1., -1.),
            V::new(1., 1., -1.),
            V::new(-1., 1., -1.),
            V::new(-1., -1., 1.),
            V::new(1., -1., 1.),
            V::new(1., 1., 1.),
            V::new(-1., 1., 1.),
        ];
        let polygons = vec![
            (vec![4, 5, 6, 7], Some(0), vec![1, 2]),
            (vec![0, 1, 2, 3], Some(1), vec![]),
            (vec![0, 1, 5, 4], Some(2), vec![]),
            (vec![1, 2, 6, 5], Some(3), vec![]),
            (vec![2, 3, 7, 6], Some(4), vec![]),
            (vec![3, 0, 4, 7], Some(5), vec![]),
        ];
        let solid = Solid::general(&vertices, polygons).unwrap();
        assert_eq!(solid.0[0].hidden_edges, vec![1, 2]);
        let pieces = solid.split(V::ZERO, V::Z);
        assert_eq!(pieces.len(), 2);
        assert!(
            pieces.iter().any(|p| p
                .0
                .iter()
                .any(|f| f.sticker == Some(0) && !f.hidden_edges.is_empty())),
            "hidden edges lost: {:?}",
            pieces
                .iter()
                .map(|p| p
                    .0
                    .iter()
                    .filter(|f| f.sticker == Some(0))
                    .map(|f| f.hidden_edges.clone())
                    .collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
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
