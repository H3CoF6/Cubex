//! Orthographic projection shared by the live wgpu canvas, picking and PNGs.
use crate::board::{Path, Surface};
use eframe::egui::epaint::tessellator::Path as FillPath;
use eframe::egui::{Color32 as Color, Mesh, Painter, Pos2, Shape, Vec2, vec2};
use glam::{DQuat, DVec3 as V};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

pub const PALETTE: [Color; 6] = [
    Color::from_rgb(247, 66, 75),
    Color::from_rgb(255, 143, 46),
    Color::from_rgb(255, 255, 255),
    Color::from_rgb(255, 211, 45),
    Color::from_rgb(16, 201, 143),
    Color::from_rgb(54, 129, 255),
];

#[derive(Clone, Copy)]
pub struct Camera {
    pub q: DQuat,
    pub zoom: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            q: DQuat::from_rotation_x(0.49) * DQuat::from_rotation_y(-0.63),
            zoom: 1.,
        }
    }
}
impl Camera {
    pub fn vector(self, v: V) -> Vec2 {
        let p = self.q * v;
        vec2(p.x as f32, -p.y as f32)
    }
    pub fn orbit(&mut self, delta: Vec2) {
        let r = DQuat::from_scaled_axis(V::new(delta.y as f64, delta.x as f64, 0.) * 0.009);
        self.q = (r * self.q).normalize();
    }
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub part: usize,
    pub sub: usize,
    pub normal: V,
    pub point: V,
}
impl Hit {
    /// Choose the rotation axis whose local velocity at the grabbed point best
    /// matches the drag direction. This works for off-axis and vertex-turning
    /// puzzles as well as slices of an ordinary cube.
    pub fn drag_axis(
        self,
        cam: Camera,
        delta: Vec2,
        axes: &[(usize, V, V)],
    ) -> Option<(usize, Vec2)> {
        let length = delta.length();
        if length < 1e-6 {
            return None;
        }
        axes.iter()
            .filter_map(|&(id, axis, pivot)| {
                let speed = cam.vector(axis.cross(self.point - pivot));
                let len = speed.length();
                if !len.is_finite() || len < 1e-6 {
                    return None;
                }
                let tangent = speed / len;
                let alignment = tangent.dot(delta) / length;
                Some((id, tangent, alignment.abs()))
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(id, tangent, _)| (id, tangent))
    }
}

struct Projected {
    vertices: Vec<V>,
    screen: Vec<Pos2>,
    bounds: eframe::egui::Rect,
    normal: V,
    hit: Hit,
    sticker: Option<usize>,
    hidden_edges: Vec<usize>,
    general: bool,
    trigram_rotation: Option<usize>,
}

impl Projected {
    // Clip this face to the viewing prism of the other. Only the depth
    // inside their common projection can determine which face is nearer.
    fn behind(&self, other: &Self, view: V) -> Option<bool> {
        let mut overlap = self.vertices.clone();
        let mut output = Vec::new();
        for (&a, &b) in other
            .vertices
            .iter()
            .zip(other.vertices.iter().cycle().skip(1))
        {
            let inward = view.cross(b - a);
            let mut prev = *overlap.last()?;
            let mut d = inward.dot(prev - a);
            output.clear();
            for &p in &overlap {
                let next = inward.dot(p - a);
                if (d > 0.) != (next > 0.) {
                    output.push(prev.lerp(p, d / (d - next)));
                }
                if next > 0. {
                    output.push(p);
                }
                prev = p;
                d = next;
            }
            std::mem::swap(&mut output, &mut overlap);
        }
        let first = *overlap.first()?;
        let area = overlap[1..]
            .windows(2)
            .map(|w| view.dot((w[0] - first).cross(w[1] - first)))
            .sum::<f64>();
        if area <= 1e-10 {
            return None;
        }
        let center = overlap.iter().sum::<V>() / overlap.len() as f64;
        Some(other.normal.dot(center - other.vertices[0]) <= 1e-8)
    }
}

fn draw_order(faces: &[Projected], view: V) -> Vec<usize> {
    let mut pending = vec![0usize; faces.len()];
    let mut above = vec![vec![]; faces.len()];
    for (i, a) in faces.iter().enumerate() {
        for (j, b) in faces[..i].iter().enumerate() {
            if !a.bounds.intersects(b.bounds) {
                continue;
            }
            let Some(behind) = a.behind(b, view) else {
                continue;
            };
            let (back, front) = if behind { (i, j) } else { (j, i) };
            above[back].push(front);
            pending[front] += 1;
        }
    }
    let mut done = vec![false; faces.len()];
    let mut order = vec![];
    while order.len() < faces.len() {
        // Break any cyclic overlap deterministically.
        let i = (0..faces.len())
            .filter(|&i| !done[i])
            .min_by_key(|&i| pending[i])
            .unwrap();
        done[i] = true;
        order.push(i);
        for &j in &above[i] {
            pending[j] -= 1;
        }
    }
    order
}

#[derive(Clone, Copy)]
pub struct RenderStyle {
    /// How prominent puzzle cut lines are: 0 is a hairline, 1 is thick.
    pub cut_lines: f32,
}
impl Default for RenderStyle {
    fn default() -> Self {
        Self { cut_lines: 0.5 }
    }
}

struct Polygon {
    points: Vec<Pos2>,
    color: Color,
    hit: Option<Hit>,
    // Feathering both sides of a shared triangle edge lets the background through.
    anti_alias: bool,
}
pub struct Scene(Vec<Polygon>, Camera, Pos2, f32);

// Limit the antialiasing fringe to one physical pixel. The default epaint
// miter grows without bound when an edge-on face folds back on itself.
fn face_path(path: &mut FillPath, points: &[Pos2]) {
    path.clear();
    if points.len() < 3 {
        return;
    }
    let mut prev = (points[0] - points[points.len() - 1]).normalized().rot90();
    for (&p, &q) in points.iter().zip(points.iter().cycle().skip(1)) {
        let next = (q - p).normalized().rot90();
        let normal = (prev + next) * 0.5;
        path.add_point(p, normal / normal.length_sq().max(0.25));
        prev = next;
    }
}

/// Split a simple screen-space polygon (possibly concave) into triangles.
fn triangulate(points: &[Pos2]) -> Vec<Vec<Pos2>> {
    let n = points.len();
    if n < 3 {
        return vec![];
    }
    if n == 3 {
        return vec![points.to_vec()];
    }
    let area = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum::<f32>();
    let sign = if area >= 0. { 1. } else { -1. };
    let cross = |a: Pos2, b: Pos2, c: Pos2| {
        sign * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x))
    };
    let mut remaining: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while remaining.len() > 3 && guard < n * n {
        guard += 1;
        let m = remaining.len();
        let mut clipped = false;
        for i in 0..m {
            let ia = remaining[(i + m - 1) % m];
            let ib = remaining[i];
            let ic = remaining[(i + 1) % m];
            let (a, b, c) = (points[ia], points[ib], points[ic]);
            if cross(a, b, c) <= 1e-6 {
                continue;
            }
            let contains = remaining.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = points[j];
                cross(a, b, p) >= -1e-5
                    && cross(b, c, p) >= -1e-5
                    && cross(c, a, p) >= -1e-5
            });
            if !contains {
                out.push(vec![a, b, c]);
                remaining.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if remaining.len() == 3 {
        out.push(remaining.iter().map(|&i| points[i]).collect());
    } else if remaining.len() > 3 {
        let first = points[remaining[0]];
        for pair in remaining[1..].windows(2) {
            out.push(vec![first, points[pair[0]], points[pair[1]]]);
        }
    }
    out
}

