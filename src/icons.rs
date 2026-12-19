use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Cube,
    Bot,
    Flag,
    Sun,
    Moon,
    Gear,
    ChevronLeft,
    ChevronRight,
    Search,
    Shuffle,
    Reset,
    Plus,
    Trash,
    Edit,
    Upload,
    Check,
    Close,
    Stop,
    History,
    Grid,
    Tabs,
    Send,
    Lock,
}

const MOON: &[(f32, f32)] = &[
    (0.719, 0.394),
    (0.561, 0.599),
    (0.346, 0.744),
    (0.096, 0.814),
    (-0.163, 0.804),
    (-0.406, 0.713),
    (-0.608, 0.550),
    (-0.749, 0.333),
    (-0.816, 0.082),
    (-0.801, -0.176),
    (-0.706, -0.418),
    (-0.540, -0.617),
    (-0.320, -0.755),
    (-0.069, -0.817),
    (0.190, -0.798),
    (0.039, -0.737),
    (-0.092, -0.641),
    (-0.196, -0.516),
    (-0.266, -0.369),
    (-0.298, -0.210),
    (-0.290, -0.047),
    (-0.243, 0.108),
    (-0.159, 0.247),
    (-0.044, 0.362),
    (0.096, 0.445),
    (0.252, 0.491),
    (0.414, 0.498),
    (0.573, 0.465),
    (0.719, 0.394),
];

