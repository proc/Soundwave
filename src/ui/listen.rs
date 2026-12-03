//! Listen mode: the visualizers run on whatever the computer is playing (Spotify, a browser, a
//! game…) instead of Soundwave's own playback. Audio comes from engine::capture; titles and
//! artwork from engine::nowplaying, polled every couple of seconds on a background thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, unbounded};
use egui::{Color32, ColorImage, CornerRadius, RichText, TextureHandle, TextureOptions, Ui, vec2};

use super::app::{App, Status, badge, cover_placeholder, decode_cover};
use super::theme;
use crate::engine::capture::{self, Capture};
use crate::engine::nowplaying::{self, ExternalTrack};
use crate::playlist::Track;

/// A now-playing update: the track, and new artwork when it changed (`Some(None)`: no artwork).
type NowMsg = (Option<ExternalTrack>, Option<Option<(ColorImage, ColorImage)>>);

const POLL: Duration = Duration::from_secs(2);

pub(super) struct Listen {
    pub(super) capture: Capture,
    stop: Arc<AtomicBool>,
    rx: Receiver<NowMsg>,
    pub(super) track: Option<ExternalTrack>,
    pub(super) art: Option<TextureHandle>,
    pub(super) backdrop: Option<TextureHandle>,
}

impl Drop for Listen {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Listen {
    /// The other player's track as a playlist track, for the title displays.
    pub(super) fn display_track(&self) -> Track {
        let (title, artist, album) = match &self.track {
            Some(t) => {
                let album = if t.album.is_empty() { t.player.clone() } else { format!("{} · {}", t.album, t.player) };
                (t.title.clone(), t.artist.clone(), album)
            }
            None => ("System audio".into(), "Play something in Spotify, a browser or any app".into(), self.capture.source.clone()),
        };
        Track { id: 0, path: Default::default(), title, artist, album, duration: None, scanned: true, failed: false }
    }
}

/// Polls the other player until `stop` is set, sending changes (and fetched artwork).
fn poll_now_playing(stop: Arc<AtomicBool>, tx: crossbeam_channel::Sender<NowMsg>, wake: Arc<dyn Fn() + Send + Sync>) {
    let mut last: Option<ExternalTrack> = None;
    let mut first = true;
    while !stop.load(Ordering::Relaxed) {
        let now = nowplaying::query();
        if first || now != last {
            let url = |t: &Option<ExternalTrack>| t.as_ref().and_then(|t| t.art_url.clone());
            let art = (first || url(&now) != url(&last))
                .then(|| url(&now).and_then(|u| nowplaying::fetch_art(&u)).and_then(|b| decode_cover(&b)));
            if tx.send((now.clone(), art)).is_err() {
                return;
            }
            wake();
            last = now;
            first = false;
        }
        // Sleep in short steps so leaving listen mode is prompt.
        for _ in 0..(POLL.as_millis() / 100) {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl App {
    pub(super) fn toggle_listen(&mut self) {
        if self.listen.is_some() {
            self.stop_listening();
            self.toast("Stopped visualizing system audio.", false);
        } else {
            self.start_listening();
        }
    }

    fn start_listening(&mut self) {
        let capture = match capture::start() {
            Ok(c) => c,
            Err(e) => {
                self.toast(e, true);
                return;
            }
        };
        // Our own playback would be captured too; pause it.
        if self.status == Status::Playing {
            self.toggle_play();
        }
        self.viz.rate = capture.rate;
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = unbounded();
        let (s, wake) = (stop.clone(), self.repaint.clone());
        let _ = std::thread::Builder::new().name("now-playing".into()).spawn(move || poll_now_playing(s, tx, wake));
        let source = capture.source.clone();
        self.listen = Some(Listen { capture, stop, rx, track: None, art: None, backdrop: None });
        self.toast(format!("Visualizing system audio from {source}. Play something in Spotify or any other app."), false);
    }

    /// Back to visualizing Soundwave's own playback.
    pub(super) fn stop_listening(&mut self) {
        if self.listen.take().is_some() {
            self.viz.rate = self.engine.rate();
        }
    }

    /// Per frame: picks up now-playing updates and notices a capture that died.
    pub(super) fn pump_listen(&mut self, ctx: &egui::Context) {
        let Some(l) = self.listen.as_mut() else { return };
        while let Ok((track, art)) = l.rx.try_recv() {
            l.track = track;
            if let Some(art) = art {
                let (img, blur) = art.unzip();
                l.art = img.map(|i| ctx.load_texture("listen-art", i, TextureOptions::LINEAR));
                l.backdrop = blur.map(|i| ctx.load_texture("listen-art-blur", i, TextureOptions::LINEAR));
            }
        }
        if l.capture.failed() {
            self.stop_listening();
            self.toast("System audio capture stopped (the output device changed or went away). Press I to start again.", true);
        }
    }

    /// The "now playing" header while listening: the other player's artwork and titles.
    pub(super) fn listen_header(&mut self, ui: &mut Ui, rect: egui::Rect) {
        let Some(l) = self.listen.as_ref() else { return };
        let art = l.art.clone();
        let t = l.display_track();
        let source = l.capture.source.clone();
        let rate = l.capture.rate;
        let player = l.track.as_ref().map(|t| t.player.clone());
        let size = (rect.height() * 0.42).clamp(110.0, 260.0).min(rect.width() * 0.4);
        let mut stop = false;
        ui.horizontal(|ui| {
            match &art {
                Some(tex) => {
                    let (r, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
                    for i in 0..5 {
                        let e = (5 - i) as f32 * 4.0;
                        ui.painter().rect_filled(r.expand(e), CornerRadius::same(14), theme::ACCENT.gamma_multiply(0.025));
                    }
                    egui::Image::new(tex).corner_radius(12).paint_at(ui, r);
                }
                None => cover_placeholder(ui, size),
            }
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.add_space((size * 0.5 - 60.0).max(0.0));
                // A dot that pulses with the kick detector.
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.0 + self.viz.beat() * 1.5, theme::ACCENT3);
                    ui.label(RichText::new("LISTENING · SYSTEM AUDIO").size(11.0).color(theme::ACCENT).strong());
                });
                ui.add(egui::Label::new(RichText::new(&t.title).size(28.0).strong().color(Color32::WHITE)).truncate());
                ui.add(egui::Label::new(RichText::new(&t.artist).size(17.0).color(theme::TEXT)).truncate());
                ui.add(egui::Label::new(RichText::new(&t.album).size(13.0).color(theme::TEXT_DIM)).truncate());
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(p) = &player {
                        badge(ui, p);
                    }
                    badge(ui, &source).on_hover_text("The output being recorded");
                    badge(ui, &format!("{:.1} kHz", rate as f64 / 1000.0));
                    if ui.small_button("Stop listening").on_hover_text("Back to Soundwave's own playback (I)").clicked() {
                        stop = true;
                    }
                });
            });
        });
        if stop {
            self.toggle_listen();
        }
    }
}
