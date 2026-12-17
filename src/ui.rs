use super::*;
use egui::{Color32 as C, *};
use icons::Icon;
use scene::Scene;


const SIDEBAR_COLLAPSED: f32 = 60.;
const SIDEBAR_EXPANDED: f32 = 216.;
const PANEL_WIDTH: f32 = 268.;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: C,
    pub surface: C,
    pub field: C,
    pub hover: C,
    pub ink: C,
    pub muted: C,
    pub faint: C,
    pub line: C,
    pub line_strong: C,
    pub accent: C,
    pub accent_hover: C,
    pub on_accent: C,
}

impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: C::from_rgb(17, 19, 24),
                surface: C::from_rgb(23, 26, 32),
                field: C::from_rgb(30, 34, 42),
                hover: C::from_rgb(35, 40, 51),
                ink: C::from_rgb(236, 239, 244),
                muted: C::from_rgb(139, 148, 163),
                faint: C::from_rgb(94, 103, 118),
                line: C::from_rgb(39, 44, 54),
                line_strong: C::from_rgb(58, 65, 79),
                accent: C::from_rgb(88, 116, 240),
                accent_hover: C::from_rgb(108, 134, 246),
                on_accent: C::WHITE,
            }
        } else {
            Self {
                bg: C::from_rgb(244, 245, 247),
                surface: C::WHITE,
                field: C::from_rgb(246, 247, 249),
                hover: C::from_rgb(240, 242, 245),
                ink: C::from_rgb(26, 29, 38),
                muted: C::from_rgb(107, 114, 128),
                faint: C::from_rgb(156, 163, 175),
                line: C::from_rgb(228, 231, 236),
                line_strong: C::from_rgb(207, 212, 221),
                accent: C::from_rgb(58, 94, 229),
                accent_hover: C::from_rgb(46, 76, 196),
                on_accent: C::WHITE,
            }
        }
    }
}

fn with_alpha(c: C, a: u8) -> C {
    C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), ((c.a() as u16 * a as u16) / 255) as u8)
}

fn fade(c: C, k: f32) -> C {
    with_alpha(c, (k.clamp(0., 1.) * 255.) as u8)
}

fn label(p: &Painter, at: Pos2, a: Align2, s: impl ToString, size: f32, c: C) {
    p.text(at, a, s, FontId::proportional(size), c);
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub fn init(ctx: &Context) {
    fonts(ctx);
    apply_theme(ctx, false);
}

fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        "cubex-cn".into(),
        FontData::from_static(include_bytes!("../assets/cubex-cn.otf")).into(),
    );
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families
            .get_mut(&family)
            .unwrap()
            .push("cubex-cn".into());
    }
    ctx.set_fonts(defs);
}

pub fn apply_theme(ctx: &Context, dark: bool) {
    let p = Palette::new(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.field;
    v.code_bg_color = p.field;
    v.override_text_color = Some(p.ink);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = with_alpha(p.accent, 70);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.window_corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(4);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.muted);
    v.widgets.inactive.bg_fill = p.field;
    v.widgets.inactive.weak_bg_fill = p.field;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.line);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.ink);
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.surface;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.line_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.ink);
    v.widgets.active.bg_fill = p.hover;
    v.widgets.active.weak_bg_fill = p.hover;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.ink);
    v.widgets.open.bg_fill = p.field;
    v.widgets.open.weak_bg_fill = p.field;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.line);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.ink);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(4);
        w.expansion = 0.;
    }
    ctx.set_visuals(v);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(8., 8.);
    style.spacing.button_padding = vec2(12., 6.);
    style.spacing.interact_size.y = 32.;
    style.spacing.scroll.bar_width = 6.;
    ctx.set_style(style);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Secondary,
}

fn paint_button(
    ui: &Ui,
    resp: &Response,
    r: Rect,
    text: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    pal: &Palette,
) {
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, fg, border) = match kind {
        BtnKind::Primary => {
            let bg = if !enabled {
                with_alpha(pal.accent, 80)
            } else if pressed || hovered {
                pal.accent_hover
            } else {
                pal.accent
            };
            let fg = if enabled {
                pal.on_accent
            } else {
                fade(pal.on_accent, 0.6)
            };
            (bg, fg, C::TRANSPARENT)
        }
        BtnKind::Secondary => {
            let bg = if !enabled {
                pal.field
            } else if hovered {
                pal.hover
            } else {
                pal.surface
            };
            let border = if !enabled {
                pal.line
            } else if hovered {
                pal.line_strong
            } else {
                pal.line
            };
            (bg, if enabled { pal.ink } else { pal.faint }, border)
        }
    };
    let p = ui.painter();
    if bg != C::TRANSPARENT {
        p.rect_filled(r, 4, bg);
    }
    if border != C::TRANSPARENT {
        p.rect_stroke(r, 4, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    }
    let font = FontId::proportional(13.5);
    let text_w = p.layout_no_wrap(text.to_string(), font.clone(), fg).size().x;
    let icon_size = 15.;
    let gap = if icon.is_some() { 7. } else { 0. };
    let total = text_w + if icon.is_some() { icon_size + gap } else { 0. };
    let start = r.center().x - total / 2.;
    if let Some(ic) = icon {
        icons::draw(
            p,
            ic,
            pos2(start + icon_size / 2., r.center().y),
            icon_size,
            fg,
        );
    }
    p.text(
        pos2(
            start + if icon.is_some() { icon_size + gap } else { 0. },
            r.center().y - 0.5,
        ),
        Align2::LEFT_CENTER,
        text,
        font,
        fg,
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

fn button_at(
    ui: &mut Ui,
    r: Rect,
    id: Id,
    text: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    pal: &Palette,
) -> Response {
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    paint_button(ui, &resp, r, text, icon, kind, enabled, pal);
    resp
}

fn custom_button(
    ui: &mut Ui,
    size: Vec2,
    text: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    pal: &Palette,
) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    paint_button(ui, &resp, r, text, icon, kind, enabled, pal);
    resp
}

fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, pal: &Palette) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 4, pal.hover);
    }
    icons::draw(
        p,
        icon,
        r.center(),
        15.,
        if resp.hovered() { pal.ink } else { pal.muted },
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip).clicked()
}

