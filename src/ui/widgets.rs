//! Custom painted controls: transport buttons, the waveform seek bar, the volume slider.

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2, vec2};

use super::theme;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
}

fn paint_icon(painter: &egui::Painter, icon: Icon, c: Pos2, s: f32, color: Color32) {
    let tri = |painter: &egui::Painter, x: f32, dir: f32| {
        painter.add(Shape::convex_polygon(
            vec![pos2(x, c.y - s), pos2(x + dir * s * 1.3, c.y), pos2(x, c.y + s)],
            color,
            Stroke::NONE,
        ));
    };
    match icon {
        Icon::Play => {
            tri(painter, c.x - s * 0.5, 1.0);
        }
        Icon::Pause => {
            let w = s * 0.42;
            for dx in [-s * 0.45, s * 0.45] {
                painter.rect_filled(
                    Rect::from_center_size(pos2(c.x + dx, c.y), vec2(w, s * 2.0)),
                    CornerRadius::same(2),
                    color,
                );
            }
        }
        Icon::Next => {
            tri(painter, c.x - s * 0.9, 1.0);
            painter.rect_filled(
                Rect::from_min_size(pos2(c.x + s * 0.45, c.y - s), vec2(s * 0.3, s * 2.0)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::Prev => {
            tri(painter, c.x + s * 0.9, -1.0);
            painter.rect_filled(
                Rect::from_min_size(pos2(c.x - s * 0.75, c.y - s), vec2(s * 0.3, s * 2.0)),
                CornerRadius::same(1),
                color,
            );
        }
    }
}

/// A circular transport button. `primary` gets the gradient-filled hero treatment.
pub fn transport_button(ui: &mut Ui, icon: Icon, size: f32, primary: bool, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = resp.on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let c = rect.center();
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        let r = size * 0.5 * (1.0 + 0.04 * hover) * if resp.is_pointer_button_down_on() { 0.94 } else { 1.0 };
        if primary {
            // Soft glow + gradient disc.
            for i in 0..6 {
                let t = i as f32 / 6.0;
                p.circle_filled(c, r + 8.0 * (1.0 - t), theme::ACCENT2.gamma_multiply(0.03 + 0.04 * hover));
            }
            let mut mesh = egui::Mesh::default();
            let n = 48;
            let center_idx = mesh.vertices.len() as u32;
            mesh.colored_vertex(c, theme::lerp(theme::ACCENT, theme::ACCENT2, 0.5));
            for k in 0..=n {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                let pt = c + vec2(a.cos(), a.sin()) * r;
                let t = (pt.x - (c.x - r)) / (2.0 * r) * 0.6 + (pt.y - (c.y - r)) / (2.0 * r) * 0.4;
                mesh.colored_vertex(pt, theme::lerp(theme::ACCENT, theme::ACCENT2, t));
            }
            for k in 0..n as u32 {
                mesh.add_triangle(center_idx, center_idx + 1 + k, center_idx + 2 + k);
            }
            p.add(Shape::mesh(mesh));
            paint_icon(p, icon, c, size * 0.2, Color32::WHITE);
        } else {
            if hover > 0.0 {
                p.circle_filled(c, r, theme::SURFACE_HI.gamma_multiply(hover));
            }
            let col = theme::lerp(theme::TEXT_DIM, Color32::WHITE, hover);
            paint_icon(p, icon, c, size * 0.22, col);
        }
    }
    resp
}

/// A small text/emoji toggle button that lights up when active.
pub fn toggle_icon(ui: &mut Ui, text: &str, active: bool, tooltip: &str) -> Response {
    let size = vec2(32.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
        if hover > 0.0 {
            p.circle_filled(rect.center(), 16.0, theme::SURFACE_HI.gamma_multiply(hover));
        }
        let color = if active { theme::ACCENT } else { theme::lerp(theme::TEXT_DIM, theme::TEXT, hover) };
        p.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(16.0), color);
        if active {
            p.circle_filled(rect.center() + vec2(0.0, 13.0), 2.0, theme::ACCENT);
        }
    }
    resp
}

pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "--:--".into();
    }
    let s = secs as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub struct SeekBar<'a> {
    pub position: f64,
    pub duration: f64,
    pub peaks: Option<(&'a [f32], f64)>,
    pub enabled: bool,
}