fn rounded(points: &[Pos2], scale: f32, r: f32) -> Vec<Pos2> {
    let center = (points
        .iter()
        .map(|p| p.to_vec2())
        .fold(Vec2::ZERO, |a, b| a + b)
        / points.len() as f32)
        .to_pos2();
    let mut path = Vec::new();
    let len = points.len();
    for (i, &b) in points.iter().enumerate() {
        let a = b.lerp(points[(i + len - 1) % len], r);
        let c = b.lerp(points[(i + 1) % len], r);
        for j in 0..=5 {
            let t = j as f32 / 5.;
            path.push(center.lerp(a.lerp(b, t).lerp(b.lerp(c, t), t), scale));
        }
    }
    path
}
// On a parallelogram, inset only the outlined sides. Let adjacent
// tiles overlap slightly across hidden edges to cover antialiasing.
fn joined_tile(points: &[Pos2], hidden: &[usize], border: f32) -> Vec<Pos2> {
    let mut path = Vec::new();
    for (i, &corner) in points.iter().enumerate() {
        let prev = (i + 3) % 4;
        let u = points[(i + 1) % 4] - corner;
        let v = points[prev] - corner;
        let area = (u.x * v.y - u.y * v.x).abs();
        let inset = |edge, length: f32| {
            if hidden.contains(&edge) {
                -(length / area).min(0.08)
            } else {
                border / 2.
            }
        };
        let p = corner + u * inset(prev, v.length()) + v * inset(i, u.length());
        if hidden.contains(&prev) || hidden.contains(&i) {
            path.push(p);
        } else {
            for j in 0..=5 {
                let t = j as f32 / 5.;
                path.push(p + (v * (1. - t).powi(2) + u * t.powi(2)) * 0.119);
            }
        }
    }
    path
}

