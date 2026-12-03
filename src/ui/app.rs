//! The main application: playback state machine, event pumping and window layout.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Align, Align2, Color32, ColorImage, CornerRadius, FontId, Key, Layout, RichText, TextureHandle, Ui, vec2};
use parking_lot::Mutex;

use super::settings::SettingsTab;
use super::theme;
use super::visualizer::{VizCategory, VizMode, Visualizer};
use super::widgets::{self, Icon, SeekBar, format_time};
use crate::engine::dsp::EqSettings;
use crate::engine::meta::{ScanResult, Scanner, TagInfo, read_tags};
use crate::engine::source::SUPPORTED_EXTENSIONS;
use crate::engine::waveform::{Waveform, WaveformLoader};
use crate::engine::{Command, Engine, Event, TrackInfo};
use crate::persist::{self, Saved};
use crate::playlist::{Playlist, RepeatMode};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Stopped,
    Playing,
    Paused,
}

struct Segment {
    id: u64,
    start_frame: u64,
    start_secs: f64,
}

pub(super) struct Toast {
    text: String,
    error: bool,
    born: Instant,
}

pub(super) struct Cover {
    pub(super) id: u64,
    pub(super) texture: Option<TextureHandle>,
    /// A tiny, blurred copy, stretched across the screen behind the full-screen view.
    pub(super) backdrop: Option<TextureHandle>,
    pub(super) tags: TagInfo,
}

/// Artwork loaded off the UI thread: track id, (artwork, blurred backdrop) and tags.
type CoverMsg = (u64, Option<(ColorImage, ColorImage)>, TagInfo);

/// Full-screen "now playing" view state (see fullscreen.rs).
#[derive(Default)]
pub(super) struct FullscreenState {
    pub(super) on: bool,
    /// The window was already OS full screen when we entered, so leave it that way on exit.
    pub(super) was_native: bool,
    /// The OS has reported the window as full screen since we asked for it.
    pub(super) native_seen: bool,
    pub(super) last_motion: Option<Instant>,
    pub(super) last_pointer: Option<egui::Pos2>,
    /// When the visualizer was last switched, to flash its name.
    pub(super) mode_flash: Option<Instant>,
}

pub struct App {
    pub(super) engine: Engine,
    pub(super) playlist: Arc<Mutex<Playlist>>,
    pub(super) scanner: Scanner,
    waveforms: WaveformLoader,
    pub(super) waveform: Option<Waveform>,
    pub(super) viz: Visualizer,
    pub(super) viz_mode: VizMode,
    pub(super) fs: FullscreenState,
    pub(super) repaint: Arc<dyn Fn() + Send + Sync>,

    pub(super) status: Status,
    seq: u64,
    segments: VecDeque<Segment>,
    /// Set after Play/Seek until the decoder confirms, so the UI shows the target position.
    pending: Option<(u64, f64)>,
    ended_at: Option<u64>,
    /// The track shown as "now playing" (also kept while stopped, for resume).
    pub(super) now: Option<u64>,
    resume_at: f64,
    infos: HashMap<u64, TrackInfo>,
    pub(super) volume: f32,
    pub(super) muted: bool,
    pub(super) eq: EqSettings,
    pub(super) show_eq: bool,
    pub(super) show_settings: bool,
    pub(super) settings_tab: SettingsTab,
    show_shortcuts: bool,
    show_about: bool,
    pub(super) file_types: super::file_types::FileTypesWindow,
    logo: Option<TextureHandle>,

    pub(super) cover: Option<Cover>,
    /// Visualizing system audio (another player) instead of our own playback.
    pub(super) listen: Option<super::listen::Listen>,
    cover_tx: Sender<CoverMsg>,
    cover_rx: Receiver<CoverMsg>,

    // Playlist view state (used by library.rs).
    pub(super) search: String,
    pub(super) filtered: Vec<usize>,
    pub(super) filter_key: (u64, String),
    pub(super) selected: HashSet<u64>,
    pub(super) anchor: Option<u64>,
    pub(super) sort: Option<(crate::playlist::SortKey, bool)>,
    pub(super) scroll_to_current: bool,
    pub(super) follow_playing: bool,
    pub(super) show_playlist: bool,
    /// The visualizer fills the window behind the UI (outside full screen).
    pub(super) viz_background: bool,
    pub(super) viz_bg_dim: f32,
    pub(super) fs_hide_info: bool,
    pub(super) focus_search: bool,
    autoplay_next_add: bool,

    toasts: Vec<Toast>,
    pub(super) devices: Vec<String>,
    pub(super) device_pref: Option<String>,
    last_save: Instant,
    last_frame: Instant,
    title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
        #[cfg(target_os = "macos")]
        {
            let r = repaint.clone();
            crate::macos_open::set_waker(move || r());
        }
        #[cfg(not(target_os = "macos"))]
        {
            let r = repaint.clone();
            crate::single_instance::set_waker(move || r());
        }

        let saved = persist::load();
        let playlist = Arc::new(Mutex::new(Playlist::default()));
        let scanner = {
            let r = repaint.clone();
            Scanner::new(move || r())
        };
        let mut now = None;
        {
            let mut pl = playlist.lock();
            pl.shuffle = saved.shuffle;
            pl.repeat = saved.repeat;
            for (i, t) in saved.tracks.iter().enumerate() {
                let scanned = t.scanned;
                let path = t.path.clone();
                let id = pl.add_track(t.clone());
                if !scanned {
                    scanner.scan_tags(id, path);
                }
                if Some(i) == saved.current_index {
                    now = Some(id);
                }
            }
        }

        let engine = {
            let r = repaint.clone();
            Engine::new(playlist.clone(), Box::new(move || r()), saved.device.as_deref(), saved.eq.clone())
        };
        let volume = saved.volume.clamp(0.0, 1.0);
        engine.set_volume(if saved.muted { 0.0 } else { volume * volume });
        let viz = Visualizer::new(engine.rate());
        let (cover_tx, cover_rx) = unbounded();