/// Draws the waveform seek bar. Returns `Some(secs)` when the user seeks.
pub fn seek_bar(ui: &mut Ui, bar: SeekBar<'_>, height: f32) -> Option<f64> {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let p = ui.painter_at(rect.expand(2.0));
    let dur = bar.duration.max(0.001);
    let frac_of = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;

    // While dragging, preview the drag position instead of the playhead.
    let drag_id = resp.id.with("drag");
    let mut drag: Option<f64> = ui.ctx().data(|d| d.get_temp(drag_id));
    let mut seek = None;
    if bar.enabled {
        if let Some(pos) = resp.interact_pointer_pos()
            && (resp.dragged() || resp.drag_started()) {
                drag = Some(frac_of(pos.x) * dur);
            }
        if resp.drag_stopped() {
            seek = drag.take();
        } else if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos() {
                seek = Some(frac_of(pos.x) * dur);
            }
        ui.ctx().data_mut(|d| match drag {
            Some(v) => {
                d.insert_temp(drag_id, v);
            }
            None => d.remove::<f64>(drag_id),
        });
    }
    let shown = drag.or(seek).unwrap_or(bar.position);
    let play_x = rect.left() + rect.width() * (shown / dur).clamp(0.0, 1.0) as f32;
    let hover_x = resp.hover_pos().map(|p| p.x).filter(|_| bar.enabled);

    match bar.peaks.filter(|(p, _)| !p.is_empty()) {
        Some((peaks, secs)) => {
            let bar_w = 3.0;
            let gap = 1.5;
            let n = ((rect.width() + gap) / (bar_w + gap)).floor().max(1.0) as usize;
            let mid = rect.center().y;
            let covered = (secs / dur).clamp(0.0, 1.0);
            for i in 0..n {
                let t0 = i as f64 / n as f64;
                let t1 = (i + 1) as f64 / n as f64;
                // Peaks cover `secs`, which may differ slightly from the reported duration.
                let a = ((t0 / covered.max(1e-6)) * peaks.len() as f64) as usize;
                let b = (((t1 / covered.max(1e-6)) * peaks.len() as f64) as usize).max(a + 1);
                let amp = if a < peaks.len() {
                    peaks[a..b.min(peaks.len())].iter().copied().fold(0.0f32, f32::max)
                } else {
                    0.0
                };
                let h = (amp.powf(0.8) * (rect.height() * 0.5 - 2.0)).max(1.0);
                let x = rect.left() + i as f32 * (bar_w + gap);
                let r = Rect::from_min_max(pos2(x, mid - h), pos2(x + bar_w, mid + h));
                let played = x + bar_w * 0.5 <= play_x;
                let color = if played {
                    theme::gradient(i as f32 / n as f32)
                } else if hover_x.is_some_and(|hx| x <= hx) {
                    theme::TEXT_FAINT
                } else {
                    theme::SURFACE_HI
                };
                p.rect_filled(r, CornerRadius::same(1), color);
            }
        }
        None => {
            let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
            p.rect_filled(track, CornerRadius::same(2), theme::SURFACE_HI);
            let played = Rect::from_min_max(track.min, pos2(play_x, track.max.y));
            p.rect_filled(played, CornerRadius::same(2), theme::ACCENT);
            p.circle_filled(pos2(play_x, rect.center().y), if resp.hovered() { 7.0 } else { 5.0 }, Color32::WHITE);
        }
    }

    if bar.enabled {
        p.line_segment(
            [pos2(play_x, rect.top()), pos2(play_x, rect.bottom())],
            Stroke::new(2.0, Color32::WHITE.gamma_multiply(0.9)),
        );
        if let Some(hx) = hover_x {
            let t = frac_of(hx) * dur;
            p.line_segment([pos2(hx, rect.top()), pos2(hx, rect.bottom())], Stroke::new(1.0, theme::TEXT_DIM));
            let label = format_time(t);
            let galley = p.layout_no_wrap(label, FontId::monospace(11.0), Color32::WHITE);
            let x = (hx - galley.size().x * 0.5).clamp(rect.left(), rect.right() - galley.size().x);
            let bg = Rect::from_min_size(pos2(x - 4.0, rect.top() - 2.0), galley.size() + vec2(8.0, 4.0));
            p.rect_filled(bg, CornerRadius::same(4), theme::BG.gamma_multiply(0.9));
            p.galley(pos2(x, rect.top()), galley, Color32::WHITE);
        }
    }
    if bar.enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    seek
}

/// Horizontal volume slider with a gradient fill. Returns true if changed.
pub fn volume_slider(ui: &mut Ui, value: &mut f32, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    let mut changed = false;
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked()) {
            let v = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        if scroll != 0.0 {
            *value = (*value + scroll * 0.002).clamp(0.0, 1.0);
            changed = true;
        }
    }
    let p = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
    p.rect_filled(track, CornerRadius::same(2), theme::SURFACE_HI);
    let x = rect.left() + rect.width() * *value;
    let filled = Rect::from_min_max(track.min, pos2(x, track.max.y));
    p.rect_filled(filled, CornerRadius::same(2), theme::lerp(theme::ACCENT, theme::ACCENT2, *value));
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered() || resp.dragged());
    p.circle_filled(pos2(x, rect.center().y), 4.0 + 2.5 * hover, Color32::WHITE);
    resp.on_hover_text(format!("Volume {:.0}%", *value * 100.0));
    changed
}