fn format_time(t: f64) -> String {
    let t = t.max(0.);
    if t >= 60. {
        let m = (t / 60.).floor() as u64;
        let s = t - m as f64 * 60.;
        format!("{m}:{s:05.2}")
    } else {
        format!("{t:.2}")
    }
}

fn reasoning_name(value: &str) -> &str {
    match value {
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        "minimal" => "最低",
        other => other,
    }
}

fn nav_item(
    ui: &mut Ui,
    p: &Painter,
    pal: &Palette,
    left: f32,
    width: f32,
    y: f32,
    icon: Icon,
    name: &str,
    active: bool,
    reveal: f32,
    id: &'static str,
) -> Response {
    let r = Rect::from_min_size(pos2(left + 10., y), vec2((width - 20.).max(0.), 40.));
    let resp = ui.interact(r, ui.make_persistent_id(id), Sense::click());
    if active {
        p.rect_filled(r, 4, with_alpha(pal.accent, 26));
    } else if resp.hovered() {
        p.rect_filled(r, 4, pal.hover);
    }
    let (fg, ic) = if active {
        (pal.accent, pal.accent)
    } else if resp.hovered() {
        (pal.ink, pal.ink)
    } else {
        (pal.ink, pal.muted)
    };
    icons::draw(p, icon, pos2(left + 30., r.center().y), 18., ic);
    if reveal > 0.01 {
        label(
            p,
            pos2(left + 52., r.center().y - 0.5),
            Align2::LEFT_CENTER,
            name,
            14.,
            fade(fg, reveal),
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

impl Cubex {
    fn palette(&self) -> Palette {
        Palette::new(self.dark)
    }

    fn sidebar_width(&self) -> f32 {
        let t = self.sidebar_t.clamp(0., 1.);
        let e = t * t * (3. - 2. * t);
        SIDEBAR_COLLAPSED + (SIDEBAR_EXPANDED - SIDEBAR_COLLAPSED) * e
    }

    fn sidebar(&mut self, ui: &mut Ui, bounds: Rect) {
        let pal = self.palette();
        let w = self.sidebar_width();
        let r = Rect::from_min_size(bounds.min, vec2(w, bounds.height()));
        let raw = ui.painter();
        raw.rect_filled(r, 0, pal.surface);
        raw.vline(r.right() - 0.5, bounds.y_range(), Stroke::new(1.0_f32, pal.line));
        let p = raw.with_clip_rect(r);
        let reveal = ((w - 134.) / 50.).clamp(0., 1.);
        let logo_alpha = ((w - 64.) / 22.).clamp(0., 1.);

        let header_cy = r.top() + 30.;
        if logo_alpha > 0.01 {
            icons::draw(
                &p,
                Icon::Cube,
                pos2(r.left() + 22., header_cy),
                22.,
                fade(pal.accent, logo_alpha),
            );
        }
        if reveal > 0.01 {
            label(
                &p,
                pos2(r.left() + 44., header_cy),
                Align2::LEFT_CENTER,
                "Cubex",
                18.,
                fade(pal.ink, reveal),
            );
        }
        let toggle_r = Rect::from_min_size(pos2(r.right() - 42., header_cy - 15.), vec2(30., 30.));
        let toggle = ui.interact(toggle_r, ui.make_persistent_id("sidebar_toggle"), Sense::click());
        if toggle.hovered() {
            p.rect_filled(toggle_r, 4, pal.hover);
        }
        icons::draw(
            &p,
            if self.sidebar_open {
                Icon::ChevronLeft
            } else {
                Icon::ChevronRight
            },
            toggle_r.center(),
            16.,
            if toggle.hovered() { pal.ink } else { pal.muted },
        );
        if toggle.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if toggle.clicked() {
            self.sidebar_open = !self.sidebar_open;
        }
        toggle.on_hover_text(if self.sidebar_open { "收起侧栏" } else { "展开侧栏" });

        let navs = [
            (Page::Simulator, "魔方模拟", Icon::Cube, "nav_sim"),
            (Page::Agent, "Agent 模式", Icon::Bot, "nav_agent"),
            (Page::Race, "多 Agent 竞速", Icon::Flag, "nav_race"),
        ];
        let mut y = r.top() + 76.;
        for (page, name, icon, id) in navs {
            let resp = nav_item(
                ui,
                &p,
                &pal,
                r.left(),
                w,
                y,
                icon,
                name,
                self.page == page,
                reveal,
                id,
            );
            if resp.clicked() {
                self.page = page;
            }
            if w < 120. {
                resp.on_hover_text(name);
            }
            y += 44.;
        }

        let item_h = 40.;
        let theme_y = r.bottom() - 12. - item_h * 2. - 4.;
        let settings_y = r.bottom() - 12. - item_h;
        let div_y = theme_y - 14.;
        p.hline(
            r.left() + 14. ..= (r.right() - 14.).max(r.left() + 14.),
            div_y,
            Stroke::new(1.0_f32, pal.line),
        );
        let theme_name = if self.dark { "深色模式" } else { "浅色模式" };
        let theme_resp = nav_item(
            ui,
            &p,
            &pal,
            r.left(),
            w,
            theme_y,
            if self.dark { Icon::Moon } else { Icon::Sun },
            theme_name,
            false,
            reveal,
            "nav_theme",
        );
        if theme_resp.clicked() {
            self.dark = !self.dark;
            apply_theme(ui.ctx(), self.dark);
        }
        if w < 120. {
            theme_resp.on_hover_text("切换深浅模式");
        }
        let settings_resp = nav_item(
            ui,
            &p,
            &pal,
            r.left(),
            w,
            settings_y,
            Icon::Gear,
            "设置",
            self.page == Page::Settings,
            reveal,
            "nav_settings",
        );
        if settings_resp.clicked() {
            self.page = Page::Settings;
        }
        if w < 120. {
            settings_resp.on_hover_text("设置");
        }
    }

    fn stage(&mut self, ui: &mut Ui, r: Rect, now: f64) {
        if r.width() <= 1. || r.height() <= 1. {
            return;
        }
        let pal = self.palette();
        let p = ui.painter().with_clip_rect(r);
        let center = r.center();
        let ptr = ui.input(|i| i.pointer.clone());
        if ptr.hover_pos().is_some_and(|pos| r.contains(pos)) {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0. {
                self.cam.zoom *= (scroll * 0.0025).exp();
                self.cam.zoom = self.cam.zoom.clamp(0.55, 1.5);
            }
        }
        let scale = r.width().min(r.height()) * 0.72 / 5.94 * self.cam.zoom;
        let style = scene::RenderStyle {
            cut_lines: self.settings.appearance.cut_lines,
        };

        let custom_palette = self
            .session
            .puzzle()
            .palette()
            .map(|colors| colors.into_iter().map(|[r, g, b]| C::from_rgb(r, g, b)).collect::<Vec<_>>());
        let palette = custom_palette.as_deref().unwrap_or(&scene::PALETTE);
        let unit = match self.session.puzzle() {
            Board::Classic(_) => scale,
            Board::Puppet(_) => scale * 0.64,
            Board::Wall(_) | Board::Bagua(_) | Board::Pcubes(_) => scale * 3.,
        };
        let parts = self.session.observe();
        if let Some(pos) = ptr.interact_pos() {
            if r.contains(pos)
                && ptr.any_pressed()
                && self.animation.is_none()
                && self.drag.is_none()
                && self.phase != Phase::Scrambling
            {
                let hit = if ptr.primary_down() {
                    Scene::new_with_style(&parts, self.cam, center, unit, None, palette, style)
                        .pick(pos)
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
                        if d.locked.is_none() {
                            d.locked = hit.drag_axis(
                                self.cam,
                                delta,
                                &self.session.puzzle().drag_axes(),
                            );
                        }
                        if let Some((axis, tangent)) = d.locked {
                            let distance = delta.dot(tangent) / (scale * 1.25);
                            let half = ui.input(|i| i.key_down(Key::Space));
                            let board = self.session.puzzle();
                            self.preview = None;
                            self.blocked = None;
                            if let Some(name) = board.drag_name(axis, hit.point, distance > 0., half) {
                                match board.plan(&name) {
                                    Ok(path) if path.moving.contains(&hit.part) => {
                                        let angle = path.angle * f64::from(distance.abs().min(1.));
                                        self.preview = Some((path, angle));
                                    }
                                    Ok(_) => {}
                                    Err(reason) => self.blocked = Some((name, reason)),
                                }
                            }
                        }
                    }
                } else {
                    self.cam.orbit(delta);
                    d.start = pos;
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if r.contains(pos) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        if !ptr.any_down()
            && self.drag.take().is_some()
            && let Some((path, angle)) = self.preview.take()
        {
            let commit = angle.abs() > 0.43;
            self.start_animation(path, angle, now, true, commit);
        }

        for i in 0..18 {
            let a = 1. - i as f32 / 22.;
            p.add(Shape::ellipse_filled(
                center + vec2(0., scale * 2.37),
                vec2(scale * 1.8 * a, scale * 0.23 * a),
                C::from_black_alpha(if self.dark { 10 } else { 3 }),
            ));
        }
        let selected = self.drag.as_ref().and_then(|d| d.hit).map(|h| h.part);
        Scene::new_with_style(
            &parts,
            self.cam,
            center,
            unit,
            self.preview.as_ref(),
            palette,
            style,
        )
        .draw(&p, selected);
        if matches!(self.session.puzzle(), Board::Puppet(_)) {
            label(
                &p,
                pos2(r.center().x, r.bottom() - 16.),
                Align2::CENTER_BOTTOM,
                "L D B → r u f     Shift → '     Space → 2",
                12.,
                pal.muted,
            );
        }
        if let Some((name, reason)) = &self.blocked {
            let why = match reason {
                Block::Contact { .. } => "Collision",
                Block::Straddles { .. } => "Bandaged",
                Block::WholePuzzle => "Whole puzzle",
                Block::FixedLayer { .. } => "Fixed layer",
                Block::NoStop => "No stop",
                Block::EmptyLayer => "Empty layer",
                Block::UnknownTurn => "Unknown move",
            };
            label(
                &p,
                pos2(r.left() + 24., r.top() + 65.),
                Align2::LEFT_TOP,
                format!("{name} · {why}"),
                13.,
                pal.accent,
            );
        }

        let spec = &CUBES[self.cube.min(CUBES.len() - 1)];
        let status = if self.phase == Phase::Scrambling {
            "打乱中"
        } else if self.session.is_solved() {
            "已复原"
        } else {
            "未复原"
        };
        label(
            &p,
            pos2(r.left() + 24., r.top() + 24.),
            Align2::LEFT_TOP,
            spec.name,
            15.,
            pal.ink,
        );
        label(
            &p,
            pos2(r.left() + 24., r.top() + 45.),
            Align2::LEFT_TOP,
            status,
            12.,
            pal.muted,
        );

        let at = pos2(r.right() - 46., r.top() + 44.);
        for (i, name) in ["R", "U", "F"].into_iter().enumerate() {
            let v = self.cam.vector(self.session.puzzle().frame() * glam::DVec3::AXES[i]);
            p.line_segment(
                [at, at + v * 22.],
                Stroke::new(1.4_f32, with_alpha(pal.muted, 170)),
            );
            label(
                &p,
                at + v * 34.,
                Align2::CENTER_CENTER,
                name,
                11.5,
                pal.muted,
            );
        }
    }

    fn control_panel(&mut self, ui: &mut Ui, panel: Rect, now: f64) {
        let pal = self.palette();
        let raw = ui.painter().clone();
        raw.rect_filled(panel, 0, pal.surface);
        raw.vline(panel.left() + 0.5, panel.y_range(), Stroke::new(1.0_f32, pal.line));
        let pad = 20.;
        let x = panel.left() + pad;
        let w = (panel.width() - pad * 2.).max(0.);
        let y = panel.top() + 22.;

        label(&raw, pos2(x, y), Align2::LEFT_TOP, "用时", 12., pal.muted);
        raw.text(
            pos2(x, y + 17.),
            Align2::LEFT_TOP,
            format_time(self.elapsed(now)),
            FontId::monospace(30.),
            pal.ink,
        );
        let stat_y = y + 59.;
        label(&raw, pos2(x, stat_y), Align2::LEFT_CENTER, "步数", 13., pal.muted);
        raw.text(
            pos2(x + w, stat_y),
            Align2::RIGHT_CENTER,
            self.user_moves.len().to_string(),
            FontId::proportional(15.),
            pal.ink,
        );
        let div1 = stat_y + 22.;
        raw.hline(x..=x + w, div1, Stroke::new(1.0_f32, pal.line));

        let btn_y = div1 + 18.;
        let scramble_r = rect(x, btn_y, w, 40.);
        let scramble = button_at(
            ui,
            scramble_r,
            ui.make_persistent_id("scramble_btn"),
            "打乱",
            Some(Icon::Shuffle),
            BtnKind::Primary,
            true,
            &pal,
        );
        if scramble.clicked() {
            self.scramble();
        }
        let reset_r = rect(x, btn_y + 48., w, 40.);
        let reset = button_at(
            ui,
            reset_r,
            ui.make_persistent_id("reset_btn"),
            "复原",
            Some(Icon::Reset),
            BtnKind::Secondary,
            true,
            &pal,
        );
        if reset.clicked() {
            self.solve_reset();
        }

        let div2 = btn_y + 48. + 40. + 18.;
        raw.hline(x..=x + w, div2, Stroke::new(1.0_f32, pal.line));

        let selector_h = 194.;
        let selector_bottom = panel.bottom() - 14.;
        let selector_top = selector_bottom - selector_h;
        let selector_div = selector_top - 10.;
        raw.hline(x..=x + w, selector_div, Stroke::new(1.0_f32, pal.line));

        let region = Rect::from_min_max(pos2(x, div2 + 8.), pos2(x + w, selector_div - 8.));
        if region.height() > 24. {
            ui.scope_builder(UiBuilder::new().max_rect(region), |ui| {
                ScrollArea::vertical()
                    .id_salt("steps_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 4.);
                        if disclosure_header(
                            ui,
                            &pal,
                            "打乱步骤",
                            self.scramble_moves.len(),
                            self.show_scramble,
                        ) {
                            self.show_scramble = !self.show_scramble;
                        }
                        if self.show_scramble {
                            token_flow(ui, &pal, &self.scramble_moves, false);
                            ui.add_space(4.);
                        }
                        if disclosure_header(
                            ui,
                            &pal,
                            "我的步骤",
                            self.user_moves.len(),
                            self.show_moves,
                        ) {
                            self.show_moves = !self.show_moves;
                        }
                        if self.show_moves {
                            token_flow(ui, &pal, &self.user_moves, true);
                        }
                    });
            });
        }

        label(&raw, pos2(x, selector_top), Align2::LEFT_TOP, "魔方", 12., pal.muted);
        let search_r = rect(x, selector_top + 20., w, 34.);
        let search_id = ui.make_persistent_id("cube_search");
        ui.put(
            search_r,
            TextEdit::singleline(&mut self.cube_query)
                .id(search_id)
                .hint_text("搜索魔方")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(30, 8))
                .font(FontId::proportional(13.)),
        );
        icons::draw(
            &raw,
            Icon::Search,
            pos2(search_r.left() + 15., search_r.center().y),
            14.,
            pal.muted,
        );
        let list_r = Rect::from_min_max(
            pos2(x, search_r.bottom() + 6.),
            pos2(x + w, selector_bottom),
        );
        let q = self.cube_query.trim().to_lowercase();
        let matches: Vec<usize> = CUBES
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                q.is_empty()
                    || s.name.to_lowercase().contains(&q)
                    || s.size.to_lowercase().contains(&q)
                    || s.id.to_lowercase().contains(&q)
                    || s.keywords.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        if matches.is_empty() {
            label(&raw, list_r.center(), Align2::CENTER_CENTER, "未找到魔方", 12.5, pal.muted);
        } else {
            let mut clicked = None;
            let current = self.cube;
            ui.scope_builder(UiBuilder::new().max_rect(list_r), |ui| {
                ScrollArea::vertical()
                    .id_salt("cube_list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0., 2.);
                        for &idx in &matches {
                            let spec = &CUBES[idx];
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                            let painter = ui.painter();
                            let selected = idx == current;
                            if selected {
                                painter.rect_filled(r, 4, with_alpha(pal.accent, 24));
                            } else if resp.hovered() {
                                painter.rect_filled(r, 4, pal.hover);
                            }
                            label(
                                painter,
                                pos2(r.left() + 10., r.center().y - 6.),
                                Align2::LEFT_CENTER,
                                spec.name,
                                13.5,
                                if selected { pal.accent } else { pal.ink },
                            );
                            label(
                                painter,
                                pos2(r.left() + 10., r.center().y + 9.),
                                Align2::LEFT_CENTER,
                                spec.size,
                                11.,
                                if selected {
                                    with_alpha(pal.accent, 190)
                                } else {
                                    pal.muted
                                },
                            );
                            if selected {
                                icons::draw(
                                    painter,
                                    Icon::Check,
                                    pos2(r.right() - 16., r.center().y),
                                    14.,
                                    pal.accent,
                                );
                            }
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                clicked = Some(idx);
                            }
                        }
                    });
            });
            if let Some(idx) = clicked {
                self.select_cube(idx);
            }
        }
    }

    fn simulator(&mut self, ui: &mut Ui, content: Rect, now: f64) {
        let panel_w = PANEL_WIDTH.min(content.width() * 0.42);
        let panel = Rect::from_min_max(pos2(content.right() - panel_w, content.top()), content.max);
        let stage = Rect::from_min_max(content.min, pos2(panel.left(), content.bottom()));
        self.stage(ui, stage, now);
        self.control_panel(ui, panel, now);
    }

    fn placeholder_page(&self, ui: &mut Ui, r: Rect, title: &str) {
        let pal = self.palette();
        let p = ui.painter().with_clip_rect(r);
        label(
            &p,
            pos2(r.left() + 36., r.top() + 36.),
            Align2::LEFT_CENTER,
            title,
            22.,
            pal.ink,
        );
        label(&p, r.center(), Align2::CENTER_CENTER, "暂未开放", 14., pal.muted);
    }

    fn settings_page(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.palette();
        let mut draft = self.settings.draft.take();
        let configs = self.settings.ai_configs.clone();
        let metadata_note = self.settings.metadata_notice.clone();
        let save_note = self.settings.notice.clone();
        let appearance_note = self.settings.appearance_notice.clone();
        let mut next_tab = self.settings.tab;
        let mut cut_lines = self.settings.appearance.cut_lines;
        let mut cut_changed = false;
        let mut reset_appearance = false;
        let mut metadata_clicked = false;
        let mut add_clicked = false;
        let mut edit_id: Option<u64> = None;
        let mut delete_id: Option<u64> = None;
        let mut save_clicked = false;
        let mut cancel_clicked = false;

        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ScrollArea::vertical()
                .id_salt("settings_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let full_w = ui.available_width();
                    let side = ((full_w - 720.) / 2.).clamp(24., 120.);
                    ui.add_space(30.);
                    ui.horizontal(|ui| {
                        ui.add_space(side);
                        ui.vertical(|ui| {
                            ui.set_width((full_w - side * 2.).min(720.));
                            ui.spacing_mut().item_spacing = vec2(8., 8.);
                            ui.label(RichText::new("设置").size(24.).color(pal.ink));
                            ui.add_space(6.);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8., 8.);
                                for (tab, name) in [
                                    (SettingsTab::General, "常规"),
                                    (SettingsTab::Appearance, "外观"),
                                ] {
                                    let selected = next_tab == tab;
                                    if custom_button(
                                        ui,
                                        vec2(92., 32.),
                                        name,
                                        None,
                                        if selected {
                                            BtnKind::Primary
                                        } else {
                                            BtnKind::Secondary
                                        },
                                        true,
                                        &pal,
                                    )
                                    .clicked()
                                    {
                                        next_tab = tab;
                                    }
                                }
                            });
                            ui.add_space(10.);

                            if next_tab == SettingsTab::General {
                            ui.label(RichText::new("魔方元数据").size(15.).color(pal.ink));
                            Frame::NONE
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0_f32, pal.line))
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(18, 16))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ic_r, _) =
                                            ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                                        ui.painter().rect_filled(ic_r, 4, pal.field);
                                        icons::draw(
                                            ui.painter(),
                                            Icon::Upload,
                                            ic_r.center(),
                                            18.,
                                            pal.muted,
                                        );
                                        ui.add_space(4.);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(0., 2.);
                                            ui.label(
                                                RichText::new("导入魔方元数据")
                                                    .size(14.)
                                                    .color(pal.ink),
                                            );
                                            ui.label(
                                                RichText::new("JSON 元数据目录")
                                                    .size(12.)
                                                    .color(pal.muted),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if custom_button(
                                                ui,
                                                vec2(96., 32.),
                                                "选择文件",
                                                None,
                                                BtnKind::Secondary,
                                                true,
                                                &pal,
                                            )
                                            .clicked()
                                            {
                                                metadata_clicked = true;
                                            }
                                        });
                                    });
                                    if let Some(msg) = &metadata_note {
                                        ui.add_space(8.);
                                        ui.label(RichText::new(msg).size(12.5).color(pal.muted));
                                    }
                                });

                            ui.add_space(14.);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("AI 配置").size(15.).color(pal.ink));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if draft.is_none()
                                        && custom_button(
                                            ui,
                                            vec2(112., 32.),
                                            "添加配置",
                                            Some(Icon::Plus),
                                            BtnKind::Primary,
                                            true,
                                            &pal,
                                        )
                                        .clicked()
                                    {
                                        add_clicked = true;
                                    }
                                });
                            });

                            if let Some(d) = draft.as_mut() {
                                Frame::NONE
                                    .fill(pal.surface)
                                    .stroke(Stroke::new(1.0_f32, pal.line))
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(18, 16))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = vec2(6., 6.);
                                        ui.label(
                                            RichText::new(if d.editing.is_some() {
                                                "编辑配置"
                                            } else {
                                                "新建配置"
                                            })
                                            .size(14.)
                                            .color(pal.ink),
                                        );
                                        ui.add_space(2.);
                                        field_label(ui, "接口地址", &pal);
                                        let url_id = ui.make_persistent_id("ai_url");
                                        let url_resp = ui.add(
                                            TextEdit::singleline(&mut d.base_url)
                                                .id(url_id)
                                                .hint_text("https://api.openai.com/v1")
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(10, 9))
                                                .font(FontId::proportional(13.5)),
                                        );
                                        if d.focus_url {
                                            url_resp.request_focus();
                                            d.focus_url = false;
                                        }
                                        if url_resp.changed() {
                                            d.error = None;
                                        }
                                        field_label(ui, "模型", &pal);
                                        let model_resp = ui.add(
                                            TextEdit::singleline(&mut d.model)
                                                .id(ui.make_persistent_id("ai_model"))
                                                .hint_text("gpt-4o")
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(10, 9))
                                                .font(FontId::proportional(13.5)),
                                        );
                                        if model_resp.changed() {
                                            d.error = None;
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("API Key").size(12.5).color(pal.muted),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let text = if d.show_key { "隐藏" } else { "显示" };
                                                    let btn = Button::new(
                                                        RichText::new(text)
                                                            .size(12.)
                                                            .color(pal.muted),
                                                    )
                                                    .frame(false);
                                                    if ui.add(btn).clicked() {
                                                        d.show_key = !d.show_key;
                                                    }
                                                },
                                            );
                                        });
                                        let key_resp = ui.add(
                                            TextEdit::singleline(&mut d.api_key)
                                                .id(ui.make_persistent_id("ai_key"))
                                                .password(!d.show_key)
                                                .hint_text("sk-...")
                                                .desired_width(f32::INFINITY)
                                                .margin(Margin::symmetric(10, 9))
                                                .font(FontId::proportional(13.5)),
                                        );
                                        if key_resp.changed() {
                                            d.error = None;
                                        }
                                        ui.add_space(2.);
                                        field_label(ui, "思考等级（可选）", &pal);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6., 6.);
                                            for (value, name) in [
                                                (None, "不设置"),
                                                (Some("low"), "低"),
                                                (Some("medium"), "中"),
                                                (Some("high"), "高"),
                                            ] {
                                                let selected = d.reasoning.as_deref() == value;
                                                let resp = custom_button(
                                                    ui,
                                                    vec2(72., 30.),
                                                    name,
                                                    None,
                                                    if selected {
                                                        BtnKind::Primary
                                                    } else {
                                                        BtnKind::Secondary
                                                    },
                                                    true,
                                                    &pal,
                                                );
                                                if resp.clicked() {
                                                    d.reasoning = value.map(str::to_string);
                                                    d.error = None;
                                                }
                                            }
                                        });
                                        if let Some(err) = &d.error {
                                            ui.add_space(2.);
                                            ui.label(
                                                RichText::new(err).size(12.5).color(pal.accent),
                                            );
                                        }
                                        ui.add_space(4.);
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if custom_button(
                                                ui,
                                                vec2(72., 34.),
                                                "保存",
                                                None,
                                                BtnKind::Primary,
                                                true,
                                                &pal,
                                            )
                                            .clicked()
                                            {
                                                save_clicked = true;
                                            }
                                            ui.add_space(6.);
                                            if custom_button(
                                                ui,
                                                vec2(72., 34.),
                                                "取消",
                                                None,
                                                BtnKind::Secondary,
                                                true,
                                                &pal,
                                            )
                                            .clicked()
                                            {
                                                cancel_clicked = true;
                                            }
                                        });
                                    });
                            }

                            if configs.is_empty() && draft.is_none() {
                                Frame::NONE
                                    .fill(pal.surface)
                                    .stroke(Stroke::new(1.0_f32, pal.line))
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(18, 26))
                                    .show(ui, |ui| {
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("暂无 AI 配置")
                                                    .size(13.)
                                                    .color(pal.muted),
                                            );
                                        });
                                    });
                            } else {
                                for cfg in &configs {
                                    Frame::NONE
                                        .fill(pal.surface)
                                        .stroke(Stroke::new(1.0_f32, pal.line))
                                        .corner_radius(4)
                                        .inner_margin(Margin::symmetric(16, 12))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let left_w = (ui.available_width() - 76.).max(80.);
                                                ui.allocate_ui_with_layout(
                                                    vec2(left_w, 44.),
                                                    Layout::top_down(Align::LEFT),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing = vec2(0., 2.);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&cfg.model)
                                                                    .size(14.)
                                                                    .color(pal.ink),
                                                            )
                                                            .truncate(),
                                                        );
                                                        let mut meta = cfg.base_url.clone();
                                                        if let Some(r) = &cfg.reasoning {
                                                            meta.push_str("  ·  思考 ");
                                                            meta.push_str(reasoning_name(r));
                                                        }
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(meta)
                                                                    .size(12.)
                                                                    .color(pal.muted),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if icon_button(
                                                            ui,
                                                            Icon::Trash,
                                                            "删除",
                                                            &pal,
                                                        ) {
                                                            delete_id = Some(cfg.id);
                                                        }
                                                        if icon_button(
                                                            ui,
                                                            Icon::Edit,
                                                            "编辑",
                                                            &pal,
                                                        ) {
                                                            edit_id = Some(cfg.id);
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                }
                            }

                            if let Some(msg) = &save_note {
                                ui.label(
                                    RichText::new(format!("保存失败：{msg}"))
                                        .size(12.5)
                                        .color(pal.accent),
                                );
                            }
                            } else {
                                ui.label(RichText::new("魔方外观").size(15.).color(pal.ink));
                                Frame::NONE
                                    .fill(pal.surface)
                                    .stroke(Stroke::new(1.0_f32, pal.line))
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(18, 16))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("切割线深浅")
                                                    .size(14.)
                                                    .color(pal.ink),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}%",
                                                            (cut_lines.clamp(0., 1.) * 100.)
                                                                .round()
                                                                as i32
                                                        ))
                                                        .size(12.5)
                                                        .color(pal.muted),
                                                    );
                                                },
                                            );
                                        });
                                        ui.label(
                                            RichText::new("调整魔方贴纸之间切割线的明显程度")
                                                .size(12.5)
                                                .color(pal.muted),
                                        );
                                        ui.add_space(4.);
                                        ui.spacing_mut().slider_width =
                                            (ui.available_width() - 8.).max(80.);
                                        let slider = ui.add(
                                            Slider::new(&mut cut_lines, 0.0..=1.0)
                                                .show_value(false)
                                                .trailing_fill(true),
                                        );
                                        if slider.changed() {
                                            cut_changed = true;
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("不明显")
                                                    .size(11.5)
                                                    .color(pal.muted),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new("明显")
                                                            .size(11.5)
                                                            .color(pal.muted),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(4.);
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if custom_button(
                                                    ui,
                                                    vec2(96., 30.),
                                                    "恢复默认",
                                                    None,
                                                    BtnKind::Secondary,
                                                    true,
                                                    &pal,
                                                )
                                                .clicked()
                                                {
                                                    reset_appearance = true;
                                                }
                                            },
                                        );
                                    });
                                if let Some(msg) = &appearance_note {
                                    ui.label(
                                        RichText::new(format!("保存失败：{msg}"))
                                            .size(12.5)
                                            .color(pal.accent),
                                    );
                                }
                            }
                            ui.add_space(24.);
                        });
                    });
                    ui.add_space(36.);
                });
        });

        self.settings.tab = next_tab;
        if reset_appearance {
            cut_lines = default_cut_lines();
            cut_changed = true;
        }
        self.settings.appearance.cut_lines = cut_lines.clamp(0., 1.);
        if cut_changed {
            self.persist_appearance();
        }
        if metadata_clicked {
            self.settings.metadata_notice = Some("导入功能尚未接入".into());
        }
        if let Some(id) = delete_id {
            self.settings.ai_configs.retain(|c| c.id != id);
            self.persist_ai();
        }
        if add_clicked {
            draft = Some(AiDraft {
                editing: None,
                base_url: String::new(),
                model: String::new(),
                api_key: String::new(),
                reasoning: None,
                show_key: false,
                error: None,
                focus_url: true,
            });
        }
        if let Some(id) = edit_id
            && let Some(cfg) = self.settings.ai_configs.iter().find(|c| c.id == id)
        {
            draft = Some(AiDraft {
                editing: Some(id),
                base_url: cfg.base_url.clone(),
                model: cfg.model.clone(),
                api_key: cfg.api_key.clone(),
                reasoning: cfg.reasoning.clone(),
                show_key: false,
                error: None,
                focus_url: false,
            });
        }
        if cancel_clicked {
            draft = None;
        }
        if save_clicked
            && let Some(d) = draft.as_mut()
        {
            let base_url = d.base_url.trim().to_string();
            let model = d.model.trim().to_string();
            let api_key = d.api_key.trim().to_string();
            if base_url.is_empty() || model.is_empty() || api_key.is_empty() {
                d.error = Some("请填写接口地址、模型和 API Key".into());
            } else {
                if let Some(id) = d.editing {
                    if let Some(cfg) = self.settings.ai_configs.iter_mut().find(|c| c.id == id) {
                        cfg.base_url = base_url;
                        cfg.model = model;
                        cfg.api_key = api_key;
                        cfg.reasoning = d.reasoning.clone();
                    }
                } else {
                    let id = self.settings.next_id;
                    self.settings.next_id += 1;
                    self.settings.ai_configs.push(AiConfig {
                        id,
                        base_url,
                        model,
                        api_key,
                        reasoning: d.reasoning.clone(),
                    });
                }
                self.persist_ai();
                draft = None;
            }
        }
        self.settings.draft = draft;
    }
}