        let mut app = Self {
            engine,
            playlist,
            scanner,
            waveforms: WaveformLoader::new(),
            waveform: None,
            viz,
            viz_mode: saved.viz,
            fs: FullscreenState::default(),
            repaint,
            status: Status::Stopped,
            seq: 0,
            segments: VecDeque::new(),
            pending: None,
            ended_at: None,
            now: None,
            resume_at: 0.0,
            infos: HashMap::new(),
            volume,
            muted: saved.muted,
            eq: saved.eq.clone(),
            show_eq: false,
            show_settings: false,
            settings_tab: SettingsTab::Visualizer,
            show_shortcuts: false,
            show_about: false,
            file_types: Default::default(),
            logo: None,
            cover: None,
            listen: None,
            cover_tx,
            cover_rx,
            search: String::new(),
            filtered: Vec::new(),
            filter_key: (u64::MAX, String::new()),
            selected: HashSet::new(),
            anchor: None,
            sort: None,
            scroll_to_current: true,
            follow_playing: saved.follow_playing,
            show_playlist: saved.show_playlist,
            viz_background: saved.viz_background,
            viz_bg_dim: saved.viz_bg_dim.clamp(0.0, MAX_BG_DIM),
            fs_hide_info: saved.fs_hide_info,
            focus_search: false,
            autoplay_next_add: false,
            toasts: Vec::new(),
            devices: Vec::new(),
            device_pref: saved.device.clone(),
            last_save: Instant::now(),
            last_frame: Instant::now(),
            title: String::new(),
        };
        if let Some(e) = app.engine.error.clone() {
            app.toast(format!("Audio output unavailable: {e}"), true);
        }
        if let Some(id) = now {
            app.set_now(id);
            app.resume_at = saved.position;
        }
        if !files.is_empty() {
            app.add_paths(files, true);
        }
        app
    }

    // -----------------------------------------------------------------------------------------
    // Playback control

    pub(super) fn play_id(&mut self, id: u64, start: f64) {
        let Some(path) = self.playlist.lock().get(id).map(|t| t.path.clone()) else { return };
        self.stop_listening();
        self.seq += 1;
        self.engine.send(Command::Play { id, path, start, seq: self.seq });
        self.engine.set_paused(false);
        self.status = Status::Playing;
        self.pending = Some((id, start));
        self.ended_at = None;
        self.resume_at = 0.0;
        self.set_now(id);
    }

    pub(super) fn toggle_play(&mut self) {
        match self.status {
            Status::Playing => {
                self.engine.set_paused(true);
                self.status = Status::Paused;
            }
            Status::Paused => {
                self.stop_listening();
                self.engine.set_paused(false);
                self.status = Status::Playing;
            }
            Status::Stopped => {
                let target = self
                    .now
                    .filter(|id| self.playlist.lock().get(*id).is_some())
                    .or_else(|| self.selected.iter().next().copied())
                    .or_else(|| self.playlist.lock().first());
                if let Some(id) = target {
                    let start = if Some(id) == self.now { self.resume_at } else { 0.0 };
                    self.play_id(id, start);
                }
            }
        }
    }

    pub(super) fn stop(&mut self) {
        if self.status != Status::Stopped {
            self.resume_at = 0.0;
        }
        self.engine.send(Command::Stop);
        self.engine.set_paused(false);
        self.status = Status::Stopped;
        self.segments.clear();
        self.pending = None;
        self.ended_at = None;
    }

    pub(super) fn next(&mut self) {
        let Some(cur) = self.now else { return self.toggle_play() };
        let next = self.playlist.lock().next_after(cur, false);
        match next {
            Some(id) => self.play_id(id, 0.0),
            None => {
                let first = self.playlist.lock().first();
                self.stop();
                if let Some(f) = first {
                    self.set_now(f);
                }
            }
        }
    }

    pub(super) fn prev(&mut self) {
        let Some(cur) = self.now else { return };
        if self.position().1 > 3.0 {
            self.seek(0.0);
            return;
        }
        let prev = self.playlist.lock().prev_before(cur);
        if let Some(id) = prev {
            self.play_id(id, 0.0);
        }
    }

    pub(super) fn seek(&mut self, secs: f64) {
        let Some(id) = self.now else { return };
        let secs = secs.max(0.0);
        if self.status == Status::Stopped {
            self.play_id(id, secs);
            return;
        }
        self.seq += 1;
        self.engine.send(Command::Seek { id, secs, seq: self.seq });
        self.pending = Some((id, secs));
        self.ended_at = None;
    }

    pub(super) fn seek_relative(&mut self, delta: f64) {
        let (_, pos) = self.position();
        let dur = self.duration().unwrap_or(f64::MAX);
        self.seek((pos + delta).clamp(0.0, (dur - 0.5).max(0.0)));
    }

    pub(super) fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        self.muted = false;
        self.apply_volume();
    }

    pub(super) fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.apply_volume();
    }

    fn apply_volume(&self) {
        // Squared curve feels perceptually linear.
        self.engine.set_volume(if self.muted { 0.0 } else { self.volume * self.volume });
    }

    pub(super) fn set_eq(&mut self, eq: EqSettings) {
        if eq != self.eq {
            self.engine.send(Command::SetEq(eq.clone()));
            self.eq = eq;
        }
    }

    pub(super) fn toggle_shuffle(&mut self) {
        let mut pl = self.playlist.lock();
        let on = !pl.shuffle;
        pl.set_shuffle(on, self.now);
    }

    pub(super) fn cycle_repeat(&mut self) {
        let mut pl = self.playlist.lock();
        pl.repeat = pl.repeat.cycle();
    }

    /// Currently audible track and position in seconds.
    pub(super) fn position(&self) -> (Option<u64>, f64) {
        if let Some((id, secs)) = self.pending {
            return (Some(id), secs);
        }
        match self.segments.front() {
            Some(s) => {
                let consumed = self.engine.consumed();
                let elapsed = consumed.saturating_sub(s.start_frame) as f64 / self.engine.rate() as f64;
                (Some(s.id), s.start_secs + elapsed)
            }
            None => (self.now, if self.status == Status::Stopped { self.resume_at } else { 0.0 }),
        }
    }

    pub(super) fn duration(&self) -> Option<f64> {
        let id = self.now?;
        self.infos
            .get(&id)
            .and_then(|i| i.duration)
            .or_else(|| self.playlist.lock().get(id).and_then(|t| t.duration))
            // Some containers (e.g. MKV) don't declare a length; use the scanned waveform's.
            .or_else(|| self.waveform.as_ref().filter(|w| w.id == id).map(|w| w.seconds))
    }

    // -----------------------------------------------------------------------------------------
    // Track changes, artwork, waveform

    fn set_now(&mut self, id: u64) {
        if self.now == Some(id) && self.cover.as_ref().is_some_and(|c| c.id == id) {
            return;
        }
        self.now = Some(id);
        if self.follow_playing {
            self.scroll_to_current = true;
        }
        let Some(path) = self.playlist.lock().get(id).map(|t| t.path.clone()) else { return };
        if self.waveform.as_ref().map(|w| w.id) != Some(id) {
            self.waveform = None;
            let r = self.repaint.clone();
            self.waveforms.request(id, path.clone(), move || r());
        }
        if self.cover.as_ref().map(|c| c.id) != Some(id) {
            self.cover = Some(Cover { id, texture: None, backdrop: None, tags: TagInfo::default() });
            let tx = self.cover_tx.clone();
            let r = self.repaint.clone();
            std::thread::spawn(move || {
                let tags = read_tags(&path, true).unwrap_or_default();
                let img = tags.cover.as_deref().and_then(decode_cover);
                let _ = tx.send((id, img, TagInfo { cover: None, ..tags }));
                r();
            });
        }
    }

    pub(super) fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts.push(Toast { text: text.into(), error, born: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Adds files/folders (walked in the background). `autoplay` plays the first new track.
    pub(super) fn add_paths(&mut self, paths: Vec<PathBuf>, autoplay: bool) {
        if paths.is_empty() {
            return;
        }
        self.autoplay_next_add |= autoplay;
        self.scanner.collect(paths);
    }

    pub(super) fn open_files_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("Add audio files")
            .add_filter("Audio & video", SUPPORTED_EXTENSIONS)
            .add_filter("All files", &["*"])
            .pick_files()
        {
            let autoplay = self.status == Status::Stopped && self.playlist.lock().tracks.is_empty();
            self.add_paths(files, autoplay);
        }
    }

    pub(super) fn open_folder_dialog(&mut self) {
        if let Some(dirs) = rfd::FileDialog::new().set_title("Add folder").pick_folders() {
            let autoplay = self.status == Status::Stopped && self.playlist.lock().tracks.is_empty();
            self.add_paths(dirs, autoplay);
        }
    }

    pub(super) fn remove_tracks(&mut self, ids: &[u64]) {
        if self.now.is_some_and(|n| ids.contains(&n)) {
            self.stop();
            self.now = None;
            self.cover = None;
            self.waveform = None;
        }
        self.playlist.lock().remove(ids);
        self.selected.retain(|s| !ids.contains(s));
    }

    pub(super) fn clear_playlist(&mut self) {
        self.stop();
        self.playlist.lock().clear();
        self.now = None;
        self.cover = None;
        self.waveform = None;
        self.selected.clear();
    }

    pub(super) fn switch_device(&mut self, name: Option<String>) {
        let (id, pos) = self.position();
        let was = self.status;
        self.stop();
        match self.engine.switch_device(name.as_deref()) {
            Ok(()) => {
                self.device_pref = name;
                if self.listen.is_none() {
                    self.viz.rate = self.engine.rate();
                }
                self.toast(format!("Output: {}", self.engine.device_name()), false);
                if let (Some(id), Status::Playing | Status::Paused) = (id, was) {
                    self.play_id(id, pos);
                    if was == Status::Paused {
                        self.toggle_play();
                    }
                }
            }
            Err(e) => self.toast(format!("Could not open device: {e}"), true),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Event pumping (runs even when the window is hidden)

    fn pump(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.engine.events.try_recv() {
            match ev {
                Event::Segment { id, start_frame, start_secs, info, seq } => {
                    if seq < self.seq {
                        continue; // stale: superseded by a newer play/seek
                    }
                    if let Some(info) = info {
                        if let Some(d) = info.duration
                            && let Some(t) = self.playlist.lock().get_mut(id)
                                && t.duration.is_none() {
                                    t.duration = Some(d);
                                }
                        self.infos.insert(id, info);
                    }
                    if self.pending.take().is_some() {
                        self.segments.clear();
                    }
                    self.segments.push_back(Segment { id, start_frame, start_secs });
                }
                Event::Ended { at_frame, seq } => {
                    if seq >= self.seq {
                        self.ended_at = Some(at_frame);
                        if self.pending.is_some() {
                            self.pending = None;
                            self.segments.clear();
                        }
                    }
                }
                Event::Error { id, message } => {
                    let name = self.playlist.lock().get(id).map(|t| t.title.clone()).unwrap_or_default();
                    self.toast(format!("Can't play “{name}”: {message}"), true);
                }
            }
        }

        // Promote the next segment once the device reaches it (gapless track change).
        let consumed = self.engine.consumed();
        while self.segments.len() > 1 && self.segments[1].start_frame <= consumed {
            self.segments.pop_front();
        }
        if self.pending.is_none()
            && let Some(id) = self.segments.front().map(|s| s.id)
                && self.now != Some(id) {
                    self.set_now(id);
                }
        if let Some(at) = self.ended_at
            && consumed >= at && self.pending.is_none() {
                self.stop();
                self.resume_at = 0.0;
            }

        while let Ok(r) = self.scanner.results.try_recv() {
            match r {
                ScanResult::Files(files) => {
                    let mut first_new = None;
                    let mut added = 0;
                    {
                        let mut pl = self.playlist.lock();
                        for f in files {
                            if let Some(existing) = pl.tracks.iter().find(|t| t.path == f) {
                                // Already queued: opening it again should still play it.
                                first_new.get_or_insert(existing.id);
                                continue;
                            }
                            let id = pl.add(f.clone());
                            first_new.get_or_insert(id);
                            added += 1;
                            self.scanner.scan_tags(id, f);
                        }
                        if pl.shuffle {
                            pl.reshuffle(self.now);
                        }
                    }
                    if added > 0 {
                        self.toast(format!("Added {added} track{}", if added == 1 { "" } else { "s" }), false);
                    } else if first_new.is_none() {
                        self.toast("No playable files found", false);
                    }
                    if std::mem::take(&mut self.autoplay_next_add)
                        && let Some(id) = first_new {
                            self.play_id(id, 0.0);
                        }
                }
                ScanResult::Tags { id, info } => {
                    let mut pl = self.playlist.lock();
                    if let Some(t) = pl.get_mut(id) {
                        t.scanned = true;
                        match info {
                            Ok(i) => {
                                if let Some(v) = i.title {
                                    t.title = v;
                                }
                                t.artist = i.artist.or(i.album_artist).unwrap_or_default();
                                t.album = i.album.unwrap_or_default();
                                t.duration = i.duration.or(t.duration);
                            }
                            Err(_) => t.failed = true,
                        }
                    }
                    pl.mark_changed();
                }
            }
        }

        while let Ok((id, img, tags)) = self.cover_rx.try_recv() {
            if let Some(c) = self.cover.as_mut().filter(|c| c.id == id) {
                let (img, blur) = img.unzip();
                c.texture = img.map(|img| ctx.load_texture(format!("cover-{id}"), img, egui::TextureOptions::LINEAR));
                c.backdrop = blur.map(|img| ctx.load_texture(format!("cover-blur-{id}"), img, egui::TextureOptions::LINEAR));
                c.tags = tags;
            }
        }
        while let Ok(w) = self.waveforms.rx.try_recv() {
            if self.now == Some(w.id) {
                self.waveform = Some(w);
            }
        }

        // Window title follows the track.
        let title = match self.now.and_then(|id| self.playlist.lock().get(id).cloned()) {
            Some(t) if self.status != Status::Stopped => {
                if t.artist.is_empty() { format!("{} — Soundwave", t.title) } else { format!("{} · {} — Soundwave", t.title, t.artist) }
            }
            _ => "Soundwave".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    pub(super) fn snapshot(&self) -> Saved {
        let pl = self.playlist.lock();
        Saved {
            tracks: pl.tracks.clone(),
            current_index: self.now.and_then(|id| pl.index_of(id)),
            position: self.position().1,
            volume: self.volume,
            muted: self.muted,
            shuffle: pl.shuffle,
            repeat: pl.repeat,
            eq: self.eq.clone(),
            viz: self.viz_mode,
            device: self.device_pref.clone(),
            follow_playing: self.follow_playing,
            show_playlist: self.show_playlist,
            viz_background: self.viz_background,
            viz_bg_dim: self.viz_bg_dim,
            fs_hide_info: self.fs_hide_info,
        }
    }

    // -----------------------------------------------------------------------------------------
    // Input

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let pressed_cmd = |k: Key, shift_too: bool| {
            ctx.input_mut(|i| {
                let m = if shift_too { egui::Modifiers::COMMAND | egui::Modifiers::SHIFT } else { egui::Modifiers::COMMAND };
                i.consume_key(m, k)
            })
        };

        if pressed_cmd(Key::O, true) {
            self.open_folder_dialog();
        } else if pressed_cmd(Key::O, false) {
            self.open_files_dialog();
        }
        if pressed_cmd(Key::F, false) {
            self.reveal_playlist();
            self.focus_search = true;
        }
        if pressed_cmd(Key::P, false) {
            self.toggle_playlist();
        }
        if pressed_cmd(Key::E, false) {
            self.show_eq = !self.show_eq;
        }
        if pressed_cmd(Key::Comma, false) {
            if self.show_settings {
                self.show_settings = false;
            } else {
                self.open_settings(self.settings_tab);
            }
        }
        if typing {
            return;
        }
        if pressed(Key::Space) {
            self.toggle_play();
        }
        if cmd && !shift && pressed_cmd(Key::ArrowRight, false) {
            self.next();
        } else if cmd && !shift && pressed_cmd(Key::ArrowLeft, false) {
            self.prev();
        } else if ctx.input(|i| i.key_pressed(Key::ArrowRight) && i.modifiers.shift) {
            self.seek_relative(30.0);
        } else if ctx.input(|i| i.key_pressed(Key::ArrowLeft) && i.modifiers.shift) {
            self.seek_relative(-30.0);
        } else if pressed(Key::ArrowRight) {
            self.seek_relative(5.0);
        } else if pressed(Key::ArrowLeft) {
            self.seek_relative(-5.0);
        }
        if pressed(Key::ArrowUp) {
            self.set_volume(self.volume + 0.05);
        }
        if pressed(Key::ArrowDown) {
            self.set_volume(self.volume - 0.05);
        }
        if pressed(Key::N) {
            self.next();
        }
        if pressed(Key::P) {
            self.prev();
        }
        if pressed(Key::M) {
            self.toggle_mute();
        }
        if pressed(Key::S) {
            self.toggle_shuffle();
        }
        if pressed(Key::R) {
            self.cycle_repeat();
        }
        // Shift+V first: consume_key ignores extra Shift, so plain V would also match it.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::V)) {
            self.set_viz_mode(self.viz_mode.prev());
        } else if pressed(Key::V) {
            self.set_viz_mode(self.viz_mode.next());
        }
        if pressed(Key::B) {
            self.viz_background = !self.viz_background;
        }
        if pressed(Key::I) {
            self.toggle_listen();
        }
        if pressed(Key::F) || pressed(Key::F11) {
            self.set_fullscreen(ctx, !self.fs.on);
        }
        if self.fs.on {
            if pressed(Key::Escape) {
                self.set_fullscreen(ctx, false);
            }
            if pressed(Key::H) {
                self.fs_hide_info = !self.fs_hide_info;
            }
            // The playlist isn't on screen, so its keys don't apply.
            return;
        }
        if self.show_settings && pressed(Key::Escape) {
            self.show_settings = false;
            return;
        }
        if pressed(Key::L) {
            self.reveal_playlist();
            self.scroll_to_current = true;
        }
        // The rest act on the playlist selection, so only while it's visible.
        if !self.show_playlist || self.show_settings {
            return;
        }
        if pressed(Key::Enter)
            && let Some(id) = self.anchor.filter(|a| self.selected.contains(a)).or_else(|| self.selected.iter().next().copied()) {
                self.play_id(id, 0.0);
            }
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            let ids: Vec<u64> = self.selected.iter().copied().collect();
            if !ids.is_empty() {
                self.remove_tracks(&ids);
            }
        }
        if cmd && pressed_cmd(Key::A, false) {
            let pl = self.playlist.lock();
            self.selected = self.filtered.iter().filter_map(|&i| pl.tracks.get(i).map(|t| t.id)).collect();
        }
        if pressed(Key::Escape) {
            self.selected.clear();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Layout

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add(egui::Button::new("Add Files…").shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::O)))).clicked() {
                    ui.close();
                    self.open_files_dialog();
                }
                if ui.add(egui::Button::new("Add Folder…").shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::O)))).clicked() {
                    ui.close();
                    self.open_folder_dialog();
                }
                ui.separator();
                if ui.button("Remove Missing Files").clicked() {
                    ui.close();
                    let missing: Vec<u64> = self.playlist.lock().tracks.iter().filter(|t| !t.path.exists()).map(|t| t.id).collect();
                    let n = missing.len();
                    self.remove_tracks(&missing);
                    self.toast(format!("Removed {n} missing file{}", if n == 1 { "" } else { "s" }), false);
                }
                if ui.button("Clear Playlist").clicked() {
                    ui.close();
                    self.clear_playlist();
                }
                ui.separator();
                if ui.add(egui::Button::new("Settings…").shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Comma)))).clicked() {
                    ui.close();
                    self.open_settings(self.settings_tab);
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.close();
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Playback", |ui| {
                let label = if self.status == Status::Playing { "Pause" } else { "Play" };
                if ui.add(egui::Button::new(label).shortcut_text("Space")).clicked() {
                    ui.close();
                    self.toggle_play();
                }
                if ui.button("Stop").clicked() {
                    ui.close();
                    self.stop();
                }
                if ui.add(egui::Button::new("Next").shortcut_text("N")).clicked() {
                    ui.close();
                    self.next();
                }
                if ui.add(egui::Button::new("Previous").shortcut_text("P")).clicked() {
                    ui.close();
                    self.prev();
                }
                ui.separator();
                if ui.add(egui::Button::new("Forward 5s").shortcut_text("→")).clicked() {
                    ui.close();
                    self.seek_relative(5.0);
                }
                if ui.add(egui::Button::new("Back 5s").shortcut_text("←")).clicked() {
                    ui.close();
                    self.seek_relative(-5.0);
                }
                ui.separator();
                if ui.add(egui::Button::new("Equalizer…").shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::E)))).clicked() {
                    ui.close();
                    self.show_eq = true;
                }
            });
            ui.menu_button("View", |ui| {
                ui.menu_button("Visualizer", |ui| {
                    for cat in VizCategory::ALL {
                        ui.menu_button(cat.label(), |ui| {
                            for m in VizMode::ALL.into_iter().filter(|m| m.category() == cat) {
                                if ui.radio(self.viz_mode == m, m.label()).clicked() {
                                    self.set_viz_mode(m);
                                    ui.close();
                                }
                            }
                        });
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("Next Visualizer").shortcut_text("V")).clicked() {
                        self.set_viz_mode(self.viz_mode.next());
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Previous Visualizer").shortcut_text("⇧V")).clicked() {
                        self.set_viz_mode(self.viz_mode.prev());
                        ui.close();
                    }
                    ui.separator();
                    if ui.add(egui::Button::selectable(self.viz_background, "Show as Background").shortcut_text("B")).clicked() {
                        self.viz_background = !self.viz_background;
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Browse All in Settings…").clicked() {
                        ui.close();
                        self.open_settings(SettingsTab::Visualizer);
                    }
                });
                ui.separator();
                if ui.add(egui::Button::new("Enter Full Screen").shortcut_text("F")).clicked() {
                    ui.close();
                    let ctx = ui.ctx().clone();
                    self.set_fullscreen(&ctx, true);
                }
                let label = if self.show_playlist && !self.show_settings { "Hide Playlist" } else { "Show Playlist" };
                if ui.add(egui::Button::new(label).shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::P)))).clicked() {
                    ui.close();
                    self.toggle_playlist();
                }
                if ui.add(egui::Button::new("Reveal Playing Track").shortcut_text("L")).clicked() {
                    ui.close();
                    self.reveal_playlist();
                    self.scroll_to_current = true;
                }
                ui.separator();
                if ui.add(egui::Button::new("Settings…").shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Comma)))).clicked() {
                    ui.close();
                    self.open_settings(self.settings_tab);
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard Shortcuts").clicked() {
                    ui.close();
                    self.show_shortcuts = true;
                }
                if ui.button("About Soundwave").clicked() {
                    ui.close();
                    self.show_about = true;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let active = self.show_settings;
                let fill = if active { theme::ACCENT2.gamma_multiply(0.32) } else { Color32::TRANSPARENT };
                let text = if active { Color32::WHITE } else { theme::TEXT_DIM };
                if ui
                    .add(egui::Button::new(RichText::new("⚙ Settings").color(text)).fill(fill))
                    .on_hover_text("Open Settings (⌘,)")
                    .clicked()
                {
                    if self.show_settings {
                        self.show_settings = false;
                    } else {
                        self.open_settings(self.settings_tab);
                    }
                }
            });
        });
    }

    fn transport(&mut self, ui: &mut Ui) {
        let (_, pos) = self.position();
        let dur = self.duration();
        let has_track = self.now.is_some();

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format_time(pos)).monospace().color(theme::TEXT_DIM));
            let right_w = 52.0;
            let avail = ui.available_width() - right_w;
            ui.allocate_ui(vec2(avail, 44.0), |ui| {
                let peaks = self.waveform.as_ref().filter(|w| Some(w.id) == self.now).map(|w| (w.peaks.as_slice(), w.seconds));
                if let Some(t) = widgets::seek_bar(
                    ui,
                    SeekBar { position: pos, duration: dur.unwrap_or(pos.max(1.0)), peaks, enabled: has_track && dur.is_some() },
                    40.0,
                ) {
                    self.seek(t);
                }
            });
            ui.label(RichText::new(dur.map(format_time).unwrap_or_else(|| "--:--".into())).monospace().color(theme::TEXT_DIM));
        });

        ui.add_space(4.0);
        let full = ui.available_rect_before_wrap();
        // Three columns: track summary | transport | extras.
        let third = full.width() / 3.0;
        let h = 60.0;
        let left = egui::Rect::from_min_size(full.min, vec2(third, h));
        let mid = egui::Rect::from_min_size(full.min + vec2(third, 0.0), vec2(third, h));
        let right = egui::Rect::from_min_size(full.min + vec2(third * 2.0, 0.0), vec2(third, h));

        ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(Layout::left_to_right(Align::Center)), |ui| {
            if let Some(tex) = self.cover.as_ref().filter(|c| Some(c.id) == self.now).and_then(|c| c.texture.as_ref()) {
                ui.add(egui::Image::new(tex).fit_to_exact_size(vec2(48.0, 48.0)).corner_radius(6));
            } else if has_track {
                cover_placeholder(ui, 48.0);
            }
            if let Some(t) = self.now.and_then(|id| self.playlist.lock().get(id).cloned()) {
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(&t.title).strong().size(14.0)).truncate());
                    let sub = if t.artist.is_empty() { t.album.clone() } else { t.artist.clone() };
                    ui.add(egui::Label::new(RichText::new(sub).color(theme::TEXT_DIM).size(12.0)).truncate());
                });
            }
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(mid).layout(Layout::left_to_right(Align::Center)), |ui| {
            let (shuffle, repeat) = {
                let pl = self.playlist.lock();
                (pl.shuffle, pl.repeat)
            };
            let w = 32.0 * 2.0 + 40.0 * 2.0 + 56.0 + 8.0 * 4.0;
            ui.add_space(((ui.available_width() - w) * 0.5).max(0.0));
            if widgets::toggle_icon(ui, "🔀", shuffle, "Shuffle (S)").clicked() {
                self.toggle_shuffle();
            }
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
            let (rep_icon, rep_tip) = match repeat {
                RepeatMode::One => ("🔂", "Repeat one (R)"),
                RepeatMode::All => ("🔁", "Repeat all (R)"),
                RepeatMode::Off => ("🔁", "Repeat off (R)"),
            };
            if widgets::toggle_icon(ui, rep_icon, repeat != RepeatMode::Off, rep_tip).clicked() {
                self.cycle_repeat();
            }
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)), |ui| {
            let mut v = self.volume;
            if widgets::volume_slider(ui, &mut v, 110.0) {
                self.set_volume(v);
            }
            let vol_icon = if self.muted || self.volume == 0.0 { "🔇" } else if self.volume < 0.5 { "🔉" } else { "🔊" };
            if widgets::toggle_icon(ui, vol_icon, false, "Mute (M)").clicked() {
                self.toggle_mute();
            }
            ui.add_space(6.0);
            if widgets::toggle_icon(ui, "🎚", self.eq.enabled, "Equalizer (⌘E)").clicked() {
                self.show_eq = !self.show_eq;
            }
            let tip = if self.listen.is_some() { "Stop visualizing system audio (I)" } else { "Visualize system audio, e.g. Spotify (I)" };
            if widgets::toggle_icon(ui, "🎧", self.listen.is_some(), tip).clicked() {
                self.toggle_listen();
            }
            let viz_label = match self.viz_mode {
                VizMode::Off => "◻",
                _ => "📊",
            };
            if widgets::toggle_icon(ui, viz_label, self.viz_mode != VizMode::Off, "Visualizer mode (V)").clicked() {
                self.set_viz_mode(self.viz_mode.next());
            }
            if widgets::toggle_icon(ui, "⛶", false, "Full screen (F)").clicked() {
                let ctx = ui.ctx().clone();
                self.set_fullscreen(&ctx, true);
            }
            if widgets::toggle_icon(ui, "☰", self.show_playlist && !self.show_settings, "Show/hide playlist (⌘P)").clicked() {
                self.toggle_playlist();
            }
        });
        ui.allocate_rect(egui::Rect::from_min_size(full.min, vec2(full.width(), h)), egui::Sense::hover());
    }

    fn now_playing(&mut self, ui: &mut Ui) {
        let rect = ui.available_rect_before_wrap();
        if self.listen.is_some() {
            self.listen_header(ui, rect);
            self.viz_panel(ui);
            return;
        }
        let track = self.now.and_then(|id| self.playlist.lock().get(id).cloned());
        let Some(track) = track else {
            self.empty_state(ui);
            return;
        };

        // Header: artwork + details.
        let art = (rect.height() * 0.42).clamp(110.0, 260.0).min(rect.width() * 0.4);
        ui.horizontal(|ui| {
            match self.cover.as_ref().filter(|c| c.id == track.id).and_then(|c| c.texture.as_ref()) {
                Some(tex) => {
                    let (r, _) = ui.allocate_exact_size(vec2(art, art), egui::Sense::hover());
                    // Glow behind the artwork.
                    for i in 0..5 {
                        let e = (5 - i) as f32 * 4.0;
                        ui.painter().rect_filled(r.expand(e), CornerRadius::same(14), theme::ACCENT2.gamma_multiply(0.025));
                    }
                    egui::Image::new(tex).corner_radius(12).paint_at(ui, r);
                }
                None => cover_placeholder(ui, art),
            }
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.add_space((art * 0.5 - 60.0).max(0.0));
                let status = match self.status {
                    Status::Playing => "NOW PLAYING",
                    Status::Paused => "PAUSED",
                    Status::Stopped => "READY",
                };
                ui.label(RichText::new(status).size(11.0).color(theme::ACCENT).strong());
                ui.add(egui::Label::new(RichText::new(&track.title).size(28.0).strong().color(Color32::WHITE)).truncate());
                if !track.artist.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&track.artist).size(17.0).color(theme::TEXT)).truncate());
                }
                let tags = self.cover.as_ref().filter(|c| c.id == track.id).map(|c| c.tags.clone()).unwrap_or_default();
                let mut line = track.album.clone();
                if let Some(y) = tags.year.as_ref() {
                    if !line.is_empty() {
                        line.push_str(" · ");
                    }
                    line.push_str(y);
                }
                if !line.is_empty() {
                    ui.add(egui::Label::new(RichText::new(line).size(13.0).color(theme::TEXT_DIM)).truncate());
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(info) = self.infos.get(&track.id) {
                        badge(ui, &info.codec);
                        badge(ui, &format!("{:.1} kHz", info.sample_rate as f64 / 1000.0));
                        badge(ui, match info.channels {
                            1 => "Mono",
                            2 => "Stereo",
                            6 => "5.1",
                            8 => "7.1",
                            _ => "Multichannel",
                        });
                        if let Some((rate, _)) = self.engine.output_format()
                            && rate != info.sample_rate {
                                badge(ui, &format!("→ {:.1} kHz", rate as f64 / 1000.0))
                                    .on_hover_text("Resampled with a high-quality sinc filter to match the output device");
                            }
                    }
                    if let Some(g) = tags.genre.as_ref() {
                        badge(ui, g);
                    }
                    if self.eq.enabled {
                        badge(ui, "EQ");
                    }
                });
            });
        });

        self.viz_panel(ui);
    }

    /// The visualizer under the "now playing" header.
    fn viz_panel(&mut self, ui: &mut Ui) {
        if self.viz_as_background() {
            // It's already behind everything; leave the space open so it shows.
            let rest = ui.available_rect_before_wrap();
            let resp = ui.allocate_rect(rest, egui::Sense::click()).on_hover_text_at_pointer("Double-click for full screen");
            if resp.double_clicked() {
                let ctx = ui.ctx().clone();
                self.set_fullscreen(&ctx, true);
            }
            return;
        }
        ui.add_space(14.0);
        let viz_rect = ui.available_rect_before_wrap();
        if self.viz_mode != VizMode::Off && viz_rect.height() > 40.0 {
            ui.painter().rect_filled(viz_rect, CornerRadius::same(12), theme::BG);
            let inner = viz_rect.shrink2(vec2(14.0, 12.0));
            self.viz.draw(self.viz_mode, &ui.painter_at(viz_rect), inner);
            // Level meter along the top edge.
            let lvl = (self.viz.level() * 2.5).min(1.0);
            let bar = egui::Rect::from_min_size(viz_rect.min + vec2(14.0, 6.0), vec2((viz_rect.width() - 28.0) * lvl, 2.0));
            ui.painter().rect_filled(bar, CornerRadius::same(1), theme::ACCENT.gamma_multiply(0.6));
            let resp = ui.allocate_rect(viz_rect, egui::Sense::click()).on_hover_text_at_pointer("Double-click for full screen");
            if resp.double_clicked() {
                let ctx = ui.ctx().clone();
                self.set_fullscreen(&ctx, true);
            }
        }
    }

    fn empty_state(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.28);
            ui.label(RichText::new("♫").size(64.0).color(theme::ACCENT2));
            ui.add_space(8.0);
            ui.label(RichText::new("Nothing playing").size(22.0).strong());
            ui.label(RichText::new("Drop audio files or folders anywhere in this window").color(theme::TEXT_DIM));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let w = 260.0;
                ui.add_space(((ui.available_width() - w) * 0.5).max(0.0));
                if ui.add(egui::Button::new(RichText::new("  Add Files…  ").strong()).fill(theme::ACCENT2.gamma_multiply(0.6))).clicked() {
                    self.open_files_dialog();
                }
                if ui.button("  Add Folder…  ").clicked() {
                    self.open_folder_dialog();
                }
            });
            ui.add_space(10.0);
            ui.label(RichText::new("MP3 · AAC/M4A · MP4 · WAV · FLAC · ALAC · Ogg Vorbis · AIFF · CAF · MKV/WebM").small().color(theme::TEXT_FAINT));
        });
    }

    fn eq_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_eq;
        let mut eq = self.eq.clone();
        egui::Window::new("Equalizer")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_pos(ctx.content_rect().center() - vec2(260.0, 160.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut eq.enabled, "Enabled");
                    ui.add_space(12.0);
                    egui::ComboBox::from_id_salt("eq-preset")
                        .selected_text(
                            crate::engine::dsp::EQ_PRESETS.iter().find(|(_, g)| *g == eq.gains_db).map(|(n, _)| *n).unwrap_or("Custom"),
                        )
                        .show_ui(ui, |ui| {
                            for (name, gains) in crate::engine::dsp::EQ_PRESETS {
                                if ui.selectable_label(eq.gains_db == *gains, *name).clicked() {
                                    eq.gains_db = *gains;
                                    eq.enabled = true;
                                }
                            }
                        });
                    if ui.button("Reset").clicked() {
                        eq.gains_db = [0.0; 10];
                        eq.preamp_db = 0.0;
                    }
                });
                ui.add_space(8.0);
                ui.add_enabled_ui(eq.enabled, |ui| {
                    ui.horizontal(|ui| {
                        let r = crate::engine::dsp::EQ_RANGE_DB;
                        eq_slider(ui, &mut eq.preamp_db, -r..=r, "Pre");
                        ui.separator();
                        for (g, f) in eq.gains_db.iter_mut().zip(crate::engine::dsp::EQ_BANDS) {
                            let label = if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") };
                            eq_slider(ui, g, -r..=r, &label);
                        }
                    });
                });
            });
        self.show_eq = open;
        self.set_eq(eq);
    }

    fn info_windows(&mut self, ctx: &egui::Context) {
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut self.show_shortcuts)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::Grid::new("keys").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
                    for (k, d) in [
                        ("Space".to_string(), "Play / pause"),
                        ("← / →".into(), "Seek 5 seconds"),
                        ("Shift + ← / →".into(), "Seek 30 seconds"),
                        (format!("{cmd}← / {cmd}→"), "Previous / next track"),
                        ("N / P".into(), "Next / previous track"),
                        ("↑ / ↓".into(), "Volume"),
                        ("M".into(), "Mute"),
                        ("S".into(), "Shuffle"),
                        ("R".into(), "Cycle repeat mode"),
                        ("V / Shift + V".into(), "Next / previous visualizer"),
                        ("B".into(), "Visualizer as window background"),
                        ("F or F11".into(), "Full screen (Esc to leave)"),
                        ("H".into(), "Hide / show artwork and titles in full screen"),
                        ("I".into(), "Visualize system audio (Spotify, browser…)"),
                        ("L".into(), "Reveal playing track"),
                        ("Enter".into(), "Play selected"),
                        ("Delete".into(), "Remove selected"),
                        (format!("{cmd}A"), "Select all"),
                        (format!("{cmd}F"), "Search playlist"),
                        (format!("{cmd}O"), "Add files"),
                        (format!("{cmd}⇧O"), "Add folder"),
                        (format!("{cmd}E"), "Equalizer"),
                        (format!("{cmd}P"), "Show / hide playlist"),
                        (format!("{cmd},"), "Settings"),
                    ] {
                        ui.label(RichText::new(k).monospace().color(theme::ACCENT));
                        ui.label(d);
                        ui.end_row();
                    }
                });
            });
        if self.show_about && self.logo.is_none() {
            self.logo = image::load_from_memory(super::ICON_PNG).ok().map(|img| {
                let img = img.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                ctx.load_texture("soundwave-logo", ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
            });
        }
        let logo = self.logo.clone();
        egui::Window::new("About Soundwave")
            .open(&mut self.show_about)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if let Some(tex) = &logo {
                        ui.add(egui::Image::new(tex).fit_to_exact_size(vec2(96.0, 96.0)));
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new("Soundwave").size(24.0).strong().color(theme::ACCENT));
                    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(6.0);
                    ui.label("A fast, native audio player written in Rust.");
                    ui.label(RichText::new("egui · symphonia · cpal · rubato · rustfft").small().color(theme::TEXT_DIM));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("{} License · © 2026 Soundwave contributors", env!("CARGO_PKG_LICENSE")))
                            .small()
                            .color(theme::TEXT_DIM),
                    );
                });
            });
    }

    fn toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.born.elapsed() < Duration::from_secs(5));
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("soundwave-toasts"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -140.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                for t in &self.toasts {
                    let age = t.born.elapsed().as_secs_f32();
                    let alpha = (5.0 - age).clamp(0.0, 1.0) * (age * 6.0).min(1.0);
                    egui::Frame::new()
                        .fill(theme::SURFACE_HI.gamma_multiply(0.97 * alpha))
                        .stroke(egui::Stroke::new(1.0, if t.error { theme::DANGER } else { theme::BORDER }.gamma_multiply(alpha)))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(360.0);
                            ui.label(RichText::new(&t.text).color(theme::TEXT.gamma_multiply(alpha)));
                        });
                    ui.add_space(6.0);
                }
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn drop_overlay(&mut self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let rect = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("soundwave-drop")));
            p.rect_filled(rect, 0, theme::BG.gamma_multiply(0.85));
            p.rect_stroke(rect.shrink(16.0), 16, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Inside);
            p.text(rect.center(), Align2::CENTER_CENTER, "Drop to add to playlist", FontId::proportional(26.0), Color32::WHITE);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            let autoplay = self.status == Status::Stopped;
            self.add_paths(dropped, autoplay);
        }
    }
}

