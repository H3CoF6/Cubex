use super::*;
use ab_glyph::{Font, FontRef, ScaleFont, point};
use eframe::egui::Rect;
use tiny_skia::{FillRule, Paint, PathBuilder, PremultipliedColorU8, Stroke};

const DARK: [u8; 3] = [14, 26, 49];
const LIGHT: [u8; 3] = [255, 255, 255];
const CYAN: [u8; 3] = [89, 237, 255];

fn path(image: &mut Pixmap, points: &[Pos2], rgb: [u8; 3], width: f32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].x, points[0].y);
    for p in &points[1..] {
        pb.line_to(p.x, p.y);
    }
    if width == 0. {
        pb.close();
    }
    if let Some(p) = pb.finish() {
        if width > 0. {
            let stroke = Stroke {
                width,
                line_cap: tiny_skia::LineCap::Round,
                ..Default::default()
            };
            image.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        } else {
            image.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

pub(super) fn draw(
    image: &mut Pixmap,
    anchor: Pos2,
    name: &str,
    cw: Option<bool>,
    tangent: Vec2,
    occupied: &mut Vec<Rect>,
) {
    let size = image.width() as f32;
    let u = size / 512.;
    let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).unwrap();
    let font = font.as_scaled(24. * u);
    let w = name
        .chars()
        .map(|c| font.h_advance(font.glyph_id(c)))
        .sum::<f32>();
    let radius = (w * 0.5 + 6. * u).max(20. * u);
    let outer = radius + 3. * u;
    let clamp = |p: Pos2| {
        pos2(
            p.x.max(outer).min(size - outer),
            p.y.max(outer).min(size - outer),
        )
    };
    let mut center = clamp(anchor);
    for i in 0..32 {
        let rect = Rect::from_center_size(center, Vec2::splat(2. * outer));
        if !occupied.iter().any(|r| r.intersects(rect)) {
            occupied.push(rect);
            break;
        }
        center = clamp(anchor + Vec2::angled(i as f32 * 2.4) * (2.2 + i as f32 / 8.) * outer);
    }
    if center.distance(anchor) > outer {
        path(image, &[anchor, center], LIGHT, 5. * u);
        path(image, &[anchor, center], DARK, 2. * u);
    }
    let disk: Vec<_> = (0..64)
        .map(|i| center + Vec2::angled(i as f32 * std::f32::consts::TAU / 64.) * radius)
        .collect();
    path(image, &disk, DARK, 0.);
    path(image, &disk, LIGHT, 1.5 * u);
    let line = if let Some(cw) = cw {
        let s = if cw { 1. } else { -1. };
        (0..=24)
            .map(|i| {
                center + Vec2::angled(-1.57 + s * (i as f32 / 24. - 0.5) * 2.) * (radius - 5. * u)
            })
            .collect::<Vec<_>>()
    } else {
        let a = center - vec2(0., radius - 6. * u);
        let b = tangent.normalized() * 10. * u;
        vec![a - b, a + b]
    };
    path(image, &line, CYAN, 2.6 * u);
    let tip = *line.last().unwrap();
    let v = (tip - line[line.len() - 2]).normalized() * u;
    path(
        image,
        &[
            tip + v * 2.,
            tip - v * 5. + v.rot90() * 4.,
            tip - v * 5. - v.rot90() * 4.,
        ],
        CYAN,
        0.,
    );
    draw_text(image, center + vec2(0., 4. * u), name, 24. * u, LIGHT);
}

pub(super) fn letter(image: &mut Pixmap, center: Pos2, name: &str, height: f32) {
    draw_text(image, center, name, height, DARK);
}
fn draw_text(image: &mut Pixmap, center: Pos2, name: &str, height: f32, color: [u8; 3]) {
    let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).unwrap();
    let font = font.as_scaled(height);
    let w = name
        .chars()
        .map(|c| font.h_advance(font.glyph_id(c)))
        .sum::<f32>();
    let size = image.width();
    let mut x = center.x - w * 0.5;
    let y = center.y + 0.5 * (font.ascent() + font.descent());
    for c in name.chars() {
        let id = font.glyph_id(c);
        if let Some(g) = font.outline_glyph(id.with_scale_and_position(font.scale(), point(x, y))) {
            let origin = g.px_bounds().min;
            g.draw(|dx, dy, a| {
                let x = (origin.x + dx as f32) as u32;
                let y = (origin.y + dy as f32) as u32;
                if x < image.width() && y < image.height() {
                    let pixel = image.pixels()[(y * size + x) as usize];
                    let mut rgb = [pixel.red(), pixel.green(), pixel.blue()];
                    for (value, target) in rgb.iter_mut().zip(color) {
                        *value = (*value as f32 * (1. - a) + target as f32 * a) as u8;
                    }
                    let [r, g, b] = rgb;
                    image.pixels_mut()[(y * size + x) as usize] =
                        PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
                }
            });
        }
        x += font.h_advance(id);
    }
}