fn tint(color: Color, light: f64) -> Color {
    let [r, g, b, _] = color.to_array().map(|v| (v as f64 * light) as u8);
    Color::from_rgb(r, g, b)
}

// Draw the eight trigrams in face coordinates so they follow the piece
// through previews, turns and changes of viewing angle.
fn trigrams(out: &mut Vec<Polygon>, pts: &[Pos2], rotation: usize, ink: Color) {
    let center = pts[0].lerp(pts[4], 0.5);
    for (i, bits) in [7, 3, 5, 1, 0, 4, 2, 6].into_iter().enumerate() {
        let a = pts[(rotation + i) % 8];
        let b = pts[(rotation + i + 1) % 8];
        let at = |s, t| center.lerp(a.lerp(b, s), t);
        for j in 0..3 {
            let r = 0.42 + 0.174 * j as f32;
            let mut bar = |x, y| {
                out.push(Polygon {
                    points: vec![at(x, r), at(x, r + 0.089), at(y, r + 0.089), at(y, r)],
                    color: ink,
                    hit: None,
                    anti_alias: true,
                })
            };
            if bits & (1 << j) != 0 {
                bar(0.09, 0.91);
            } else {
                bar(0.09, 0.41);
                bar(0.59, 0.91);
            }
        }
    }
}

/// Scale source coordinates so the puzzle's outermost vertex matches the
/// classic 3x3 footprint regardless of the imported model's units.
pub fn fit_unit(parts: &[Surface], base: f32) -> f32 {
    let target = 1.5 * 3.0_f64.sqrt();
    let radius = parts
        .iter()
        .flat_map(|surface| &surface.solid.0)
        .flat_map(|face| &face.vertices)
        .map(|v| v.length())
        .fold(0., f64::max);
    if radius.is_finite() && radius > 1e-9 {
        base * (target / radius) as f32
    } else {
        base
    }
}

impl Scene {
    pub fn new(
        parts: &[Surface],
        cam: Camera,
        origin: Pos2,
        scale: f32,
        preview: Option<&(Path, f64)>,
        palette: &[Color],
    ) -> Self {
        Self::new_with_style(
            parts,
            cam,
            origin,
            scale,
            preview,
            palette,
            RenderStyle::default(),
        )
    }

