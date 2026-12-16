use super::*;
use egui::{Color32 as C, *};
use scene::Scene;
use std::f64::consts::FRAC_PI_2;

const INK: C = C::from_rgb(26, 37, 61);
const GRAY: C = C::from_rgb(100, 115, 141);
const LINE: C = C::from_rgb(222, 228, 239);
const BLUE: C = C::from_rgb(58, 94, 229);
const SOFT: C = C::from_rgb(234, 240, 255);
const PAPER: C = C::from_rgb(245, 248, 253);

pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        "cubex-cn".into(),
        FontData::from_static(include_bytes!("../assets/cubex-cn.otf")).into(),
    );
    defs.families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .push("cubex-cn".into());
    ctx.set_fonts(defs);
    ctx.set_visuals(Visuals::light());
}
fn label(p: &Painter, at: Pos2, a: Align2, s: impl ToString, size: f32, c: C) {
    p.text(at, a, s, FontId::proportional(size), c);
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn box_at(p: &Painter, r: Rect, radius: u8, c: C, border: C) {
    p.rect(
        r,
        radius,
        c,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
}
fn logo(p: &Painter, at: Pos2) {
    let point = |x: f32, y: f32| at + vec2(x, y);
    for (color, pts) in [
        (
            C::from_rgb(116, 161, 255),
            [(0., -16.), (15., -8.), (0., 0.), (-15., -8.)],
        ),
        (BLUE, [(-15., -6.), (-1., 1.5), (-1., 17.), (-15., 9.)]),
        (
            C::from_rgb(34, 55, 153),
            [(1., 1.5), (15., -6.), (15., 9.), (1., 17.)],
        ),
    ] {
        p.add(Shape::convex_polygon(
            pts.map(|(x, y)| point(x, y)).to_vec(),
            color,
            Stroke::NONE,
        ));
    }
}
fn glyph(p: &Painter, at: Pos2, kind: &str, c: C) {
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at + vec2(x, y)).collect(),
            Stroke::new(1.7_f32, c),
        ));
    };
    match kind {
        "导出 PNG" => {
            line(&[(0., -8.), (0., 3.)]);
            line(&[(-4., -1.), (0., 3.), (4., -1.)]);
            line(&[(-7., 2.), (-7., 7.), (7., 7.), (7., 2.)]);
        }
        "打乱" => {
            line(&[(-8., 5.), (-5., 5.), (4., -5.), (8., -5.)]);
            line(&[(-8., -5.), (-5., -5.), (-2., -2.)]);
            line(&[(2., 2.), (5., 5.), (8., 5.)]);
            for y in [-5., 5.] {
                line(&[(5., y - 3.), (8., y), (5., y + 3.)]);
            }
        }
        "撤销" | "重做" => {
            let a = if kind == "撤销" { 1. } else { -1. };
            line(&[
                (7. * a, 6.),
                (7. * a, 1.),
                (5. * a, -2.),
                (2. * a, -3.),
                (-7. * a, -3.),
            ]);
            line(&[(-2. * a, -8.), (-7. * a, -3.), (-2. * a, 2.)]);
        }
        _ => {
            let pts: Vec<_> = (0..25)
                .map(|i| {
                    let angle = -2.8 + i as f32 * 0.22;
                    (7. * angle.cos(), 7. * angle.sin())
                })
                .collect();
            line(&pts);
            line(&[(-7., -8.), (-7., -2.), (-1., -2.)]);
        }
    }
}
fn button(ui: &mut Ui, r: Rect, s: &str, primary: bool, enabled: bool) -> bool {
    let response = ui.interact(
        r,
        ui.id().with((r.min.x as i32, r.min.y as i32)),
        Sense::click(),
    );
    let hovered = enabled && response.hovered();
    let (bg, fg) = if !enabled {
        (PAPER, C::from_gray(163))
    } else if primary {
        (
            if hovered {
                C::from_rgb(41, 73, 197)
            } else {
                BLUE
            },
            C::WHITE,
        )
    } else if hovered {
        (SOFT, BLUE)
    } else {
        (C::WHITE, INK)
    };
    let p = ui.painter();
    box_at(p, r, 9, bg, if primary { bg } else { LINE });
    let icon = matches!(
        s,
        "导出 PNG" | "打乱" | "复原" | "撤销" | "重做" | "视角归位"
    );
    if icon {
        glyph(
            p,
            r.center()
                - vec2(
                    if s == "导出 PNG" {
                        35.
                    } else if s == "视角归位" {
                        31.
                    } else {
                        21.
                    },
                    0.,
                ),
            s,
            fg,
        );
    }
    label(
        p,
        r.center() + vec2(if icon { 12. } else { 0. }, -1.),
        Align2::CENTER_CENTER,
        s,
        if icon { 14. } else { 17. },
        fg,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    enabled && response.clicked()
}

impl Cubex {
    fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, C::WHITE);
        p.vline(r.left(), r.y_range(), Stroke::new(1.0_f32, LINE));
        let x = r.left() + 22.;
        let w = r.width() - 44.;
        let y = r.top() + 24.;
        let pair = |y: f32, i: f32| rect(x + i * (w + 10.) / 2., y, (w - 10.) / 2., 40.);
        if button(ui, pair(y, 0.), "打乱", true, true) {
            self.scramble()
        }
        if button(ui, pair(y, 1.), "复原", false, true) {
            self.reset()
        }
        let y = y + 81.;
        label(&p, pos2(x, y), Align2::LEFT_CENTER, "转动面", 16., INK);
        label(
            &p,
            pos2(x + w, y),
            Align2::RIGHT_CENTER,
            "Shift  逆转",
            13.,
            GRAY,
        );
        let pitch = (w + 6.) / 6.;
        for (i, name) in ["R", "L", "U", "D", "F", "B"].iter().enumerate() {
            let left = x + i as f32 * pitch;
            for row in 0..2 {
                let s = format!("{}{}", name, if row == 0 { "" } else { "'" });
                let b = rect(left, y + 21. + row as f32 * 45., pitch - 6., 39.);
                if button(ui, b, &s, false, true) {
                    self.queue
                        .push_back(Command::Move(Turn::parse(&s).unwrap()));
                }
            }
        }
        let y = y + 133.;
        p.hline(x..=x + w, y, Stroke::new(1.0_f32, LINE));
        label(
            &p,
            pos2(x, y + 31.),
            Align2::LEFT_CENTER,
            "转动记录",
            16.,
            INK,
        );
        label(
            &p,
            pos2(x + w, y + 31.),
            Align2::RIGHT_CENTER,
            format!("{} 步", self.moves.len()),
            14.,
            BLUE,
        );
        let bottom = r.bottom() - 64.;
        let area = Rect::from_min_max(pos2(x, y + 57.), pos2(x + w, bottom - 16.));
        if self.moves.is_empty() {
            let at = area.center() - vec2(0., 21.);
            for i in 0..3 {
                box_at(
                    &p,
                    Rect::from_center_size(at + vec2((i - 1) as f32 * 23., 0.), vec2(18., 22.)),
                    5,
                    PAPER,
                    LINE,
                );
            }
            label(
                &p,
                at + vec2(0., 36.),
                Align2::CENTER_CENTER,
                "转动魔方后，步骤会显示在这里",
                13.,
                GRAY,
            );
        } else {
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .max_height(area.height())
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(6., 7.);
                        ui.horizontal_wrapped(|ui| {
                            for (i, t) in self.moves.iter().enumerate() {
                                let active = i + 1 == self.moves.len();
                                let (b, _) =
                                    ui.allocate_exact_size(vec2(pitch - 7., 31.), Sense::hover());
                                ui.painter()
                                    .rect_filled(b, 6, if active { SOFT } else { PAPER });
                                label(
                                    ui.painter(),
                                    b.center(),
                                    Align2::CENTER_CENTER,
                                    t,
                                    15.,
                                    if active { BLUE } else { INK },
                                );
                            }
                        });
                    });
            });
        }
        if button(ui, pair(bottom, 0.), "撤销", false, !self.moves.is_empty()) {
            self.queue.push_back(Command::Undo);
        }
        if button(ui, pair(bottom, 1.), "重做", false, !self.undone.is_empty()) {
            self.queue.push_back(Command::Redo);
        }
    }

    fn viewport(&mut self, ui: &mut Ui, r: Rect, now: f64) {
        let p = ui.painter().with_clip_rect(r);
        let area = Rect::from_min_max(r.min + vec2(0., 9.), r.max - vec2(0., 98.));
        let center = area.center() + vec2(0., 10.);
        let stage = p.with_clip_rect(area);
        let parts = self.session.observe();
        if area.contains(ui.input(|i| i.pointer.hover_pos().unwrap_or(Pos2::ZERO))) {
            self.cam.zoom *= ui.input(|i| (i.smooth_scroll_delta.y * 0.0025).exp());
        }
        self.cam.zoom = self.cam.zoom.clamp(0.55, 1.5);
        let scale = (area.width() * 0.82).min(area.height()) / 5.94 * self.cam.zoom;
        let ptr = ui.input(|i| i.pointer.clone());
        if let Some(pos) = ptr.interact_pos() {
            if area.contains(pos)
                && ptr.any_pressed()
                && self.animation.is_none()
                && self.drag.is_none()
            {
                let hit = if ptr.primary_down() {
                    Scene::new(&parts, self.cam, center, scale, None).pick(pos)
                } else {
                    None
                };
                self.drag = Some(Drag {
                    start: pos,
                    hit,
                    locked: None,
                });
            }
            if let Some(d) = &mut self.drag {
                let delta = pos - d.start;
                if let Some(hit) = d.hit {
                    if delta.length() > 6. || d.locked.is_some() {
                        let (turn, tangent) =
                            *d.locked.get_or_insert_with(|| hit.drag(self.cam, delta));
                        let angle =
                            (delta.dot(tangent) / (scale * 1.25)).clamp(-1., 1.) as f64 * FRAC_PI_2;
                        self.preview = Some((turn, angle));
                    }
                } else {
                    self.cam.orbit(delta);
                    d.start = pos;
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if area.contains(pos) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        if !ptr.any_down()
            && self.drag.take().is_some()
            && let Some((mut t, angle)) = self.preview
        {
            t.quarters = if angle.abs() > 0.43 {
                angle.signum() as i8
            } else {
                0
            };
            self.animate(Command::Move(t), angle, now);
        }
        for i in 0..18 {
            let a = 1. - i as f32 / 22.;
            stage.add(Shape::ellipse_filled(
                center + vec2(0., scale * 2.37),
                vec2(scale * 1.8 * a, scale * 0.23 * a),
                C::from_black_alpha(2),
            ));
        }
        Scene::new(&parts, self.cam, center, scale, self.preview).draw(&stage);
        let solved = self.session.is_solved();
        let (status, fg, bg) = if solved {
            (
                "已复原",
                C::from_rgb(12, 138, 100),
                C::from_rgb(221, 246, 237),
            )
        } else {
            ("进行中", BLUE, SOFT)
        };
        let badge = rect(r.left() + 24., r.top() + 20., 84., 30.);
        p.rect_filled(badge, 15, bg);
        p.circle_filled(badge.center() - vec2(26., 0.), 3.5, fg);
        label(
            &p,
            badge.center() + vec2(7., -1.),
            Align2::CENTER_CENTER,
            status,
            14.,
            fg,
        );
        let at = pos2(r.right() - 54., r.top() + 55.);
        for (i, name) in ["R", "U", "F"].into_iter().enumerate() {
            let v = self.cam.vector(glam::DVec3::AXES[i]);
            let color = [scene::PALETTE[0], GRAY, C::from_rgb(15, 165, 119)][i];
            p.line_segment([at, at + v * 27.], Stroke::new(1.8_f32, color));
            label(&p, at + v * 39., Align2::CENTER_CENTER, name, 13., color);
        }
        let x = r.center().x;
        let y = r.bottom() - 87.;
        if button(
            ui,
            rect(x - 125., y, 34., 34.),
            "−",
            false,
            self.cam.zoom > 0.55,
        ) {
            self.cam.zoom = (self.cam.zoom - 0.1).max(0.55);
        }
        label(
            &p,
            pos2(x - 58., y + 17.),
            Align2::CENTER_CENTER,
            format!("{:.0}%", self.cam.zoom * 100.),
            14.,
            INK,
        );
        if button(
            ui,
            rect(x - 25., y, 34., 34.),
            "+",
            false,
            self.cam.zoom < 1.5,
        ) {
            self.cam.zoom = (self.cam.zoom + 0.1).min(1.5);
        }
        if button(ui, rect(x + 21., y, 106., 34.), "视角归位", false, true) {
            self.cam = Camera::default();
        }
        label(
            &p,
            pos2(x, r.bottom() - 26.),
            Align2::CENTER_CENTER,
            "拖动色块转层     ·     拖动空白处或右键旋转视角     ·     滚轮缩放",
            13.,
            GRAY,
        );
    }
}

impl eframe::App for Cubex {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        ctx.input(|i| {
            for (key, s) in [
                (Key::R, "R"),
                (Key::U, "U"),
                (Key::F, "F"),
                (Key::L, "L"),
                (Key::D, "D"),
                (Key::B, "B"),
                (Key::M, "M"),
                (Key::E, "E"),
                (Key::S, "S"),
            ] {
                if i.key_pressed(key) && !i.modifiers.command {
                    let t = Turn::parse(s).unwrap();
                    self.queue.push_back(Command::Move(if i.modifiers.shift {
                        t.inverse()
                    } else {
                        t
                    }));
                }
            }
            if i.modifiers.command && i.key_pressed(Key::Z) {
                self.queue.push_back(if i.modifiers.shift {
                    Command::Redo
                } else {
                    Command::Undo
                });
            }
        });
        self.tick(now);
        CentralPanel::default()
            .frame(Frame::NONE.fill(PAPER))
            .show(ctx, |ui| {
                let bounds = ui.max_rect();
                let w = bounds.width();
                let p = ui.painter().clone();
                p.rect_filled(rect(0., 0., w, 68.), 0, C::WHITE);
                logo(&p, pos2(39., 33.));
                label(&p, pos2(65., 33.), Align2::LEFT_CENTER, "Cubex", 25., INK);
                p.vline(157., 21.0..=47., Stroke::new(1.0_f32, LINE));
                label(
                    &p,
                    pos2(180., 33.),
                    Align2::LEFT_CENTER,
                    "经典三阶",
                    16.,
                    INK,
                );
                label(
                    &p,
                    pos2(259., 33.),
                    Align2::LEFT_CENTER,
                    "3 × 3 × 3",
                    14.,
                    GRAY,
                );
                let idle = self.animation.is_none() && self.queue.is_empty() && self.drag.is_none();
                if button(ui, rect(w - 148., 15., 124., 38.), "导出 PNG", false, idle) {
                    self.export(now);
                }
                let side = (w * 0.29).clamp(292., 346.);
                self.sidebar(ui, rect(w - side, 68., side, bounds.height() - 68.));
                self.viewport(ui, rect(0., 68., w - side, bounds.height() - 68.), now);
                p.hline(0.0..=w, 68., Stroke::new(1.0_f32, LINE));
                if let Some((msg, end)) = &self.message
                    && now < *end
                {
                    let at = pos2((w - side) / 2., 110.);
                    p.rect_filled(Rect::from_center_size(at, vec2(375., 38.)), 10, INK);
                    label(&p, at, Align2::CENTER_CENTER, msg, 14., C::WHITE);
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(end - now));
                }
            });
        if !self.queue.is_empty() || self.animation.is_some() {
            ctx.request_repaint();
        }
    }
}