impl eframe::App for App {
    /// Final save on every kind of exit (⌘Q, Quit from the Dock, logout), not just the close button.
    fn on_exit(&mut self) {
        persist::save(&self.snapshot());
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Files opened from Finder ("Open With", double-click, Dock drop) are played right away.
        #[cfg(target_os = "macos")]
        {
            let opened = crate::macos_open::take();
            if !opened.is_empty() {
                self.add_paths(opened, true);
            }
        }
        // Files double-clicked while we're running arrive from the new process (see
        // single_instance); a launch without files just brings the window forward.
        #[cfg(not(target_os = "macos"))]
        if let Some(opened) = crate::single_instance::take() {
            if !opened.is_empty() {
                self.add_paths(opened, true);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.pump(ctx);
        self.sync_fullscreen(ctx);
        self.pump_listen(ctx);
        let n = match self.listen.as_mut() {
            Some(l) => {
                // Our own (paused) output isn't what's on screen; keep its tap drained.
                let stale = self.engine.viz.slots();
                if let Ok(c) = self.engine.viz.read_chunk(stale) {
                    c.commit_all();
                }
                self.viz.ingest(&mut l.capture.rx)
            }
            None => self.viz.ingest(&mut self.engine.viz),
        };
        let dt = self.last_frame.elapsed().as_secs_f32().clamp(0.001, 0.1);
        self.last_frame = Instant::now();
        if n > 0 || !self.viz.is_silent() {
            self.viz.analyze(dt);
        }

        if self.last_save.elapsed() > Duration::from_secs(20) {
            persist::save(&self.snapshot());
            self.last_save = Instant::now();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            persist::save(&self.snapshot());
        }

        // Animate while audio flows or the bars are still settling; otherwise idle.
        if self.status == Status::Playing || self.listen.is_some() || !self.viz.is_silent() {
            ctx.request_repaint();
        } else if self.status != Status::Stopped || !self.segments.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drop_overlay(&ctx);

        if self.fs.on {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ui, |ui| self.fullscreen_view(ui));
            self.eq_window(&ctx);
            self.info_windows(&ctx);
            self.toasts(&ctx);
            self.shortcuts(&ctx);
            return;
        }

        // With the visualizer as background, paint it first (under the panels) and let the
        // panels show it through translucent fills.
        let bg = self.viz_as_background();
        if bg {
            self.paint_viz_background(&ctx);
        }
        let fill = |c: Color32, alpha: u8| if bg { Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha) } else { c };

        egui::Panel::top("menu")
            .frame(egui::Frame::new().fill(fill(theme::BG, 150)).inner_margin(egui::Margin::symmetric(8, 4)))
            .show(ui, |ui| self.menu_bar(ui));

        egui::Panel::bottom("transport")
            .resizable(false)
            .frame(egui::Frame::new().fill(fill(theme::PANEL, 200)).inner_margin(egui::Margin::symmetric(18, 6)))
            .show(ui, |ui| self.transport(ui));

        // Settings gets the full width; the playlist comes back when it closes.
        if self.show_playlist && !self.show_settings {
            egui::Panel::right("playlist")
                .resizable(true)
                .default_size(470.0)
                .size_range(280.0..=900.0)
                .frame(egui::Frame::new().fill(fill(theme::PANEL, 215)).inner_margin(egui::Margin::same(12)))
                .show(ui, |ui| self.playlist_panel(ui));
        }

        let margin = if self.show_settings { 16 } else { 24 };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(fill(theme::BG, 0)).inner_margin(egui::Margin::same(margin)))
            .show(ui, |ui| {
                if self.show_settings {
                    self.settings_page(ui);
                } else {
                    self.now_playing(ui);
                }
            });

