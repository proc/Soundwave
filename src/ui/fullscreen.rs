//! Full-screen "now playing": the album artwork blurred across the screen, large artwork and
//! titles, and the visualizer either filling the screen behind them or running along the
//! bottom. Controls fade in when the mouse moves and the cursor hides when it rests.

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Mesh, Rect, RichText, Sense, Shape, TextureHandle,
    Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

use super::app::{App, FullscreenState, Status};
use super::theme;
use super::visualizer::VizMode;
use super::widgets::{self, Icon, SeekBar, format_time};
use crate::engine::meta::TagInfo;
use crate::playlist::Track;

const CONTROLS_IDLE: Duration = Duration::from_millis(2500);
const FLASH: f32 = 1.6;
const CONTROLS_H: f32 = 104.0;
const UV: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

impl App {
    pub(super) fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        if on == self.fs.on {
            return;
        }
        if on {
            let native = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);
            self.fs = FullscreenState {
                on: true,
                was_native: native,
                native_seen: native,
                last_motion: Some(Instant::now()),
                last_pointer: None,
                mode_flash: Some(Instant::now()),
            };
            if !native {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
            }
        } else {
            self.fs.on = false;
            if !self.fs.was_native {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
        }
    }

    /// Leaves the full-screen view when the window leaves OS full screen some other way (the
    /// macOS green button or gesture, a window manager shortcut).
    pub(super) fn sync_fullscreen(&mut self, ctx: &egui::Context) {
        if !self.fs.on {
            return;
        }
        match ctx.input(|i| i.viewport().fullscreen) {
            Some(true) => self.fs.native_seen = true,
            Some(false) if self.fs.native_seen => self.fs.on = false,
            _ => {}
        }
    }

    pub(super) fn set_viz_mode(&mut self, mode: VizMode) {
        self.viz_mode = mode;
        self.fs.mode_flash = Some(Instant::now());
    }

    pub(super) fn fullscreen_view(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        let now = Instant::now();

        // Background: click toggles play, double-click leaves full screen. Allocated first so the
        // controls drawn later take the pointer.
        let bg = ui.interact(rect, egui::Id::unique("soundwave-fs-bg"), Sense::click());
        if bg.double_clicked() {
            self.set_fullscreen(&ctx, false);
        } else if bg.clicked() {
            self.toggle_play();
        }

        // Controls show on mouse movement and while paused.
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        if pointer != self.fs.last_pointer || ctx.input(|i| i.pointer.any_down()) {
            self.fs.last_pointer = pointer;
            self.fs.last_motion = Some(now);
        }
        let active = self.fs.last_motion.is_some_and(|t| now - t < CONTROLS_IDLE) || (self.status != Status::Playing && self.listen.is_none());
        let controls_a = ctx.animate_bool_with_time(egui::Id::unique("soundwave-fs-controls"), active, 0.3);
        if controls_a == 0.0 {
            ctx.set_cursor_icon(CursorIcon::None);
        }
        if active {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        let (track, art, backdrop, tags) = match &self.listen {
            // Visualizing another player: its titles and artwork.
            Some(l) => (Some(l.display_track()), l.art.clone(), l.backdrop.clone(), Default::default()),
            None => {
                let cover = self.cover.as_ref().filter(|c| Some(c.id) == self.now);
                (
                    self.now.and_then(|id| self.playlist.lock().get(id).cloned()),
                    cover.and_then(|c| c.texture.clone()),
                    cover.and_then(|c| c.backdrop.clone()),
                    cover.map(|c| c.tags.clone()).unwrap_or_default(),
                )
            }
        };
        let beat = self.viz.beat();

        // 1. Backdrop (not the blurred artwork when track info is hidden).
        let hide_info = self.fs_hide_info;
        match backdrop.as_ref().filter(|_| !hide_info) {
            Some(tex) => {
                let side = rect.width().max(rect.height()) * (1.1 + beat * 0.015);
                painter.image(tex.id(), Rect::from_center_size(rect.center(), vec2(side, side)), UV, Color32::from_gray(100));
            }
            None => gradient(
                &painter,
                rect,
                [theme::ACCENT2.gamma_multiply(0.22), theme::BG, theme::ACCENT.gamma_multiply(0.12), theme::BG],
            ),
        }
        // Darken toward the bottom so titles and controls stay legible.
        let lower = Rect::from_min_max(pos2(rect.left(), rect.top() + rect.height() * 0.3), rect.max);
        gradient(&painter, lower, [Color32::TRANSPARENT, Color32::TRANSPARENT, Color32::from_black_alpha(200), Color32::from_black_alpha(200)]);

        // 2. Visualizer and artwork.
        let margin = (rect.height() * 0.06).clamp(24.0, 72.0);
        let content = rect.shrink(margin);
        let info = Rect::from_min_max(content.min, pos2(content.right(), content.bottom() - CONTROLS_H * 0.6));
        let mode = self.viz_mode;
        let big = (rect.height() * 0.045).clamp(22.0, 52.0);

        match mode {
            // Visualizer only: it gets the whole screen above the controls.
            _ if hide_info => {
                if mode != VizMode::Off {
                    let viz_rect = if mode.is_backdrop() { rect } else { info };
                    self.viz.draw(mode, &painter, viz_rect);
                }
            }
            VizMode::Halo => {
                let viz_rect = Rect::from_min_max(info.min, pos2(info.right(), info.bottom() - big * 3.2));
                self.viz.draw(mode, &painter, viz_rect);
                let (c, r0) = self.viz.halo_geometry(viz_rect);
                let r = (r0 * 0.86).min(255.0);
                draw_art(ui, art.as_ref(), Rect::from_center_size(c, vec2(r * 2.0, r * 2.0)), r, 0.0);
                let text = Rect::from_min_max(pos2(info.left(), viz_rect.bottom()), info.max);
                titles(ui, text, Align::Center, track.as_ref(), &tags, big * 0.8);
            }
            m if m.is_backdrop() => {
                self.viz.draw(mode, &painter, rect);
                // Artwork card in the lower left.
                let size = (rect.height() * 0.2).clamp(100.0, 240.0);
                let art_rect = Rect::from_min_size(pos2(info.left(), info.bottom() - size), vec2(size, size));
                draw_art(ui, art.as_ref(), art_rect, 10.0, beat);
                let text = Rect::from_min_max(
                    pos2(art_rect.right() + 28.0, art_rect.top()),
                    pos2((art_rect.right() + 28.0 + 720.0).min(info.right()), art_rect.bottom()),
                );
                titles_vcentered(ui, text, track.as_ref(), &tags, big * 0.85);
            }
            _ => {
                // Artwork and titles side by side above a visualizer band (or alone with Off).
                let top = if mode == VizMode::Off {
                    info
                } else {
                    let split = info.top() + info.height() * 0.6;
                    let viz_rect = Rect::from_min_max(pos2(rect.left() + margin, split + 16.0), pos2(rect.right() - margin, info.bottom()));
                    self.viz.draw(mode, &painter, viz_rect);
                    Rect::from_min_max(info.min, pos2(info.right(), split))
                };
                let size = (top.height() * 0.86).min(top.width() * 0.4).min(520.0);
                let text_w = (top.width() - size - 48.0).clamp(0.0, 620.0);
                let left = top.center().x - (size + 48.0 + text_w) * 0.5;
                let art_rect = Rect::from_min_size(pos2(left, top.center().y - size * 0.5), vec2(size, size));
                draw_art(ui, art.as_ref(), art_rect, 14.0, beat);
                let text = Rect::from_min_max(pos2(art_rect.right() + 48.0, art_rect.top()), pos2(art_rect.right() + 48.0 + text_w, art_rect.bottom()));
                titles_vcentered(ui, text, track.as_ref(), &tags, big);
            }
        }

        // 3. Visualizer name, briefly, after switching.
        if let Some(t) = self.fs.mode_flash {
            let age = (now - t).as_secs_f32();
            if age < FLASH {
                let a = ((FLASH - age) / 0.4).min(1.0);
                let label = format!("{}   ·   V / Shift+V to change   ·   H to hide info   ·   Esc to exit", mode.label());
                let galley = painter.layout_no_wrap(label, FontId::proportional(15.0), Color32::WHITE.gamma_multiply(a));
                let pill = Rect::from_center_size(pos2(rect.center().x, rect.top() + 36.0), galley.size() + vec2(28.0, 14.0));
                painter.rect_filled(pill, CornerRadius::same(255), Color32::from_black_alpha((150.0 * a) as u8));
                painter.galley(pill.center() - galley.size() * 0.5, galley, Color32::WHITE);
                ctx.request_repaint();
            } else {
                self.fs.mode_flash = None;
            }
        }

        // 4. Controls.
        if controls_a > 0.0 {
            let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - CONTROLS_H - 24.0), rect.max);
            gradient(&painter, bar, [Color32::TRANSPARENT, Color32::TRANSPARENT, Color32::from_black_alpha(170), Color32::from_black_alpha(170)]);
            let inner = Rect::from_min_max(pos2(rect.left() + margin, rect.bottom() - CONTROLS_H), pos2(rect.right() - margin, rect.bottom() - 10.0));
            ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)), |ui| {
                ui.set_opacity(controls_a);
                self.fullscreen_controls(ui);
            });
        }
    }

    fn fullscreen_controls(&mut self, ui: &mut Ui) {
        let (_, pos) = self.position();
        let dur = self.duration();
        let listening = self.listen.is_some();
        if listening {
            ui.add_space(14.0);
            ui.label(RichText::new("LISTENING · SYSTEM AUDIO").size(12.0).strong().color(theme::ACCENT));
            ui.add_space(4.0);
        } else {
            self.fullscreen_seek(ui, pos, dur);
        }
        let row = ui.available_rect_before_wrap();
        let third = row.width() / 3.0;
        let h = 56.0;
        let cell = |i: f32| Rect::from_min_size(row.min + vec2(third * i, 0.0), vec2(third, h));

        ui.scope_builder(UiBuilder::new().max_rect(cell(0.0)).layout(Layout::left_to_right(Align::Center)), |ui| {
            if widgets::toggle_icon(ui, "◀", false, "Previous visualizer (Shift+V)").clicked() {
                self.set_viz_mode(self.viz_mode.prev());
            }
            ui.label(RichText::new(self.viz_mode.label()).size(14.0).color(theme::TEXT));
            if widgets::toggle_icon(ui, "▶", false, "Next visualizer (V)").clicked() {
                self.set_viz_mode(self.viz_mode.next());
            }
            ui.add_space(10.0);
            let tip = if self.fs_hide_info { "Show artwork and titles (H)" } else { "Hide artwork and titles (H)" };
            if widgets::toggle_icon(ui, "ℹ", !self.fs_hide_info, tip).clicked() {
                self.fs_hide_info = !self.fs_hide_info;
            }
        });
        ui.scope_builder(UiBuilder::new().max_rect(cell(1.0)).layout(Layout::left_to_right(Align::Center)), |ui| {
            if listening {
                let b = egui::Button::new(RichText::new("🎧  Stop listening").size(15.0)).min_size(vec2(170.0, 40.0)).corner_radius(20);
                ui.add_space(((ui.available_width() - 170.0) * 0.5).max(0.0));
                if ui.add(b).on_hover_text("Back to Soundwave's own playback (I)").clicked() {
                    self.toggle_listen();
                }
                return;
            }
            let w = 40.0 * 2.0 + 56.0 + 8.0 * 2.0;
            ui.add_space(((ui.available_width() - w) * 0.5).max(0.0));
            if widgets::transport_button(ui, Icon::Prev, 40.0, false, "Previous (P)").clicked() {
                self.prev();
            }
            let icon = if self.status == Status::Playing { Icon::Pause } else { Icon::Play };
            if widgets::transport_button(ui, icon, 56.0, true, "Play / Pause (Space)").clicked() {
                self.toggle_play();
            }
            if widgets::transport_button(ui, Icon::Next, 40.0, false, "Next (N)").clicked() {
                self.next();
            }
        });
        ui.scope_builder(UiBuilder::new().max_rect(cell(2.0)).layout(Layout::right_to_left(Align::Center)), |ui| {
            if widgets::toggle_icon(ui, "⛶", true, "Exit full screen (Esc)").clicked() {
                let ctx = ui.ctx().clone();
                self.set_fullscreen(&ctx, false);
            }
            if listening {
                return;
            }
            ui.add_space(6.0);
            let mut v = self.volume;
            if widgets::volume_slider(ui, &mut v, 110.0) {
                self.set_volume(v);
            }
            let vol_icon = if self.muted || self.volume == 0.0 { "🔇" } else if self.volume < 0.5 { "🔉" } else { "🔊" };
            if widgets::toggle_icon(ui, vol_icon, false, "Mute (M)").clicked() {
                self.toggle_mute();
            }
        });
        ui.allocate_rect(Rect::from_min_size(row.min, vec2(row.width(), h)), Sense::hover());
    }

    fn fullscreen_seek(&mut self, ui: &mut Ui, pos: f64, dur: Option<f64>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format_time(pos)).monospace().color(theme::TEXT));
            let avail = ui.available_width() - 52.0;
            ui.allocate_ui(vec2(avail, 32.0), |ui| {
                let peaks = self.waveform.as_ref().filter(|w| Some(w.id) == self.now).map(|w| (w.peaks.as_slice(), w.seconds));
                let bar = SeekBar { position: pos, duration: dur.unwrap_or(pos.max(1.0)), peaks, enabled: self.now.is_some() && dur.is_some() };
                if let Some(t) = widgets::seek_bar(ui, bar, 30.0) {
                    self.seek(t);
                }
            });
            ui.label(RichText::new(dur.map(format_time).unwrap_or_else(|| "--:--".into())).monospace().color(theme::TEXT));
        });
    }
}

