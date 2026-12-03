//! The "File Types" window: choose which file types open in Soundwave.

use std::sync::Arc;

use egui::{Align, Layout, RichText, vec2};
use parking_lot::Mutex;

use super::theme;
use crate::assoc::{self, FileType, Handler, Support, TYPES};

/// Results from the background thread (the system calls can block).
#[derive(Default)]
struct Shared {
    handlers: Option<Vec<Handler>>,
    /// Outcome of the last "make default": (message, is_error).
    message: Option<(String, bool)>,
    busy: bool,
}

pub struct FileTypesWindow {
    pub open: bool,
    was_open: bool,
    support: Option<Support>,
    selected: Vec<bool>,
    shared: Arc<Mutex<Shared>>,
}

impl Default for FileTypesWindow {
    fn default() -> Self {
        Self {
            open: false,
            was_open: false,
            support: None,
            // Audio types are ticked by default; video containers (audio-only playback) are not.
            selected: TYPES.iter().map(|t| !t.video).collect(),
            shared: Arc::default(),
        }
    }
}

impl FileTypesWindow {
    /// Re-reads which app opens each type, in the background.
    fn refresh(&self, ctx: &egui::Context) {
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        shared.lock().busy = true;
        std::thread::spawn(move || {
            let all: Vec<&FileType> = TYPES.iter().collect();
            let handlers = assoc::current(&all);
            let mut s = shared.lock();
            s.handlers = Some(handlers);
            s.busy = false;
            ctx.request_repaint();
        });
    }

    fn make_default(&self, ctx: &egui::Context) {
        let chosen: Vec<&'static FileType> =
            TYPES.iter().zip(&self.selected).filter(|(_, on)| **on).map(|(t, _)| t).collect();
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        {
            let mut s = shared.lock();
            s.busy = true;
            s.message = None;
        }
        std::thread::spawn(move || {
            let result = assoc::set_default(&chosen);
            let all: Vec<&FileType> = TYPES.iter().collect();
            let handlers = assoc::current(&all);
            let mut s = shared.lock();
            s.message = Some(match result {
                Ok(m) => (m, false),
                Err(e) => (e, true),
            });
            s.handlers = Some(handlers);
            s.busy = false;
            ctx.request_repaint();
        });
    }

    /// Renders the file-types association controls inline (used by the Settings page).
    pub fn show_inline(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.was_open {
            let support = assoc::support();
            if !matches!(support, Support::Unavailable(_)) {
                self.refresh(&ctx);
            }
            self.support = Some(support);
            self.was_open = true;
        }
        let mut apply = false;
        self.render_body(ui, &mut apply);
        if apply {
            self.make_default(&ctx);
        }
    }

    /// Resets the one-shot refresh flag so re-entering File Types re-reads OS defaults.
    pub fn reset_visit(&mut self) {
        self.was_open = false;
    }

    fn render_body(&mut self, ui: &mut egui::Ui, apply: &mut bool) {
        let support = self.support.clone().unwrap_or(Support::Direct);
        let (handlers, message, busy) = {
            let s = self.shared.lock();
            (s.handlers.clone(), s.message.clone(), s.busy)
        };

        ui.label(match support {
            Support::ViaSystemSettings => {
                "Choose the file types Soundwave should open. Windows asks you to confirm the change in Settings → Default apps."
            }
            _ => "Choose the file types Soundwave should open when you double-click them.",
        });
        ui.add_space(8.0);

        if let Support::Unavailable(reason) = &support {
            ui.label(RichText::new(reason).color(theme::DANGER));
            return;
        }

        // Scrolls sideways rather than spilling out of a narrow window.
        egui::ScrollArea::horizontal().id_salt("file-types-scroll").show(ui, |ui| {
        egui::Grid::new("file-types").num_columns(4).spacing(vec2(14.0, 5.0)).striped(true).show(ui, |ui| {
            ui.label("");
            ui.label(RichText::new("TYPE").small().color(theme::TEXT_FAINT));
            ui.label(RichText::new("").small());
            ui.label(RichText::new("OPENS WITH").small().color(theme::TEXT_FAINT));
            ui.end_row();
            for (i, t) in TYPES.iter().enumerate() {
                ui.checkbox(&mut self.selected[i], "");
                ui.label(RichText::new(format!(".{}", t.ext)).monospace().color(theme::ACCENT));
                let name = if t.video { format!("{} (plays audio only)", t.name) } else { t.name.to_string() };
                ui.label(name);
                match handlers.as_ref().and_then(|h| h.get(i)) {
                    None => ui.label(RichText::new("…").color(theme::TEXT_FAINT)),
                    Some(Handler::Soundwave) => ui.label(RichText::new("✔ Soundwave").color(theme::ACCENT)),
                    Some(Handler::Other(app)) => ui.label(RichText::new(app).color(theme::TEXT_DIM)),
                    Some(Handler::Nothing) => ui.label(RichText::new("No app").color(theme::TEXT_FAINT)),
                    Some(Handler::Unknown) => ui.label(RichText::new("Unknown").color(theme::TEXT_FAINT)),
                };
                ui.end_row();
            }
        });
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.small_button("Audio only").clicked() {
                for (s, t) in self.selected.iter_mut().zip(TYPES) {
                    *s = !t.video;
                }
            }
            if ui.small_button("All").clicked() {
                self.selected.iter_mut().for_each(|s| *s = true);
            }
            if ui.small_button("None").clicked() {
                self.selected.iter_mut().for_each(|s| *s = false);
            }
        });
        ui.add_space(10.0);

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = match support {
                Support::ViaSystemSettings => "Register and Open Settings…",
                _ => "Make Soundwave the Default",
            };
            let any = self.selected.iter().any(|s| *s);
            let button = egui::Button::new(RichText::new(label).strong()).fill(theme::ACCENT2);
            if ui.add_enabled(any && !busy, button).clicked() {
                *apply = true;
            }
            if busy {
                ui.spinner();
            }
        });

        if let Some((text, error)) = message {
            ui.add_space(6.0);
            ui.label(RichText::new(text).color(if error { theme::DANGER } else { theme::TEXT_DIM }));
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if self.open && !self.was_open {
            // Just opened: check support and read the current defaults.
            let support = assoc::support();
            if !matches!(support, Support::Unavailable(_)) {
                self.refresh(ctx);
            }
            self.support = Some(support);
        }
        self.was_open = self.open;
        if !self.open {
            return;
        }

        let mut open = self.open;
        let mut apply = false;
        egui::Window::new("File Types")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                self.render_body(ui, &mut apply);
            });
        if apply {
            self.make_default(ctx);
        }
        self.open = open;
    }
}
