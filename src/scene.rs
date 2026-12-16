//! Orthographic projection shared by the live wgpu canvas, picking and PNGs.
use cubex_core::{cube::Turn, geometry::Solid};
use eframe::egui::{Color32 as Color, Painter, Pos2, Shape, Stroke, Vec2, pos2, vec2};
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
    pub normal: V,
    pub center: V,
}
impl Hit {
    pub fn drag(self, cam: Camera, delta: Vec2) -> (Turn, Vec2) {
        // A tangent to the touched face determines the axis and direction.
        let (axis, v) = V::AXES
            .into_iter()
            .enumerate()
            .filter(|(_, a)| self.normal.dot(*a).abs() < 0.5)
            .map(|(i, a)| (i, cam.vector(a.cross(self.normal)).normalized()))
            .max_by(|(_, a), (_, b)| a.dot(delta).abs().total_cmp(&b.dot(delta).abs()))
            .unwrap();
        (
            Turn {
                axis,
                layer: self.center[axis].round() as i8,
                quarters: 1,
            },
            v,
        )
    }
}

struct Polygon {
    points: Vec<Pos2>,
    color: Color,
    hit: Option<Hit>,
}
pub struct Scene(Vec<Polygon>);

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
fn tint(color: Color, light: f64) -> Color {
    let [r, g, b, _] = color.to_array().map(|v| (v as f64 * light) as u8);
    Color::from_rgb(r, g, b)
}

impl Scene {
    pub fn new(
        parts: &[Solid],
        cam: Camera,
        origin: Pos2,
        scale: f32,
        preview: Option<(Turn, f64)>,
    ) -> Self {
        let view = cam.q.inverse() * V::Z;
        let mut ordered = Vec::new();
        for part in parts {
            let center = part.center();
            let mut rot = DQuat::IDENTITY;
            let mut slab = 0.;
            // A rotating layer stays inside its slab. Draw entire far slabs first,
            // then order the axis-aligned cubies in each slab by camera depth.
            if let Some((turn, angle)) = preview {
                slab = center[turn.axis].round() * view[turn.axis].signum();
                if turn.includes(center) {
                    rot = turn.rotation(angle);
                }
            }
            ordered.push((slab, (rot * center).dot(view), part, rot, center));
        }
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut faces = vec![];
        for (_, _, part, rot, center) in ordered {
            for f in &part.0 {
                let n = cam.q * (rot * f.normal);
                if n.z < 0.001 {
                    continue;
                }
                let points: Vec<_> = f
                    .vertices
                    .iter()
                    .map(|&p| origin + cam.vector(rot * p) * scale)
                    .collect();
                let brightness = (0.88 + 0.1 * n.y + 0.07 * n.z - 0.055 * n.x).clamp(0.76, 1.);
                let hit = Some(Hit {
                    normal: f.normal,
                    center,
                });
                faces.push(Polygon {
                    points: rounded(&points, 1.005, 0.045),
                    color: tint(Color::from_rgb(29, 35, 51), brightness),
                    hit,
                });
                if let Some(i) = f.sticker {
                    faces.push(Polygon {
                        points: rounded(&points, 0.921, 0.129),
                        color: tint(PALETTE[i], brightness),
                        hit: None,
                    });
                }
            }
        }
        Self(faces)
    }
    pub fn pick(&self, p: Pos2) -> Option<Hit> {
        self.0.iter().rev().find_map(|poly| {
            let hit = poly.hit?;
            let pts = &poly.points;
            let inside = pts.iter().zip(pts.iter().cycle().skip(1)).all(|(&a, &b)| {
                let v = b - a;
                v.x * (p.y - a.y) - v.y * (p.x - a.x) <= 0.01
            });
            inside.then_some(hit)
        })
    }
    pub fn draw(self, p: &Painter) {
        for poly in self.0 {
            p.add(Shape::convex_polygon(poly.points, poly.color, Stroke::NONE));
        }
    }
    pub fn png(&self, size: u32) -> Result<Vec<u8>, String> {
        let mut image = Pixmap::new(size, size).ok_or("Invalid image size")?;
        for poly in &self.0 {
            let mut path = PathBuilder::new();
            path.move_to(poly.points[0].x, poly.points[0].y);
            for p in &poly.points[1..] {
                path.line_to(p.x, p.y);
            }
            path.close();
            let mut paint = Paint::default();
            let [r, g, b, a] = poly.color.to_array();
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
        image.encode_png().map_err(|e| e.to_string())
    }
}
pub fn snapshot(parts: &[Solid], cam: Camera) -> Result<Vec<u8>, String> {
    const SIZE: u32 = 1600;
    let mid = SIZE as f32 / 2.;
    Scene::new(parts, cam, pos2(mid, mid), mid / 2.95, None).png(SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubex_core::{Puzzle, cube::Cube};
    #[test]
    fn pick_projected_centers_and_export() {
        let cube = Cube::default().observe();
        let cam = Camera::default();
        let scene = Scene::new(&cube, cam, pos2(200., 200.), 70., None);
        for n in V::AXES {
            let p = pos2(200., 200.) + cam.vector(n * 1.5) * 70.;
            let hit = scene.pick(p).unwrap();
            assert_eq!(hit.normal, n);
            assert_eq!(hit.center, n);
        }
        assert!(scene.pick(pos2(0., 0.)).is_none());
        let image = Pixmap::decode_png(&scene.png(400).unwrap()).unwrap();
        assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(image.pixel(200, 200).unwrap().alpha(), 255);
    }
}
