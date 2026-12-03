//! Colors and global style.

use egui::{Color32, CornerRadius, Stroke, Theme, Visuals};

pub const BG: Color32 = Color32::from_rgb(12, 13, 18);
pub const PANEL: Color32 = Color32::from_rgb(18, 20, 27);
pub const SURFACE: Color32 = Color32::from_rgb(26, 29, 38);
pub const SURFACE_HI: Color32 = Color32::from_rgb(36, 40, 52);
pub const BORDER: Color32 = Color32::from_rgb(40, 44, 58);
pub const TEXT: Color32 = Color32::from_rgb(230, 232, 240);
pub const TEXT_DIM: Color32 = Color32::from_rgb(140, 146, 165);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(90, 96, 115);
pub const ACCENT: Color32 = Color32::from_rgb(34, 211, 238);
pub const ACCENT2: Color32 = Color32::from_rgb(168, 85, 247);
pub const ACCENT3: Color32 = Color32::from_rgb(236, 72, 153);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

/// Linear blend between two colors.
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// The signature cyan → violet → pink gradient.
pub fn gradient(t: f32) -> Color32 {
    if t < 0.5 { lerp(ACCENT, ACCENT2, t * 2.0) } else { lerp(ACCENT2, ACCENT3, (t - 0.5) * 2.0) }
}

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = BG;
    v.faint_bg_color = Color32::from_rgb(22, 24, 32);
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT2.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, ACCENT);

    let r = CornerRadius::same(7);
    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.weak_bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    v.widgets.noninteractive.corner_radius = r;
    for (w, bg) in [
        (&mut v.widgets.inactive, SURFACE),
        (&mut v.widgets.hovered, SURFACE_HI),
        (&mut v.widgets.active, Color32::from_rgb(48, 53, 70)),
        (&mut v.widgets.open, SURFACE_HI),
    ] {
        w.bg_fill = bg;
        w.weak_bg_fill = bg;
        w.corner_radius = r;
        w.bg_stroke = Stroke::NONE;
    }
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    v.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER);

    ctx.set_visuals_of(Theme::Dark, v);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.slider_rail_height = 4.0;
        s.spacing.interact_size.y = 26.0;
        s.spacing.scroll.floating = true;
    });
}