/// Artwork with a soft glow that swells on kicks, or a gradient placeholder.
fn draw_art(ui: &Ui, tex: Option<&TextureHandle>, r: Rect, radius: f32, beat: f32) {
    let p = ui.painter();
    let cr = |extra: f32| CornerRadius::same((radius + extra).min(255.0) as u8);
    p.rect_filled(r.translate(vec2(0.0, 10.0)).expand(8.0), cr(8.0), Color32::from_black_alpha(70));
    for i in 0..6 {
        let e = (6 - i) as f32 * (5.0 + beat * 3.0);
        p.rect_filled(r.expand(e), cr(e), theme::ACCENT2.gamma_multiply(0.02 + beat * 0.025));
    }
    match tex {
        Some(t) => egui::Image::new(t).corner_radius(cr(0.0)).paint_at(ui, r),
        None => {
            let p = p.with_clip_rect(r);
            p.rect_filled(r, cr(0.0), theme::SURFACE);
            gradient(&p, r, [theme::ACCENT.gamma_multiply(0.5), theme::ACCENT2.gamma_multiply(0.5), theme::ACCENT3.gamma_multiply(0.4), theme::ACCENT2.gamma_multiply(0.35)]);
            p.text(r.center(), Align2::CENTER_CENTER, "♫", FontId::proportional(r.height() * 0.4), Color32::WHITE.gamma_multiply(0.85));
        }
    }
}