        self.eq_window(&ctx);
        self.info_windows(&ctx);
        self.file_types.show(&ctx);
        self.toasts(&ctx);
        // Last, so a text field that took focus this frame owns the keystrokes.
        self.shortcuts(&ctx);
    }
}

impl App {
    /// Shows the playlist, leaving Settings (which takes the playlist's space) if it's open.
    pub(super) fn reveal_playlist(&mut self) {
        self.show_playlist = true;
        self.show_settings = false;
    }

    pub(super) fn viz_as_background(&self) -> bool {
        self.viz_background && self.viz_mode != VizMode::Off
    }

    /// Draws the visualizer over the whole window, dimmed so the UI on top stays legible.
    fn paint_viz_background(&mut self, ctx: &egui::Context) {
        let rect = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(rect, 0.0, theme::BG);
        let inner = rect.shrink2(vec2(rect.width() * 0.03, rect.height() * 0.08));
        let viz_rect = if self.viz_mode.is_backdrop() { rect } else { inner };
        self.viz.draw(self.viz_mode, &painter, viz_rect);
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha((self.viz_bg_dim.clamp(0.0, MAX_BG_DIM) * 255.0) as u8));
    }

    pub(super) fn toggle_playlist(&mut self) {
        if self.show_playlist && !self.show_settings {
            self.show_playlist = false;
        } else {
            self.reveal_playlist();
        }
    }
}

