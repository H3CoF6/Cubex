use super::*;
use egui::{Color32 as C, *};
use icons::Icon;
use scene::Scene;

const SIDEBAR_COLLAPSED: f32 = 60.;
const SIDEBAR_EXPANDED: f32 = 216.;
pub(crate) const PANEL_WIDTH: f32 = 300.;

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
    pub(crate) fn new(dark: bool) -> Self {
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

pub(crate) fn with_alpha(c: C, a: u8) -> C {
    C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), ((c.a() as u16 * a as u16) / 255) as u8)
}

pub(crate) fn fade(c: C, k: f32) -> C {
    with_alpha(c, (k.clamp(0., 1.) * 255.) as u8)
}

pub(crate) fn label(p: &Painter, at: Pos2, a: Align2, s: impl ToString, size: f32, c: C) {
    p.text(at, a, s, FontId::proportional(size), c);
}

pub(crate) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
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
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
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
pub(crate) enum BtnKind {
    Primary,
    Secondary,
}

#[derive(Clone, Copy)]
struct ButtonSpec<'a> {
    text: &'a str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
}

fn paint_button(ui: &Ui, resp: &Response, r: Rect, btn: ButtonSpec, pal: &Palette) {
    let ButtonSpec {
        text,
        icon,
        kind,
        enabled,
    } = btn;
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
    let text_w = p
        .layout_no_wrap(text.to_string(), font.clone(), fg)
        .size()
        .x;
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

fn button_at(ui: &mut Ui, r: Rect, id: Id, btn: ButtonSpec, pal: &Palette) -> Response {
    let resp = ui.interact(
        r,
        id,
        if btn.enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    paint_button(ui, &resp, r, btn, pal);
    resp
}

pub(crate) fn custom_button(
    ui: &mut Ui,
    size: Vec2,
    text: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    pal: &Palette,
) -> Response {
    let (r, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    paint_button(
        ui,
        &resp,
        r,
        ButtonSpec {
            text,
            icon,
            kind,
            enabled,
        },
        pal,
    );
    resp
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_button_custom(
    ui: &Ui,
    resp: &Response,
    r: Rect,
    text: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    enabled: bool,
    pal: &Palette,
) {
    paint_button(
        ui,
        resp,
        r,
        ButtonSpec {
            text,
            icon,
            kind,
            enabled,
        },
        pal,
    );
}

pub(crate) fn icon_button(ui: &mut Ui, icon: Icon, tip: &str, pal: &Palette) -> bool {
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

pub(crate) fn format_time(t: f64) -> String {
    let t = t.max(0.);
    if t >= 60. {
        let m = (t / 60.).floor() as u64;
        let s = t - m as f64 * 60.;
        format!("{m}:{s:05.2}")
    } else {
        format!("{t:.2}")
    }
}

pub(crate) fn t(lang: Lang, en: &'static str, zh: &'static str) -> &'static str {
    if lang.zh() { zh } else { en }
}

pub(crate) fn pieces_text(lang: Lang, count: usize) -> String {
    if lang.zh() {
        format!("{count} 块")
    } else if count == 1 {
        "1 piece".into()
    } else {
        format!("{count} pieces")
    }
}

pub(crate) fn reasoning_name(lang: Lang, value: &str) -> &str {
    let value = value.trim();
    let is = |names: &[&str]| names.iter().any(|name| value.eq_ignore_ascii_case(name));
    if is(&["off", "none", "disabled"]) {
        t(lang, "Off", "关闭")
    } else if is(&["minimal"]) {
        t(lang, "Minimal", "最低")
    } else if is(&["low"]) {
        t(lang, "Low", "低")
    } else if is(&["medium"]) {
        t(lang, "Medium", "中")
    } else if is(&["high", "xhigh"]) {
        t(lang, "High", "高")
    } else if is(&["max", "ultra"]) {
        t(lang, "Max", "最高")
    } else {
        value
    }
}

struct NavItem<'a> {
    left: f32,
    width: f32,
    y: f32,
    icon: Icon,
    name: &'a str,
    active: bool,
    reveal: f32,
    id: &'static str,
}

fn nav_item(ui: &mut Ui, p: &Painter, pal: &Palette, item: NavItem) -> Response {
    let NavItem {
        left,
        width,
        y,
        icon,
        name,
        active,
        reveal,
        id,
    } = item;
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
    pub(crate) fn palette(&self) -> Palette {
        Palette::new(self.dark)
    }

    pub(crate) fn lang(&self) -> Lang {
        self.settings.appearance.lang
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
        raw.vline(
            r.right() - 0.5,
            bounds.y_range(),
            Stroke::new(1.0_f32, pal.line),
        );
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
        let toggle = ui.interact(
            toggle_r,
            ui.make_persistent_id("sidebar_toggle"),
            Sense::click(),
        );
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
        let lang = self.lang();
        toggle.on_hover_text(if self.sidebar_open {
            t(lang, "Collapse sidebar", "收起侧栏")
        } else {
            t(lang, "Expand sidebar", "展开侧栏")
        });

        let navs = [
            (
                Page::Simulator,
                t(lang, "Simulator", "魔方模拟"),
                Icon::Cube,
                "nav_sim",
            ),
            (
                Page::Agent,
                t(lang, "Agent Mode", "Agent 模式"),
                Icon::Bot,
                "nav_agent",
            ),
            (
                Page::Race,
                t(lang, "Multi-Agent Race", "多 Agent 竞速"),
                Icon::Flag,
                "nav_race",
            ),
        ];
        let mut y = r.top() + 76.;
        for (page, name, icon, id) in navs {
            let resp = nav_item(
                ui,
                &p,
                &pal,
                NavItem {
                    left: r.left(),
                    width: w,
                    y,
                    icon,
                    name,
                    active: self.page == page,
                    reveal,
                    id,
                },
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
            r.left() + 14. ..=(r.right() - 14.).max(r.left() + 14.),
            div_y,
            Stroke::new(1.0_f32, pal.line),
        );
        let theme_name = if self.dark {
            t(lang, "Dark mode", "深色模式")
        } else {
            t(lang, "Light mode", "浅色模式")
        };
        let theme_resp = nav_item(
            ui,
            &p,
            &pal,
            NavItem {
                left: r.left(),
                width: w,
                y: theme_y,
                icon: if self.dark { Icon::Moon } else { Icon::Sun },
                name: theme_name,
                active: false,
                reveal,
                id: "nav_theme",
            },
        );
        if theme_resp.clicked() {
            self.dark = !self.dark;
            apply_theme(ui.ctx(), self.dark);
        }
        if w < 120. {
            theme_resp.on_hover_text(t(lang, "Toggle theme", "切换深浅模式"));
        }
        let settings_resp = nav_item(
            ui,
            &p,
            &pal,
            NavItem {
                left: r.left(),
                width: w,
                y: settings_y,
                icon: Icon::Gear,
                name: t(lang, "Settings", "设置"),
                active: self.page == Page::Settings,
                reveal,
                id: "nav_settings",
            },
        );
        if settings_resp.clicked() {
            self.page = Page::Settings;
        }
        if w < 120. {
            settings_resp.on_hover_text(t(lang, "Settings", "设置"));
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

        let custom_palette = self.session.puzzle().palette().map(|colors| {
            colors
                .into_iter()
                .map(|[r, g, b]| C::from_rgb(r, g, b))
                .collect::<Vec<_>>()
        });
        let palette = custom_palette.as_deref().unwrap_or(&scene::PALETTE);
        let parts = self.session.observe();
        let unit = scene::fit_unit(&parts, scale);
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
                    let half = ui.input(|i| i.key_down(Key::Space));
                    self.drag_turn(hit, delta, scale, half);
                } else {
                    self.cam.orbit(delta);
                    d.start = pos;
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if r.contains(pos) {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
        }
        if !ptr.any_down() && self.drag.take().is_some() {
            self.release_drag(now);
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
        let lang = self.lang();
        if let Some((name, reason)) = &self.blocked {
            let contact;
            let why = match reason {
                Block::Contact { angle, .. } => {
                    contact = if lang.zh() {
                        format!("碰撞 · {:.1}°", angle.abs().to_degrees())
                    } else {
                        format!("Collision · {:.1}°", angle.abs().to_degrees())
                    };
                    &contact
                }
                Block::Straddles { .. } => t(lang, "Bandaged", "捆绑"),
                Block::WholePuzzle => t(lang, "Whole puzzle", "整体转动"),
                Block::FixedLayer { .. } => t(lang, "Fixed layer", "固定层"),
                Block::NoStop => t(lang, "No stop", "无停靠"),
                Block::EmptyLayer => t(lang, "Empty layer", "空层"),
                Block::UnknownTurn => t(lang, "Unknown move", "未知步骤"),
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

        let specs = cubes();
        let spec = &specs[self.cube.min(specs.len() - 1)];
        let status = if self.phase == Phase::Scrambling {
            t(lang, "Scrambling", "打乱中")
        } else if self.session.is_solved() {
            t(lang, "Solved", "已复原")
        } else {
            t(lang, "Unsolved", "未复原")
        };
        label(
            &p,
            pos2(r.left() + 24., r.top() + 24.),
            Align2::LEFT_TOP,
            spec.display_name(lang.zh()),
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

        if !self.settings.appearance.hide_axes {
            let at = pos2(r.right() - 46., r.top() + 44.);
            for (i, name) in ["R", "U", "F"].into_iter().enumerate() {
                let v = self
                    .cam
                    .vector(self.session.puzzle().frame() * glam::DVec3::AXES[i]);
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
    }

    fn control_panel(&mut self, ui: &mut Ui, panel: Rect, now: f64) {
        let pal = self.palette();
        let raw = ui.painter().clone();
        raw.rect_filled(panel, 0, pal.surface);
        raw.vline(
            panel.left() + 0.5,
            panel.y_range(),
            Stroke::new(1.0_f32, pal.line),
        );
        let pad = 20.;
        let x = panel.left() + pad;
        let w = (panel.width() - pad * 2.).max(0.);
        let y = panel.top() + 22.;
        let lang = self.lang();

        label(
            &raw,
            pos2(x, y),
            Align2::LEFT_TOP,
            t(lang, "Time", "用时"),
            12.,
            pal.muted,
        );
        raw.text(
            pos2(x, y + 17.),
            Align2::LEFT_TOP,
            format_time(self.elapsed(now)),
            FontId::monospace(30.),
            pal.ink,
        );
        let stat_y = y + 59.;
        label(
            &raw,
            pos2(x, stat_y),
            Align2::LEFT_CENTER,
            t(lang, "Moves", "步数"),
            13.,
            pal.muted,
        );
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
            ButtonSpec {
                text: t(lang, "Scramble", "打乱"),
                icon: Some(Icon::Shuffle),
                kind: BtnKind::Primary,
                enabled: true,
            },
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
            ButtonSpec {
                text: t(lang, "Reset", "复原"),
                icon: Some(Icon::Reset),
                kind: BtnKind::Secondary,
                enabled: true,
            },
            &pal,
        );
        if reset.clicked() {
            self.solve_reset();
        }

        let steps_r = rect(x, btn_y + 96., w, 36.);
        let steps = button_at(
            ui,
            steps_r,
            ui.make_persistent_id("steps_btn"),
            ButtonSpec {
                text: t(lang, "Moves list", "查看步骤"),
                icon: None,
                kind: BtnKind::Secondary,
                enabled: true,
            },
            &pal,
        );
        if steps.clicked() {
            self.steps_open = !self.steps_open;
        }

        let div2 = btn_y + 96. + 36. + 16.;
        raw.hline(x..=x + w, div2, Stroke::new(1.0_f32, pal.line));

        let selector_bottom = panel.bottom() - 14.;
        let selector_top = div2 + 14.;
        let specs = cubes();
        let zh = lang.zh();

        label(
            &raw,
            pos2(x, selector_top),
            Align2::LEFT_TOP,
            t(lang, "Puzzle", "魔方"),
            12.,
            pal.muted,
        );
        let search_r = rect(x, selector_top + 20., w, 38.);
        let search_resp = button_at(
            ui,
            search_r,
            ui.make_persistent_id("open_picker"),
            ButtonSpec {
                text: t(lang, "Search & choose", "搜索并选择魔方"),
                icon: Some(Icon::Search),
                kind: BtnKind::Secondary,
                enabled: true,
            },
            &pal,
        );
        if search_resp.clicked() {
            self.picker.open = true;
            self.picker.focus_search = true;
            self.picker.highlight = Some(self.cube);
        }

        let hist_top = search_r.bottom() + 16.;
        label(
            &raw,
            pos2(x, hist_top),
            Align2::LEFT_TOP,
            t(lang, "History", "历史记录"),
            12.,
            pal.muted,
        );
        label(
            &raw,
            pos2(x + w, hist_top + 2.),
            Align2::RIGHT_TOP,
            self.history.len().to_string(),
            12.,
            pal.muted,
        );
        let list_r = Rect::from_min_max(pos2(x, hist_top + 22.), pos2(x + w, selector_bottom));
        if self.history.is_empty() {
            label(
                &raw,
                list_r.center(),
                Align2::CENTER_CENTER,
                t(lang, "No history yet", "暂无历史记录"),
                12.5,
                pal.muted,
            );
        } else if list_r.height() > 10. {
            let mut clicked = None;
            let current = self.cube;
            let history = self.history.clone();
            ui.scope_builder(UiBuilder::new().max_rect(list_r), |ui| {
                ScrollArea::vertical()
                    .id_salt("history_list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0., 2.);
                        for &idx in &history {
                            let Some(spec) = specs.get(idx) else { continue };
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 44.),
                                Sense::click(),
                            );
                            let painter = ui.painter();
                            let selected = idx == current;
                            if selected {
                                painter.rect_filled(r, 4, with_alpha(pal.accent, 24));
                            } else if resp.hovered() {
                                painter.rect_filled(r, 4, pal.hover);
                            }
                            let text_clip =
                                Rect::from_min_max(r.min, pos2(r.right() - 26., r.max.y));
                            let text_painter = painter.with_clip_rect(text_clip);
                            label(
                                &text_painter,
                                pos2(r.left() + 10., r.center().y - 6.),
                                Align2::LEFT_CENTER,
                                spec.display_name(zh),
                                13.5,
                                if selected { pal.accent } else { pal.ink },
                            );
                            label(
                                &text_painter,
                                pos2(r.left() + 10., r.center().y + 9.),
                                Align2::LEFT_CENTER,
                                format!(
                                    "{} · {}",
                                    spec.display_size(zh),
                                    pieces_text(lang, spec.part_count)
                                ),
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

    fn cube_picker(&mut self, ctx: &Context) {
        if !self.picker.open {
            return;
        }
        let pal = self.palette();
        let lang = self.lang();
        let zh = lang.zh();
        let screen = ctx.screen_rect();
        let mut close = false;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }

        // Dim the page and close when the user clicks outside the dialog.
        Area::new(Id::new("picker_backdrop"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    r,
                    0,
                    Color32::from_black_alpha(if self.dark { 150 } else { 90 }),
                );
                if resp.clicked() {
                    close = true;
                }
            });

        let w = (screen.width() - 72.).clamp(560., 940.);
        let h = (screen.height() - 72.).clamp(440., 660.);
        let specs = cubes();
        let total = specs.len();
        let mut choose: Option<usize> = None;
        let mut toggle_sort = false;
        let mut new_category: Option<Option<Category>> = None;
        let mut new_highlight: Option<usize> = None;

        let q = self.picker.query.trim().to_lowercase();
        let mut matches: Vec<usize> = specs
            .iter()
            .enumerate()
            .filter(|(_, s)| self.picker.category.is_none_or(|c| s.category == c))
            .filter(|(_, s)| q.is_empty() || s.keywords.contains(&q))
            .map(|(i, _)| i)
            .collect();
        let name = |i: usize| specs[i].display_name(zh).to_lowercase();
        let cmp_name = |a: &usize, b: &usize| name(*a).cmp(&name(*b));
        let cmp_parts = |a: &usize, b: &usize| specs[*a].part_count.cmp(&specs[*b].part_count);
        match self.picker.sort {
            PickerSort::NameAsc => matches.sort_by(cmp_name),
            PickerSort::NameDesc => matches.sort_by(|a, b| cmp_name(b, a)),
            PickerSort::PartsAsc => {
                matches.sort_by(|a, b| cmp_parts(a, b).then_with(|| cmp_name(a, b)))
            }
            PickerSort::PartsDesc => {
                matches.sort_by(|a, b| cmp_parts(b, a).then_with(|| cmp_name(a, b)))
            }
        }
        let sort_label = match self.picker.sort {
            PickerSort::NameAsc => t(lang, "Sort: Name A–Z", "排序：名称 A–Z"),
            PickerSort::NameDesc => t(lang, "Sort: Name Z–A", "排序：名称 Z–A"),
            PickerSort::PartsAsc => t(lang, "Sort: Pieces low–high", "排序：零件少→多"),
            PickerSort::PartsDesc => t(lang, "Sort: Pieces high–low", "排序：零件多→少"),
        };

        let current_highlight = self.picker.highlight;
        let current_category = self.picker.category;
        let current_cube = self.cube;
        let history = self.history.clone();

        Window::new("cube_picker")
            .id(Id::new("cube_picker_window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_size([w, h])
            .anchor(Align2::CENTER_CENTER, [0., 0.])
            .order(Order::Foreground)
            .frame(
                Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.line_strong))
                    .corner_radius(CornerRadius::same(8)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 8.);
                ui.set_width(w);
                ui.add_space(14.);
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.label(
                        RichText::new(t(lang, "Choose a puzzle", "选择魔方"))
                            .size(19.)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(14.);
                        let (r, resp) = ui.allocate_exact_size(vec2(30., 30.), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 4, pal.hover);
                        }
                        icons::draw(
                            ui.painter(),
                            Icon::Close,
                            r.center(),
                            15.,
                            if resp.hovered() { pal.ink } else { pal.muted },
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            close = true;
                        }
                        ui.add_space(6.);
                        ui.label(
                            RichText::new(format!("{} / {}", matches.len(), total))
                                .size(12.)
                                .color(pal.muted),
                        );
                    });
                });

                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    let field_w = (ui.available_width() - 20.).max(100.);
                    let left = ui.cursor().min.x;
                    let top = ui.cursor().min.y;
                    let resp = ui.add_sized(
                        vec2(field_w, 36.),
                        TextEdit::singleline(&mut self.picker.query)
                            .id(Id::new("picker_search"))
                            .hint_text(t(
                                lang,
                                "Search name, series or keyword…",
                                "搜索名称、系列或关键词…",
                            ))
                            .desired_width(field_w)
                            .margin(Margin::symmetric(30, 9))
                            .font(FontId::proportional(13.5)),
                    );
                    if self.picker.focus_search {
                        resp.request_focus();
                        self.picker.focus_search = false;
                    }
                    icons::draw(
                        ui.painter(),
                        Icon::Search,
                        pos2(left + 15., top + 18.),
                        14.,
                        pal.muted,
                    );
                });

                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    let chip = |ui: &mut Ui, text: &str, selected: bool| -> bool {
                        let width = 26.
                            + text
                                .chars()
                                .map(|c| if c.is_ascii() { 7.4 } else { 13.5 })
                                .sum::<f32>();
                        custom_button(
                            ui,
                            vec2(width.max(46.), 28.),
                            text,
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
                    };
                    for (value, label) in [
                        (None, t(lang, "All", "全部")),
                        (Some(Category::Builtin), Category::Builtin.label(zh)),
                        (Some(Category::Cubic), Category::Cubic.label(zh)),
                        (Some(Category::OtherCubes), Category::OtherCubes.label(zh)),
                        (Some(Category::OtherForms), Category::OtherForms.label(zh)),
                    ] {
                        if chip(ui, label, current_category == value) {
                            new_category = Some(value);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(20.);
                        let width = 30.
                            + sort_label
                                .chars()
                                .map(|c| if c.is_ascii() { 7.2 } else { 13.2 })
                                .sum::<f32>();
                        if custom_button(
                            ui,
                            vec2(width.max(90.), 28.),
                            sort_label,
                            None,
                            BtnKind::Secondary,
                            true,
                            &pal,
                        )
                        .clicked()
                        {
                            toggle_sort = true;
                        }
                    });
                });

                let body_h = (ui.available_height() - 12.).max(120.);
                let preview_w = 256.;
                let list_w = (w - 20. - 16. - preview_w - 20.).max(180.);
                ui.horizontal(|ui| {
                    ui.add_space(20.);
                    ui.allocate_ui_with_layout(
                        vec2(list_w, body_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            if matches.is_empty() {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new(t(lang, "No matching puzzles", "未找到魔方"))
                                            .size(13.)
                                            .color(pal.muted),
                                    );
                                });
                                return;
                            }
                            ui.spacing_mut().item_spacing = vec2(0., 0.);
                            ScrollArea::vertical()
                                .id_salt("picker_list")
                                .auto_shrink([false, false])
                                .show_rows(ui, 46., matches.len(), |ui, range| {
                                    for row in range {
                                        let idx = matches[row];
                                        let spec = &specs[idx];
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 46.),
                                            Sense::click(),
                                        );
                                        let painter = ui.painter();
                                        let hovered = resp.hovered();
                                        let highlighted = current_highlight == Some(idx);
                                        let selected = idx == current_cube;
                                        if hovered {
                                            painter.rect_filled(r, 4, pal.hover);
                                        }
                                        if highlighted {
                                            painter.rect_filled(r, 4, with_alpha(pal.accent, 24));
                                            painter.rect_stroke(
                                                r,
                                                4,
                                                Stroke::new(1.0_f32, pal.accent),
                                                StrokeKind::Inside,
                                            );
                                        }
                                        let text_clip = Rect::from_min_max(
                                            r.min,
                                            pos2(r.right() - 26., r.max.y),
                                        );
                                        let text_painter = painter.with_clip_rect(text_clip);
                                        label(
                                            &text_painter,
                                            pos2(r.left() + 10., r.center().y - 7.),
                                            Align2::LEFT_CENTER,
                                            spec.display_name(zh),
                                            13.5,
                                            if highlighted || selected {
                                                pal.accent
                                            } else {
                                                pal.ink
                                            },
                                        );
                                        label(
                                            &text_painter,
                                            pos2(r.left() + 10., r.center().y + 10.),
                                            Align2::LEFT_CENTER,
                                            format!(
                                                "{} · {}",
                                                pieces_text(lang, spec.part_count),
                                                spec.display_size(zh)
                                            ),
                                            11.,
                                            if highlighted || selected {
                                                with_alpha(pal.accent, 190)
                                            } else {
                                                pal.muted
                                            },
                                        );
                                        if selected {
                                            icons::draw(
                                                painter,
                                                Icon::Check,
                                                pos2(r.right() - 15., r.center().y),
                                                13.,
                                                pal.accent,
                                            );
                                        }
                                        if hovered {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        if resp.clicked() {
                                            new_highlight = Some(idx);
                                        }
                                        if resp.double_clicked() {
                                            choose = Some(idx);
                                        }
                                    }
                                });
                        },
                    );

                    ui.add_space(8.);
                    ui.allocate_ui_with_layout(
                        vec2(preview_w, body_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(6., 6.);
                            let preview_r = ui.allocate_exact_size(
                                vec2(preview_w, (body_h - 150.).clamp(160., 300.)),
                                Sense::hover(),
                            );
                            let r = preview_r.0;
                            ui.painter().rect_filled(r, 6, pal.field);
                            ui.painter().rect_stroke(
                                r,
                                6,
                                Stroke::new(1.0_f32, pal.line),
                                StrokeKind::Inside,
                            );
                            if let Some(idx) = current_highlight
                                && self.picker.preview.as_ref().is_none_or(|(i, _)| *i != idx)
                            {
                                let board = std::panic::catch_unwind(|| Board::load(idx)).ok();
                                self.picker.preview = board.map(|board| (idx, board));
                            }
                            if let Some((idx, board)) = &self.picker.preview {
                                let custom = board.palette().map(|colors| {
                                    colors
                                        .into_iter()
                                        .map(|[r, g, b]| C::from_rgb(r, g, b))
                                        .collect::<Vec<_>>()
                                });
                                let palette = custom.as_deref().unwrap_or(&scene::PALETTE);
                                let center = r.center();
                                let scale = r.width().min(r.height()) * 0.72 / 5.94;
                                let parts = board.observe();
                                let unit = scene::fit_unit(&parts, scale);
                                let style = scene::RenderStyle {
                                    cut_lines: self.settings.appearance.cut_lines,
                                };
                                let p = ui.painter().with_clip_rect(r);
                                Scene::new_with_style(
                                    &parts,
                                    Camera::default(),
                                    center,
                                    unit,
                                    None,
                                    palette,
                                    style,
                                )
                                .draw(&p, None);
                                let spec = &specs[*idx];
                                label(
                                    &p,
                                    pos2(r.left() + 10., r.bottom() - 30.),
                                    Align2::LEFT_BOTTOM,
                                    spec.display_name(zh),
                                    13.,
                                    pal.ink,
                                );
                                label(
                                    &p,
                                    pos2(r.left() + 10., r.bottom() - 10.),
                                    Align2::LEFT_BOTTOM,
                                    format!(
                                        "{} · {}",
                                        pieces_text(lang, spec.part_count),
                                        spec.category.label(zh)
                                    ),
                                    11.,
                                    pal.muted,
                                );
                            } else {
                                label(
                                    &ui.painter().with_clip_rect(r),
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    t(lang, "Select a puzzle to preview", "选择魔方以查看预览"),
                                    12.5,
                                    pal.muted,
                                );
                            }

                            if let Some(idx) = self.picker.highlight {
                                let spec = &specs[idx];
                                ui.label(
                                    RichText::new(spec.display_name(zh))
                                        .size(15.)
                                        .color(pal.ink),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(spec.display_size(zh))
                                            .size(12.)
                                            .color(pal.muted),
                                    )
                                    .wrap(),
                                );
                                let info = format!(
                                    "{} · {}",
                                    spec.category.label(zh),
                                    pieces_text(lang, spec.part_count)
                                );
                                ui.label(RichText::new(info).size(12.).color(pal.muted));
                                let in_history = history.contains(&idx);
                                if in_history {
                                    ui.label(
                                        RichText::new(t(lang, "In history", "已玩过"))
                                            .size(12.)
                                            .color(pal.accent),
                                    );
                                }
                                ui.add_space(4.);
                                if custom_button(
                                    ui,
                                    vec2(preview_w, 36.),
                                    t(lang, "Choose puzzle", "选择此魔方"),
                                    None,
                                    BtnKind::Primary,
                                    true,
                                    &pal,
                                )
                                .clicked()
                                {
                                    choose = Some(idx);
                                }
                            } else {
                                ui.label(
                                    RichText::new(t(
                                        lang,
                                        "Pick a row to see details",
                                        "点击列表查看详情",
                                    ))
                                    .size(12.)
                                    .color(pal.muted),
                                );
                            }
                        },
                    );
                });
            });

        if let Some(category) = new_category {
            self.picker.category = category;
        }
        if toggle_sort {
            self.picker.sort = match self.picker.sort {
                PickerSort::NameAsc => PickerSort::PartsAsc,
                PickerSort::PartsAsc => PickerSort::PartsDesc,
                PickerSort::PartsDesc => PickerSort::NameDesc,
                PickerSort::NameDesc => PickerSort::NameAsc,
            };
        }
        if let Some(idx) = new_highlight {
            self.picker.highlight = Some(idx);
        }
        if self.picker.open {
            if let Some(idx) = choose {
                self.select_cube(idx);
                self.picker.preview = None;
                self.picker.open = false;
            } else if close {
                self.picker.open = false;
            }
        }
    }

    fn steps_window(&mut self, ctx: &Context) {
        if !self.steps_open {
            return;
        }
        let pal = self.palette();
        let lang = self.lang();
        let scramble = &self.scramble_moves;
        let moves = &self.user_moves;
        let mut open = true;
        Window::new(t(lang, "Moves", "步骤"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_pos(pos2(480., 100.))
            .default_size(vec2(300., 360.))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("steps_window_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 6.);
                        let scramble_title = if lang.zh() {
                            format!("打乱步骤 · {}", scramble.len())
                        } else {
                            format!("Scramble moves · {}", scramble.len())
                        };
                        ui.label(RichText::new(scramble_title).size(13.5).color(pal.ink));
                        token_flow(ui, &pal, lang, scramble, false);
                        ui.add_space(8.);
                        let moves_title = if lang.zh() {
                            format!("我的步骤 · {}", moves.len())
                        } else {
                            format!("Your moves · {}", moves.len())
                        };
                        ui.label(RichText::new(moves_title).size(13.5).color(pal.ink));
                        token_flow(ui, &pal, lang, moves, true);
                    });
            });
        self.steps_open = open;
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
        let lang = self.lang();
        let p = ui.painter().with_clip_rect(r);
        label(
            &p,
            pos2(r.left() + 36., r.top() + 36.),
            Align2::LEFT_CENTER,
            title,
            22.,
            pal.ink,
        );
        label(
            &p,
            r.center(),
            Align2::CENTER_CENTER,
            t(lang, "Coming soon", "暂未开放"),
            14.,
            pal.muted,
        );
    }

    fn settings_page(&mut self, ui: &mut Ui, r: Rect) {
        let pal = self.palette();
        let lang = self.lang();
        let mut lang_set = lang;
        let mut hide_axes = self.settings.appearance.hide_axes;
        let mut scramble_ratio = self.settings.appearance.scramble_ratio;
        let mut draft = self.settings.draft.take();
        let configs = self.settings.ai_configs.clone();
        let metadata_note = self.settings.metadata_notice.clone();
        let save_note = self.settings.notice.clone();
        let appearance_note = self.settings.appearance_notice.clone();
        let mcp_status = self.mcp_server.status();
        let mcp_note = self.settings.mcp_notice.clone();
        let mut mcp_enabled = self.settings.mcp.enabled;
        let mut mcp_host = self.settings.mcp.host.clone();
        let mut mcp_port_draft = self.settings.mcp_port_draft.clone();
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
                            ui.label(
                                RichText::new(t(lang, "Settings", "设置"))
                                    .size(24.)
                                    .color(pal.ink),
                            );
                            ui.add_space(6.);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8., 8.);
                                for (tab, name) in [
                                    (SettingsTab::General, t(lang, "General", "常规")),
                                    (SettingsTab::Appearance, t(lang, "Appearance", "外观")),
                                    (SettingsTab::Mcp, t(lang, "MCP", "MCP 服务")),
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
                            ui.label(
                                RichText::new(t(lang, "Language", "语言"))
                                    .size(15.)
                                    .color(pal.ink),
                            );
                            Frame::NONE
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0_f32, pal.line))
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(18, 16))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "Interface and puzzle name language",
                                            "界面与魔方名称的显示语言",
                                        ))
                                        .size(12.5)
                                        .color(pal.muted),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                                        for (value, name) in [(Lang::En, "English"), (Lang::Zh, "中文")] {
                                            let selected = lang_set == value;
                                            if custom_button(
                                                ui,
                                                vec2(104., 32.),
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
                                                lang_set = value;
                                            }
                                        }
                                    });
                                });

                            ui.add_space(14.);
                            ui.label(
                                RichText::new(t(
                                    lang,
                                    "Scramble length",
                                    "打乱步数比",
                                ))
                                .size(15.)
                                .color(pal.ink),
                            );
                            Frame::NONE
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0_f32, pal.line))
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(18, 16))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(t(
                                                lang,
                                                "Ratio to piece count",
                                                "相对于零件数量的比例",
                                            ))
                                            .size(14.)
                                            .color(pal.ink),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{:.2} ×",
                                                        scramble_ratio
                                                    ))
                                                    .size(12.5)
                                                    .color(pal.muted),
                                                );
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "Scramble turns are pieces × ratio (at least 20).",
                                            "打乱步数 = 零件数量 × 比例（至少 20 步）。",
                                        ))
                                        .size(12.5)
                                        .color(pal.muted),
                                    );
                                    ui.add_space(4.);
                                    ui.spacing_mut().slider_width =
                                        (ui.available_width() - 8.).max(80.);
                                    ui.add(
                                        Slider::new(&mut scramble_ratio, 0.2..=2.0)
                                            .show_value(false)
                                            .trailing_fill(true),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(t(lang, "Shorter", "更短"))
                                                .size(11.5)
                                                .color(pal.muted),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(t(lang, "Longer", "更长"))
                                                        .size(11.5)
                                                        .color(pal.muted),
                                                );
                                            },
                                        );
                                    });
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if custom_button(
                                                ui,
                                                vec2(96., 30.),
                                                t(lang, "Reset", "恢复默认"),
                                                None,
                                                BtnKind::Secondary,
                                                true,
                                                &pal,
                                            )
                                            .clicked()
                                            {
                                                scramble_ratio = default_scramble_ratio();
                                            }
                                        },
                                    );
                                });

                            ui.add_space(14.);
                            ui.label(
                                RichText::new(t(lang, "Puzzle metadata", "魔方元数据"))
                                    .size(15.)
                                    .color(pal.ink),
                            );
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
                                                RichText::new(t(
                                                    lang,
                                                    "Import puzzle metadata",
                                                    "导入魔方元数据",
                                                ))
                                                .size(14.)
                                                .color(pal.ink),
                                            );
                                            ui.label(
                                                RichText::new(t(
                                                    lang,
                                                    "JSON metadata catalog",
                                                    "JSON 元数据目录",
                                                ))
                                                .size(12.)
                                                .color(pal.muted),
                                            );
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if custom_button(
                                                ui,
                                                vec2(96., 32.),
                                                t(lang, "Choose file", "选择文件"),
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
                                ui.label(
                                    RichText::new(t(lang, "AI configs", "AI 配置"))
                                        .size(15.)
                                        .color(pal.ink),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if draft.is_none()
                                        && custom_button(
                                            ui,
                                            vec2(112., 32.),
                                            t(lang, "Add config", "添加配置"),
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
                                                t(lang, "Edit config", "编辑配置")
                                            } else {
                                                t(lang, "New config", "新建配置")
                                            })
                                            .size(14.)
                                            .color(pal.ink),
                                        );
                                        ui.add_space(2.);
                                        field_label(ui, t(lang, "Endpoint URL", "接口地址"), &pal);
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
                                        field_label(ui, t(lang, "Model", "模型"), &pal);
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
                                                    let text = if d.show_key {
                                                        t(lang, "Hide", "隐藏")
                                                    } else {
                                                        t(lang, "Show", "显示")
                                                    };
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
                                        field_label(
                                            ui,
                                            t(lang, "Reasoning level (optional)", "思考等级（可选）"),
                                            &pal,
                                        );
                                        let reasoning_options = [
                                            (None, t(lang, "Default", "默认")),
                                            (Some("off"), t(lang, "Off", "关闭")),
                                            (Some("low"), t(lang, "Low", "低")),
                                            (Some("medium"), t(lang, "Medium", "中")),
                                            (Some("high"), t(lang, "High", "高")),
                                            (Some("max"), t(lang, "Max", "最高")),
                                        ];
                                        let gap = 6.;
                                        let button_w = ((ui.available_width()
                                            - gap * (reasoning_options.len() as f32 - 1.))
                                            / reasoning_options.len() as f32)
                                            .clamp(46., 72.);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(gap, 6.);
                                            for (value, name) in reasoning_options {
                                                let selected = d.reasoning.as_deref() == value;
                                                let resp = custom_button(
                                                    ui,
                                                    vec2(button_w, 30.),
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
                                        ui.label(
                                            RichText::new(t(
                                                lang,
                                                "Off skips thinking; levels set reasoning effort (DeepSeek: low / high / max).",
                                                "关闭可跳过思考；档位对应模型的思考强度（DeepSeek 支持低 / 高 / 最高）。",
                                            ))
                                            .size(11.5)
                                            .color(pal.muted),
                                        );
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
                                                t(lang, "Save", "保存"),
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
                                                t(lang, "Cancel", "取消"),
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
                                                RichText::new(t(
                                                    lang,
                                                    "No AI configs yet",
                                                    "暂无 AI 配置",
                                                ))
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
                                                            meta.push_str(t(
                                                                lang,
                                                                "  ·  Reasoning ",
                                                                "  ·  思考 ",
                                                            ));
                                                            meta.push_str(reasoning_name(lang, r));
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
                                                            t(lang, "Delete", "删除"),
                                                            &pal,
                                                        ) {
                                                            delete_id = Some(cfg.id);
                                                        }
                                                        if icon_button(
                                                            ui,
                                                            Icon::Edit,
                                                            t(lang, "Edit", "编辑"),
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
                                    RichText::new(if lang.zh() {
                                        format!("保存失败：{msg}")
                                    } else {
                                        format!("Save failed: {msg}")
                                    })
                                        .size(12.5)
                                        .color(pal.accent),
                                );
                            }
                            } else if next_tab == SettingsTab::Mcp {
                            ui.label(
                                RichText::new(t(lang, "MCP server", "MCP 服务"))
                                    .size(15.)
                                    .color(pal.ink),
                            );
                            Frame::NONE
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0_f32, pal.line))
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(18, 16))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(t(
                                                lang,
                                                "Expose the live simulator",
                                                "开放当前魔方模拟界面",
                                            ))
                                            .size(14.)
                                            .color(pal.ink),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let label = if mcp_enabled {
                                                    t(lang, "Enabled", "已开启")
                                                } else {
                                                    t(lang, "Disabled", "已关闭")
                                                };
                                                if custom_button(
                                                    ui,
                                                    vec2(96., 32.),
                                                    label,
                                                    None,
                                                    if mcp_enabled {
                                                        BtnKind::Primary
                                                    } else {
                                                        BtnKind::Secondary
                                                    },
                                                    true,
                                                    &pal,
                                                )
                                                .clicked()
                                                {
                                                    mcp_enabled = !mcp_enabled;
                                                }
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "Uses the same tools and observation table as the internal cubex-agent, backed by the live board.",
                                            "复用内部 cubex-agent 的工具与观察表，直接读写当前模拟界面的真实局面。",
                                        ))
                                        .size(12.5)
                                        .color(pal.muted),
                                    );
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "Add the endpoint below to your coding agent as a Streamable HTTP MCP server.",
                                            "将下方端点作为 Streamable HTTP MCP 服务添加到 coding agent。",
                                        ))
                                        .size(12.5)
                                        .color(pal.muted),
                                    );
                                    field_label(ui, t(lang, "Host", "主机"), &pal);
                                    ui.add(
                                        TextEdit::singleline(&mut mcp_host)
                                            .id(ui.make_persistent_id("mcp_host"))
                                            .hint_text("127.0.0.1")
                                            .desired_width(f32::INFINITY)
                                            .margin(Margin::symmetric(10, 9))
                                            .font(FontId::proportional(13.5)),
                                    );
                                    field_label(ui, t(lang, "Port", "端口"), &pal);
                                    ui.add(
                                        TextEdit::singleline(&mut mcp_port_draft)
                                            .id(ui.make_persistent_id("mcp_port"))
                                            .hint_text("3845")
                                            .desired_width(140.)
                                            .margin(Margin::symmetric(10, 9))
                                            .font(FontId::proportional(13.5)),
                                    );
                                    let parsed_port =
                                        mcp_port_draft.trim().parse::<u16>().ok().filter(|&p| p != 0);
                                    if mcp_port_draft.trim().parse::<u16>().is_ok()
                                        && parsed_port.is_none()
                                    {
                                        ui.label(
                                            RichText::new(t(
                                                lang,
                                                "Port must be 1–65535",
                                                "端口需在 1–65535",
                                            ))
                                            .size(12.)
                                            .color(pal.accent),
                                        );
                                    }
                                    if let Some(error) = &mcp_status.error {
                                        ui.label(
                                            RichText::new(format!(
                                                "{}: {error}",
                                                t(lang, "Start failed", "启动失败")
                                            ))
                                            .size(12.5)
                                            .color(pal.accent),
                                        );
                                    } else if mcp_status.running {
                                        let endpoint = mcp_status
                                            .endpoint
                                            .clone()
                                            .unwrap_or_default();
                                        ui.label(
                                            RichText::new(format!("POST {endpoint}"))
                                                .size(12.5)
                                                .color(pal.muted),
                                        );
                                        ui.label(
                                            RichText::new(t(
                                                lang,
                                                "Health check: GET /health",
                                                "健康检查：GET /health",
                                            ))
                                            .size(12.)
                                            .color(pal.muted),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(t(lang, "Stopped", "未启动"))
                                                .size(12.5)
                                                .color(pal.muted),
                                        );
                                    }
                                    if let Some(msg) = &mcp_note {
                                        ui.label(
                                            RichText::new(if lang.zh() {
                                                format!("保存失败：{msg}")
                                            } else {
                                                format!("Save failed: {msg}")
                                            })
                                            .size(12.5)
                                            .color(pal.accent),
                                        );
                                    }
                                });
                            } else {
                                ui.label(
                                    RichText::new(t(lang, "Orientation", "方向指示"))
                                        .size(15.)
                                        .color(pal.ink),
                                );
                                Frame::NONE
                                    .fill(pal.surface)
                                    .stroke(Stroke::new(1.0_f32, pal.line))
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(18, 16))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(t(
                                                    lang,
                                                    "Hide orientation axes (UFR)",
                                                    "隐藏方向轴（UFR）",
                                                ))
                                                .size(14.)
                                                .color(pal.ink),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let on = !hide_axes;
                                                    let label_text = if hide_axes {
                                                        t(lang, "Hidden", "已隐藏")
                                                    } else {
                                                        t(lang, "Shown", "显示")
                                                    };
                                                    if custom_button(
                                                        ui,
                                                        vec2(92., 30.),
                                                        label_text,
                                                        None,
                                                        if on {
                                                            BtnKind::Secondary
                                                        } else {
                                                            BtnKind::Primary
                                                        },
                                                        true,
                                                        &pal,
                                                    )
                                                    .clicked()
                                                    {
                                                        hide_axes = !hide_axes;
                                                    }
                                                },
                                            );
                                        });
                                        ui.label(
                                            RichText::new(t(
                                                lang,
                                                "Hide the R / U / F axis guide on the puzzle stage.",
                                                "隐藏魔方舞台右上角的 R / U / F 方向轴。",
                                            ))
                                            .size(12.5)
                                            .color(pal.muted),
                                        );
                                    });

                                ui.add_space(14.);
                                ui.label(
                                    RichText::new(t(lang, "Puzzle appearance", "魔方外观"))
                                        .size(15.)
                                        .color(pal.ink),
                                );
                                Frame::NONE
                                    .fill(pal.surface)
                                    .stroke(Stroke::new(1.0_f32, pal.line))
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(18, 16))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(t(
                                                    lang,
                                                    "Cut line contrast",
                                                    "切割线深浅",
                                                ))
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
                                            RichText::new(t(
                                                lang,
                                                "Adjust how visible the cut lines between stickers are.",
                                                "调整魔方贴纸之间切割线的明显程度",
                                            ))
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
                                                RichText::new(t(lang, "Subtle", "不明显"))
                                                    .size(11.5)
                                                    .color(pal.muted),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(t(lang, "Strong", "明显"))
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
                                                    t(lang, "Reset defaults", "恢复默认"),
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
                                        RichText::new(if lang.zh() {
                                            format!("保存失败：{msg}")
                                        } else {
                                            format!("Save failed: {msg}")
                                        })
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
        let appearance = &mut self.settings.appearance;
        let changed = cut_changed
            || appearance.hide_axes != hide_axes
            || (appearance.scramble_ratio - scramble_ratio).abs() > 1e-6
            || appearance.lang != lang_set;
        appearance.cut_lines = cut_lines.clamp(0., 1.);
        appearance.hide_axes = hide_axes;
        appearance.scramble_ratio = scramble_ratio.clamp(0.2, 2.);
        appearance.lang = lang_set;
        if changed {
            self.persist_appearance();
        }
        if metadata_clicked {
            self.settings.metadata_notice = Some(if lang.zh() {
                "导入功能尚未接入".into()
            } else {
                "Import is not available yet".into()
            });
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
        if save_clicked && let Some(d) = draft.as_mut() {
            let base_url = d.base_url.trim().to_string();
            let model = d.model.trim().to_string();
            let api_key = d.api_key.trim().to_string();
            if base_url.is_empty() || model.is_empty() || api_key.is_empty() {
                d.error = Some(if lang.zh() {
                    "请填写接口地址、模型和 API Key".into()
                } else {
                    "Fill in the endpoint, model and API key".into()
                });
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
        self.settings.mcp_port_draft = mcp_port_draft.clone();
        let previous_mcp = self.settings.mcp.clone();
        self.settings.mcp.enabled = mcp_enabled;
        let host = mcp_host.trim();
        if !host.is_empty() {
            self.settings.mcp.host = host.to_owned();
        }
        if let Ok(port) = mcp_port_draft.trim().parse::<u16>()
            && port != 0
        {
            self.settings.mcp.port = port;
        }
        if self.settings.mcp != previous_mcp {
            self.persist_mcp();
        }
    }
}

fn field_label(ui: &mut Ui, text: &str, pal: &Palette) {
    ui.label(RichText::new(text).size(12.5).color(pal.muted));
}

fn token_flow(ui: &mut Ui, pal: &Palette, lang: Lang, moves: &[String], highlight_last: bool) {
    if moves.is_empty() {
        ui.add_space(2.);
        ui.label(
            RichText::new(t(lang, "No moves yet", "暂无步骤"))
                .size(12.5)
                .color(pal.muted),
        );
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
            p.rect_filled(
                r,
                3,
                if last {
                    with_alpha(pal.accent, 28)
                } else {
                    pal.field
                },
            );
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
        self.sync_mcp(ctx);
        let dt_for_agent = ctx.input(|i| i.stable_dt).clamp(0., 0.05);
        self.agent.poll(dt_for_agent, ctx);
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
                let content =
                    Rect::from_min_max(pos2(bounds.left() + side_w, bounds.top()), bounds.max);
                match self.page {
                    Page::Simulator => self.simulator(ui, content, now),
                    Page::Agent => self.agent_page(ui, content, now),
                    Page::Race => self.placeholder_page(
                        ui,
                        content,
                        t(self.lang(), "Multi-Agent Race", "多 Agent 竞速"),
                    ),
                    Page::Settings => self.settings_page(ui, content),
                }
            });

        if self.page == Page::Simulator {
            self.steps_window(ctx);
        }
        self.cube_picker(ctx);

        if self.phase == Phase::Playing
            || self.phase == Phase::Scrambling
            || !self.queue.is_empty()
            || self.animation.is_some()
        {
            ctx.request_repaint();
        }
    }
}