/// Title, artist and album · year in a column.
fn titles(ui: &mut Ui, rect: Rect, align: Align, track: Option<&Track>, tags: &TagInfo, size: f32) {
    let Some(t) = track else { return };
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::top_down(align)), |ui| {
        ui.spacing_mut().item_spacing.y = size * 0.18;
        ui.add(egui::Label::new(RichText::new(&t.title).size(size).strong().color(Color32::WHITE)).truncate());
        if !t.artist.is_empty() {
            ui.add(egui::Label::new(RichText::new(&t.artist).size(size * 0.58).color(theme::TEXT)).truncate());
        }
        let mut line = t.album.clone();
        if let Some(y) = &tags.year {
            if !line.is_empty() {
                line.push_str(" · ");
            }
            line.push_str(y);
        }
        if !line.is_empty() {
            ui.add(egui::Label::new(RichText::new(line).size(size * 0.4).color(theme::TEXT_DIM)).truncate());
        }
    });
}

/// [`titles`], left-aligned and vertically centered in `rect`.
fn titles_vcentered(ui: &mut Ui, rect: Rect, track: Option<&Track>, tags: &TagInfo, size: f32) {
    let h = size * (1.25 + 0.75 + 0.55 + 0.4);
    let top = rect.center().y - h * 0.5;
    titles(ui, Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), rect.bottom().max(top + h))), Align::Min, track, tags, size);
}

/// Fills `r` with a four-corner gradient: top-left, top-right, bottom-right, bottom-left.
fn gradient(p: &egui::Painter, r: Rect, c: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (pt, col) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(c) {
        mesh.colored_vertex(pt, col);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}