fn field_label(ui: &mut Ui, text: &str, pal: &Palette) {
    ui.label(RichText::new(text).size(12.5).color(pal.muted));
}

fn disclosure_header(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    count: usize,
    open: bool,
) -> bool {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 38.), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 4, pal.hover);
    }
    label(
        p,
        pos2(r.left() + 10., r.center().y),
        Align2::LEFT_CENTER,
        title,
        13.5,
        pal.ink,
    );
    p.text(
        pos2(r.right() - 28., r.center().y),
        Align2::RIGHT_CENTER,
        count.to_string(),
        FontId::proportional(12.5),
        pal.muted,
    );
    icons::draw(
        p,
        if open { Icon::ChevronUp } else { Icon::ChevronDown },
        pos2(r.right() - 12., r.center().y),
        14.,
        pal.muted,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn token_flow(ui: &mut Ui, pal: &Palette, moves: &[String], highlight_last: bool) {
    if moves.is_empty() {
        ui.add_space(2.);
        ui.label(RichText::new("暂无步骤").size(12.5).color(pal.muted));
        ui.add_space(2.);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        for (i, t) in moves.iter().enumerate() {
            let last = highlight_last && i + 1 == moves.len();
            let text = t.to_string();
            let font = FontId::proportional(13.);
            let color = if last { pal.accent } else { pal.ink };
            let text_w = ui
                .painter()
                .layout_no_wrap(text.clone(), font.clone(), color)
                .size()
                .x;
            let (r, _) = ui.allocate_exact_size(vec2((text_w + 16.).max(30.), 26.), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, 3, if last { with_alpha(pal.accent, 28) } else { pal.field });
            p.rect_stroke(
                r,
                3,
                Stroke::new(
                    1.0_f32,
                    if last {
                        with_alpha(pal.accent, 90)
                    } else {
                        pal.line
                    },
                ),
                StrokeKind::Inside,
            );
            p.text(r.center(), Align2::CENTER_CENTER, text, font, color);
        }
    });
}