    pub fn new_with_style(
        parts: &[Surface],
        cam: Camera,
        origin: Pos2,
        scale: f32,
        preview: Option<&(Path, f64)>,
        palette: &[Color],
        style: RenderStyle,
    ) -> Self {
        let cut = style.cut_lines.clamp(0., 1.);
        let sticker_scale = 0.975 - 0.108 * cut;
        let border = 1. - sticker_scale;
        let mut projected = vec![];
        for surface in parts {
            let (rot, pivot) = match preview {
                Some((path, angle)) if path.moving.contains(&surface.part) => {
                    (DQuat::from_axis_angle(path.axis, *angle), path.pivot)
                }
                _ => (DQuat::IDENTITY, V::ZERO),
            };
            for f in &surface.solid.0 {
                let normal = rot * f.normal;
                let back = (cam.q * normal).z < 0.001;
                if back && !(preview.is_some() && surface.double_sided) {
                    continue;
                }
                let vertices: Vec<_> = f
                    .vertices
                    .iter()
                    .map(|&v| pivot + rot * (v - pivot))
                    .collect();
                let center = vertices.iter().sum::<V>() / vertices.len() as f64;
                let screen: Vec<_> = vertices
                    .iter()
                    .map(|&v| origin + cam.vector(v) * scale)
                    .collect();
                let normal = if back { -normal } else { normal };
                projected.push(Projected {
                    bounds: eframe::egui::Rect::from_points(&screen),
                    screen,
                    vertices,
                    normal,
                    hit: Hit {
                        part: surface.part,
                        sub: surface.sub,
                        normal,
                        point: center,
                    },
                    sticker: if back { None } else { f.sticker },
                    hidden_edges: if back { vec![] } else { f.hidden_edges.clone() },
                    general: surface.solid.1,
                    trigram_rotation: surface.trigram_rotation,
                });
            }
        }
        let mut faces = vec![];
        let order = if preview.is_some() && parts.iter().all(|surface| surface.double_sided) {
            let mut order: Vec<_> = (0..projected.len()).collect();
            order.sort_by(|&a, &b| {
                let depth = |face: &Projected| {
                    face.vertices
                        .iter()
                        .map(|&v| (cam.q * v).z)
                        .sum::<f64>()
                        / face.vertices.len() as f64
                };
                depth(&projected[a]).total_cmp(&depth(&projected[b]))
            });
            order
        } else {
            draw_order(&projected, cam.q.inverse() * V::Z)
        };
        for i in order {
            let face = &projected[i];
            let n = cam.q * face.normal;
            let brightness = (0.88 + 0.1 * n.y + 0.07 * n.z - 0.055 * n.x).clamp(0.76, 1.);
            let plastic = tint(Color::from_rgb(29, 35, 51), brightness);
            let sticker = face.sticker.and_then(|id| palette.get(id));
            if face.general {
                for tri in triangulate(&face.screen) {
                    faces.push(Polygon {
                        points: tri,
                        color: sticker.map_or(plastic, |&color| tint(color, brightness)),
                        hit: Some(face.hit),
                        anti_alias: false,
                    });
                }
                if sticker.is_some() {
                    let center = origin + cam.vector(face.hit.point) * scale;
                    for (i, &a) in face.screen.iter().enumerate() {
                        if face.hidden_edges.contains(&i) {
                            continue;
                        }
                        let b = face.screen[(i + 1) % face.screen.len()];
                        faces.push(Polygon {
                            points: vec![a, b, b.lerp(center, border), a.lerp(center, border)],
                            color: plastic,
                            hit: None,
                            anti_alias: true,
                        });
                    }
                }
                continue;
            }
            if !face.hidden_edges.is_empty() {
                // Fill up to the shared seams. Draw only the visible strips
                // so adjacent cylinder facets don't acquire vertical borders.
                let pts = &face.screen;
                let v = &face.vertices;
                if let Some(&color) = sticker
                    && v.len() == 4
                    && (v[0] + v[2]).distance(v[1] + v[3]) < 1e-9
                {
                    faces.push(Polygon {
                        points: pts.clone(),
                        color: plastic,
                        hit: Some(face.hit),
                        anti_alias: true,
                    });
                    faces.push(Polygon {
                        points: joined_tile(pts, &face.hidden_edges, border),
                        color: tint(color, brightness),
                        hit: None,
                        anti_alias: true,
                    });
                    continue;
                }
                faces.push(Polygon {
                    points: pts.clone(),
                    color: sticker.map_or(plastic, |&color| tint(color, brightness)),
                    hit: Some(face.hit),
                    anti_alias: true,
                });
                if sticker.is_some() {
                    let center = origin + cam.vector(face.hit.point) * scale;
                    for (i, &a) in pts.iter().enumerate() {
                        if !face.hidden_edges.contains(&i) {
                            let b = pts[(i + 1) % pts.len()];
                            faces.push(Polygon {
                                points: vec![a, b, b.lerp(center, border), a.lerp(center, border)],
                                color: plastic,
                                hit: None,
                                anti_alias: true,
                            });
                        }
                    }
                }
                continue;
            }
            faces.push(Polygon {
                points: rounded(&face.screen, 1.005, 0.045),
                color: plastic,
                hit: Some(face.hit),
                anti_alias: true,
            });
            if let Some(&color) = sticker {
                faces.push(Polygon {
                    points: rounded(&face.screen, sticker_scale, 0.129),
                    color: tint(color, brightness),
                    hit: None,
                    anti_alias: true,
                });
                if let Some(rotation) = face.trigram_rotation
                    && face.screen.len() == 8
                {
                    trigrams(&mut faces, &face.screen, rotation, Color::BLACK);
                }
            }
        }
        Self(faces, cam, origin, scale)
    }
    fn on_plane(&self, hit: Hit, p: Pos2) -> V {
        // Intersect the orthographic picking ray with the actual face plane.
        let delta = (p - self.2) / self.3;
        let camera = self.1.q.inverse();
        let start = camera * V::new(delta.x as f64, -delta.y as f64, 0.);
        let ray = camera * V::Z;
        let depth = (hit.point - start).dot(hit.normal) / ray.dot(hit.normal);
        start + depth * ray
    }
    pub fn pick(&self, p: Pos2) -> Option<Hit> {
        self.0.iter().rev().find_map(|poly| {
            let hit = poly.hit?;
            let pts = &poly.points;
            let (mut pos, mut neg) = (false, false);
            for (&a, &b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                let v = b - a;
                let c = v.x * (p.y - a.y) - v.y * (p.x - a.x);
                if c > 0.01 {
                    pos = true;
                } else if c < -0.01 {
                    neg = true;
                }
            }
            let inside = !(pos && neg);
            inside.then(|| Hit {
                point: self.on_plane(hit, p),
                ..hit
            })
        })
    }
    pub fn draw(self, p: &Painter, selected: Option<usize>) {
        let feather = 1. / p.ctx().pixels_per_point();
        p.add(Shape::mesh(self.mesh(feather, selected)));
    }
    fn mesh(self, feather: f32, selected: Option<usize>) -> Mesh {
        let mut mesh = Mesh::default();
        let mut path = FillPath::default();
        for poly in self.0 {
            let color = if poly.hit.is_some_and(|h| Some(h.part) == selected) {
                Color::from_rgb(105, 180, 255)
            } else {
                poly.color
            };
            face_path(&mut path, &poly.points);
            path.fill(if poly.anti_alias { feather } else { 0. }, color, &mut mesh);
        }
        mesh
    }
    pub fn png(&self, size: u32) -> Result<Vec<u8>, String> {
        self.raster(size)?.encode_png().map_err(|e| e.to_string())
    }
    pub fn raster(&self, size: u32) -> Result<Pixmap, String> {
        self.raster_grip(size, None)
    }