/// Upper limit for background dimming: past this the visualizer would all but vanish.
pub(super) const MAX_BG_DIM: f32 = 0.9;

pub(super) fn badge(ui: &mut Ui, text: &str) -> egui::Response {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| ui.label(RichText::new(text).size(11.0).color(theme::TEXT_DIM)))
        .response
}

pub(super) fn eq_slider(ui: &mut Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, label: &str) {
    ui.vertical(|ui| {
        ui.set_width(34.0);
        // For vertical sliders egui uses `slider_width` as the track length.
        ui.spacing_mut().slider_width = 150.0;
        ui.label(RichText::new(format!("{:+.0}", v)).small().monospace().color(theme::TEXT_DIM));
        let r = ui.add(egui::Slider::new(v, range).vertical().show_value(false).step_by(0.5));
        if r.double_clicked() {
            *v = 0.0;
        }
        ui.label(RichText::new(label).small().color(theme::TEXT_DIM));
    });
}

pub(super) fn cover_placeholder(ui: &mut Ui, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    let mut mesh = egui::Mesh::default();
    let c = [theme::ACCENT.gamma_multiply(0.5), theme::ACCENT2.gamma_multiply(0.5), theme::ACCENT3.gamma_multiply(0.4), theme::ACCENT2.gamma_multiply(0.35)];
    mesh.colored_vertex(r.left_top(), c[0]);
    mesh.colored_vertex(r.right_top(), c[1]);
    mesh.colored_vertex(r.right_bottom(), c[2]);
    mesh.colored_vertex(r.left_bottom(), c[3]);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    let p = ui.painter_at(r);
    p.add(egui::Shape::mesh(mesh));
    p.text(r.center(), Align2::CENTER_CENTER, "♫", FontId::proportional(size * 0.4), Color32::WHITE.gamma_multiply(0.85));
}

/// Decodes embedded artwork (downscaled for texture upload, up to 1000 px for full screen) and
/// a small blurred copy for the full-screen backdrop.
pub(super) fn decode_cover(bytes: &[u8]) -> Option<(ColorImage, ColorImage)> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > 1000 || img.height() > 1000 {
        img.resize(1000, 1000, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let to_color = |rgba: image::RgbaImage| {
        ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
    };
    // Shrinking first keeps the blur cheap; linear filtering smooths it further when stretched.
    let small = img.resize_exact(40, 40, image::imageops::FilterType::Triangle).to_rgba8();
    let blurred = image::imageops::blur(&small, 3.0);
    Some((to_color(img.to_rgba8()), to_color(blurred)))
}