pub fn draw(p: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let s = size * 0.5;
    let pt = |x: f32, y: f32| center + vec2(x * s, y * s);
    let width = (size * 0.095).clamp(1.3, 1.8);
    let stroke = Stroke::new(width, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            stroke,
        ));
    };
    let closed = |pts: &[(f32, f32)]| {
        let mut v: Vec<Pos2> = pts.iter().map(|&(x, y)| pt(x, y)).collect();
        if let Some(&first) = v.first() {
            v.push(first);
        }
        p.add(Shape::line(v, stroke));
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(pt(x, y), r * s, color);
    };
    match icon {
        Icon::Cube => {
            closed(&[
                (0., -0.98),
                (0.85, -0.49),
                (0.85, 0.49),
                (0., 0.98),
                (-0.85, 0.49),
                (-0.85, -0.49),
            ]);
            line(&[(-0.85, -0.49), (0., 0.), (0.85, -0.49)]);
            line(&[(0., 0.), (0., 0.98)]);
        }
        Icon::Bot => {
            closed(&[(-0.68, -0.32), (0.68, -0.32), (0.68, 0.72), (-0.68, 0.72)]);
            line(&[(0., -0.32), (0., -0.78)]);
            dot(0., -0.84, 0.1);
            dot(-0.27, 0.12, 0.085);
            dot(0.27, 0.12, 0.085);
            line(&[(-0.2, 0.46), (0.2, 0.46)]);
            line(&[(-0.68, 0.1), (-0.86, 0.1)]);
            line(&[(0.68, 0.1), (0.86, 0.1)]);
        }
        Icon::Flag => {
            line(&[(-0.5, -0.88), (-0.5, 0.88)]);
            closed(&[
                (-0.5, -0.8),
                (0.75, -0.72),
                (0.45, -0.4),
                (0.75, -0.08),
                (-0.5, -0.16),
            ]);
        }
        Icon::Sun => {
            p.circle_stroke(center, 0.34 * s, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = a.sin_cos();
                line(&[(0.55 * cos, 0.55 * sin), (0.82 * cos, 0.82 * sin)]);
            }
        }
        Icon::Moon => line(MOON),
        Icon::Gear => {
            p.circle_stroke(center, 0.4 * s, stroke);
            p.circle_stroke(center, 0.15 * s, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = a.sin_cos();
                line(&[(0.5 * cos, 0.5 * sin), (0.78 * cos, 0.78 * sin)]);
            }
        }
        Icon::ChevronLeft => line(&[(0.3, -0.5), (-0.22, 0.), (0.3, 0.5)]),
        Icon::ChevronRight => line(&[(-0.3, -0.5), (0.22, 0.), (-0.3, 0.5)]),
        Icon::Search => {
            p.circle_stroke(pt(-0.16, -0.16), 0.46 * s, stroke);
            line(&[(0.22, 0.22), (0.72, 0.72)]);
        }
        Icon::Shuffle => {
            line(&[(-0.85, 0.55), (-0.5, 0.55), (0.4, -0.55), (0.82, -0.55)]);
            line(&[(-0.85, -0.55), (-0.5, -0.55), (-0.15, -0.1)]);
            line(&[(-0.15, 0.1), (0.2, 0.55), (0.82, 0.55)]);
            line(&[(0.55, -0.82), (0.88, -0.55), (0.55, -0.28)]);
            line(&[(0.55, 0.28), (0.88, 0.55), (0.55, 0.82)]);
        }
        Icon::Reset => {
            let r = 0.7;
            let a0 = -0.7_f32;
            let a1 = 3.9_f32;
            let steps = 26;
            let arc: Vec<(f32, f32)> = (0..=steps)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f32 / steps as f32;
                    (r * a.cos(), r * a.sin())
                })
                .collect();
            line(&arc);
            let (sin, cos) = a1.sin_cos();
            let end = (r * cos, r * sin);
            let tangent = (-sin, cos);
            let normal = (cos, sin);
            let back = |k: f32| {
                (
                    end.0 - tangent.0 * 0.34 + normal.0 * k,
                    end.1 - tangent.1 * 0.34 + normal.1 * k,
                )
            };
            let tip = (end.0 + tangent.0 * 0.08, end.1 + tangent.1 * 0.08);
            line(&[back(0.26), tip, back(-0.26)]);
        }
        Icon::Plus => {
            line(&[(-0.62, 0.), (0.62, 0.)]);
            line(&[(0., -0.62), (0., 0.62)]);
        }
        Icon::Trash => {
            line(&[(-0.75, -0.55), (0.75, -0.55)]);
            line(&[(-0.27, -0.55), (-0.27, -0.82), (0.27, -0.82), (0.27, -0.55)]);
            line(&[(-0.55, -0.55), (-0.46, 0.82), (0.46, 0.82), (0.55, -0.55)]);
            line(&[(-0.15, -0.26), (-0.12, 0.55)]);
            line(&[(0.15, -0.26), (0.12, 0.55)]);
        }
        Icon::Edit => {
            closed(&[
                (-0.64, 0.66),
                (-0.48, 0.18),
                (0.38, -0.68),
                (0.68, -0.38),
                (-0.18, 0.48),
            ]);
            line(&[(-0.48, 0.18), (-0.18, 0.48)]);
        }
        Icon::Upload => {
            line(&[(0., 0.3), (0., -0.72)]);
            line(&[(-0.42, -0.3), (0., -0.74), (0.42, -0.3)]);
            line(&[(-0.8, 0.2), (-0.8, 0.82), (0.8, 0.82), (0.8, 0.2)]);
        }
        Icon::Check => line(&[(-0.65, 0.05), (-0.2, 0.5), (0.68, -0.5)]),
        Icon::Close => {
            line(&[(-0.55, -0.55), (0.55, 0.55)]);
            line(&[(-0.55, 0.55), (0.55, -0.55)]);
        }
        Icon::Stop => {
            closed(&[(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]);
        }
        Icon::History => {
            let r = 0.7;
            let a0 = -0.5_f32;
            let a1 = 4.2_f32;
            let steps = 24;
            let arc: Vec<(f32, f32)> = (0..=steps)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f32 / steps as f32;
                    (r * a.cos(), r * a.sin())
                })
                .collect();
            line(&arc);
            line(&[(0., 0.), (0., -0.38)]);
            line(&[(0., 0.), (0.3, 0.16)]);
        }
        Icon::Grid => {
            for (x, y) in [(-0.6, -0.6), (0.6, -0.6), (-0.6, 0.6), (0.6, 0.6)] {
                closed(&[
                    (x - 0.28, y - 0.28),
                    (x + 0.28, y - 0.28),
                    (x + 0.28, y + 0.28),
                    (x - 0.28, y + 0.28),
                ]);
            }
        }
        Icon::Tabs => {
            line(&[(-0.85, -0.6), (-0.1, -0.6), (0.12, -0.32), (0.85, -0.32)]);
            closed(&[(-0.85, -0.6), (-0.85, 0.62), (0.85, 0.62), (0.85, -0.32)]);
        }
        Icon::Send => {
            line(&[
                (-0.8, 0.),
                (0.82, -0.68),
                (0.32, 0.78),
                (0.02, 0.06),
                (-0.8, 0.),
            ]);
            line(&[(0.02, 0.06), (0.82, -0.68)]);
        }
        Icon::Lock => {
            closed(&[(-0.56, -0.05), (0.56, -0.05), (0.56, 0.8), (-0.56, 0.8)]);
            let arc: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI - std::f32::consts::PI * i as f32 / 12.;
                    (0.36 * a.cos(), -0.05 + 0.36 * a.sin())
                })
                .collect();
            line(&arc);
        }
    }
}