    /// Clip the visible face at the requested planes. This also handles a
    /// cut running right through one large sticker on a bandaged puzzle.
    pub(crate) fn raster_grip(
        &self,
        size: u32,
        grip: Option<&cubex_core::assembly::Grip>,
    ) -> Result<Pixmap, String> {
        let mut image = Pixmap::new(size, size).ok_or("Invalid image size")?;
        let mut face = None;
        for poly in &self.0 {
            // Each face starts with its pick polygon, followed by its decals.
            if poly.hit.is_some() {
                face = poly.hit;
            }
            if let (Some(g), Some(hit)) = (grip, face) {
                let distance = |p| (self.on_plane(hit, p) - g.pivot).dot(g.axis);
                if !g.bands.iter().any(|&(lo, hi)| {
                    poly.points.iter().all(|&p| {
                        let d = distance(p);
                        d >= lo - 1e-7 && d <= hi + 1e-7
                    })
                }) {
                    fill(
                        &mut image,
                        &poly.points,
                        tint(poly.color, 0.28),
                        poly.anti_alias,
                    );
                    for &(lo, hi) in &g.bands {
                        let mut points = poly.points.clone();
                        if lo.is_finite() {
                            points = clip(&points, |p| distance(p) - lo);
                        }
                        if hi.is_finite() {
                            points = clip(&points, |p| hi - distance(p));
                        }
                        fill(&mut image, &points, poly.color, poly.anti_alias);
                    }
                    continue;
                }
            }
            fill(&mut image, &poly.points, poly.color, poly.anti_alias);
        }
        Ok(image)
    }
}