impl eframe::App for Cubex {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.stable_dt).clamp(0., 0.05);
        let target = if self.sidebar_open { 1. } else { 0. };
        if (self.sidebar_t - target).abs() > 0.0005 {
            let k = 1. - (-dt * 8.).exp();
            self.sidebar_t += (target - self.sidebar_t) * k;
            if (self.sidebar_t - target).abs() < 0.001 {
                self.sidebar_t = target;
            }
            ctx.request_repaint();
        } else {
            self.sidebar_t = target;
        }

        if self.page == Page::Simulator
            && !ctx.wants_keyboard_input()
            && self.phase != Phase::Scrambling
            && self.drag.is_none()
        {
            let mut turns = Vec::new();
            ctx.input(|i| {
                for (key, name) in [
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
                    if i.key_pressed(key) && !i.modifiers.command && !i.modifiers.alt {
                        let t = Turn::parse(name).unwrap();
                        // On Puppet I the opposite face keys select the wide moves r, u, f.
                        let wide = matches!(self.session.puzzle(), Board::Puppet(_)) && t.layer < 0;
                        let t = if i.modifiers.shift ^ wide {
                            t.inverse()
                        } else {
                            t
                        };
                        if let Some(name) = self.session.puzzle().key(t, i.key_down(Key::Space)) {
                            turns.push(name);
                        }
                    }
                }
            });
            for t in turns {
                self.enqueue_user(t);
            }
        }
        self.tick(now);

        let pal = self.palette();
        CentralPanel::default()
            .frame(Frame::NONE.fill(pal.bg))
            .show(ctx, |ui| {
                let bounds = ui.max_rect();
                self.sidebar(ui, bounds);
                let side_w = self.sidebar_width();
                let content = Rect::from_min_max(
                    pos2(bounds.left() + side_w, bounds.top()),
                    bounds.max,
                );
                match self.page {
                    Page::Simulator => self.simulator(ui, content, now),
                    Page::Agent => self.placeholder_page(ui, content, "Agent 模式"),
                    Page::Race => self.placeholder_page(ui, content, "多 Agent 竞速"),
                    Page::Settings => self.settings_page(ui, content),
                }
            });

        if self.phase == Phase::Playing
            || self.phase == Phase::Scrambling
            || !self.queue.is_empty()
            || self.animation.is_some()
        {
            ctx.request_repaint();
        }
    }
}