fn fill(image: &mut Pixmap, points: &[Pos2], color: Color, anti_alias: bool) {
    if points.len() < 3 {
        return;
    }
    let mut path = PathBuilder::new();
    path.move_to(points[0].x, points[0].y);
    for p in &points[1..] {
        path.line_to(p.x, p.y);
    }
    path.close();
    let mut paint = Paint {
        anti_alias,
        ..Paint::default()
    };
    let [r, g, b, a] = color.to_array();
    paint.set_color_rgba8(r, g, b, a);
    if let Some(path) = path.finish() {
        image.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

// Intersect a convex screen polygon with one half of a layer plane.
fn clip(points: &[Pos2], distance: impl Fn(Pos2) -> f64) -> Vec<Pos2> {
    let mut clipped = Vec::new();
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let (d, e) = (distance(a), distance(b));
        if (d >= 0.) != (e >= 0.) {
            clipped.push(a.lerp(b, (d / (d - e)) as f32));
        }
        if e >= 0. {
            clipped.push(b);
        }
    }
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubex_core::Puzzle;
    use eframe::egui::pos2;

    #[test]
    fn edge_on_faces_keep_their_fringe_inside_one_pixel() {
        for height in [0., 0.01, 0.5] {
            let points = [pos2(0., 0.), pos2(100., 0.), pos2(50., height)];
            let mut path = FillPath::default();
            face_path(&mut path, &points);
            let mut mesh = Mesh::default();
            path.fill(1., Color::WHITE, &mut mesh);
            assert!(!mesh.indices.is_empty());
            for v in mesh.vertices {
                assert!(points.iter().any(|p| p.distance(v.pos) <= 1.001));
            }
        }
    }

    #[test]
    fn general_face_has_no_translucent_diagonals() {
        let mut solid = cubex_core::geometry::Solid::cube(1.);
        solid.1 = true;
        solid.0[4].hidden_edges = vec![0, 1, 2, 3];
        let parts = [Surface {
            part: 7,
            trigram_rotation: None,
            sub: 0,
            solid,
            double_sided: false,
        }];
        let cam = Camera {
            q: DQuat::IDENTITY,
            zoom: 1.,
        };
        let scene = Scene::new(&parts, cam, pos2(100., 100.), 80., None, &PALETTE);
        let image = scene.raster(200).unwrap();
        let mut min_alpha = 255;
        for y in 40..160 {
            for x in 40..160 {
                min_alpha = min_alpha.min(image.pixel(x, y).unwrap().alpha());
            }
        }
        assert_eq!(min_alpha, 255);

        // With the border hidden, the live mesh should be opaque throughout.
        let mesh = scene.mesh(1., None);
        assert!(!mesh.indices.is_empty());
        assert!(mesh.vertices.iter().all(|v| v.color.a() == 255));
    }

    #[test]
    fn hidden_edges_keep_the_fill_and_pick_target() {
        let mut solid = cubex_core::geometry::Solid::cube(1.);
        solid.0[4].hidden_edges = vec![0, 2];
        let parts = [Surface {
            part: 7,
            trigram_rotation: None,
            sub: 0,
            solid,
            double_sided: false,
        }];
        let cam = Camera {
            q: DQuat::IDENTITY,
            zoom: 1.,
        };
        let scene = Scene::new(&parts, cam, pos2(100., 100.), 80., None, &PALETTE);
        assert_eq!(scene.0.len(), 2);
        assert_eq!(scene.pick(pos2(100., 21.)).unwrap().part, 7);
        let image = Pixmap::decode_png(&scene.png(200).unwrap()).unwrap();
        assert_eq!(image.pixel(100, 21), image.pixel(100, 100));
        assert_ne!(image.pixel(21, 100), image.pixel(100, 100));
    }

    #[test]
    fn cut_line_style_changes_sticker_border() {
        let cube = crate::Board::load(0).observe();
        let cam = Camera::default();
        let origin = pos2(160., 160.);
        let scale = 50.;
        let probe = cube
            .iter()
            .flat_map(|surface| surface.solid.0.iter())
            .find_map(|face| {
                if face.sticker.is_none()
                    || face.vertices.len() != 4
                    || (cam.q * face.normal).z < 0.3
                {
                    return None;
                }
                let center = face.vertices.iter().sum::<V>() / face.vertices.len() as f64;
                let edge = (face.vertices[0] + face.vertices[1]) / 2.;
                let point = edge.lerp(center, 0.04);
                Some(origin + cam.vector(point) * scale)
            })
            .unwrap();
        let style = |cut_lines| RenderStyle { cut_lines };
        let thin = Scene::new_with_style(&cube, cam, origin, scale, None, &PALETTE, style(0.));
        let thick = Scene::new_with_style(&cube, cam, origin, scale, None, &PALETTE, style(1.));
        let thin = Pixmap::decode_png(&thin.png(320).unwrap()).unwrap();
        let thick = Pixmap::decode_png(&thick.png(320).unwrap()).unwrap();
        assert_ne!(
            thin.pixel(probe.x as u32, probe.y as u32),
            thick.pixel(probe.x as u32, probe.y as u32)
        );
    }

    #[test]
    fn pick_projected_centers_and_export() {
        let cube = crate::Board::load(0).observe();
        let cam = Camera::default();
        let scene = Scene::new(&cube, cam, pos2(200., 200.), 70., None, &PALETTE);
        for n in V::AXES {
            let p = pos2(200., 200.) + cam.vector(n * 1.5) * 70.;
            let hit = scene.pick(p).unwrap();
            assert_eq!(hit.normal, n);
            assert!(hit.point.distance(n * 1.5) < 1e-5);
        }
        assert!(scene.pick(pos2(0., 0.)).is_none());
        let image = Pixmap::decode_png(&scene.png(400).unwrap()).unwrap();
        assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(image.pixel(200, 200).unwrap().alpha(), 255);
    }
}
