//! In-app Settings page (Visualizer, Audio, Playback, File Types).

use egui::{Align, CornerRadius, Layout, RichText, Stroke, Ui, UiBuilder, vec2};

use super::app::{App, eq_slider};
use super::theme;
use super::visualizer::{VizCategory, VizMode};
use crate::playlist::RepeatMode;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum SettingsTab {
    #[default]
    Visualizer,
    Audio,
    Playback,
    FileTypes,
}

impl SettingsTab {
    const ALL: [SettingsTab; 4] = [
        SettingsTab::Visualizer,
        SettingsTab::Audio,
        SettingsTab::Playback,
        SettingsTab::FileTypes,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Visualizer => "Visualizer",
            Self::Audio => "Audio",
            Self::Playback => "Playback",
            Self::FileTypes => "File Types",
        }
    }
}

impl App {
    pub(super) fn open_settings(&mut self, tab: SettingsTab) {
        if tab == SettingsTab::FileTypes {
            self.file_types.reset_visit();
        }
        if tab == SettingsTab::Audio && self.devices.is_empty() {
            self.devices = crate::engine::output::device_names();
        }
        self.settings_tab = tab;
        self.show_settings = true;
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        // Header bar.
        ui.horizontal(|ui| {
            if ui.button("← Back").on_hover_text("Return to Now Playing (Esc)").clicked() {
                self.show_settings = false;
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Settings").size(18.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("Esc to close").small().color(theme::TEXT_FAINT));
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(6.0);

        // Wide windows get a category sidebar; narrow ones a row of tabs above the content.
        let area = ui.available_rect_before_wrap();
        let sidebar = area.width() >= 640.0;
        let body = if sidebar {
            let nav_w = 150.0;
            let nav = egui::Rect::from_min_size(area.min, vec2(nav_w, area.height()));
            ui.scope_builder(UiBuilder::new().max_rect(nav).layout(Layout::top_down(Align::Min)), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for tab in SettingsTab::ALL {
                    self.tab_button(ui, tab, vec2(nav_w - 8.0, 30.0));
                }
            });
            let x = area.left() + nav_w + 8.0;
            ui.painter().vline(x, area.y_range(), Stroke::new(1.0, theme::BORDER));
            egui::Rect::from_min_max(egui::pos2(x + 16.0, area.top()), area.max)
        } else {
            let row = egui::Rect::from_min_size(area.min, vec2(area.width(), 30.0));
            ui.scope_builder(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = ((area.width() - 12.0) / SettingsTab::ALL.len() as f32).max(60.0);
                for tab in SettingsTab::ALL {
                    self.tab_button(ui, tab, vec2(w, 28.0));
                }
            });
            egui::Rect::from_min_max(egui::pos2(area.left(), area.top() + 40.0), area.max)
        };
        ui.allocate_rect(area, egui::Sense::hover());

        // Scrollable body, in a top-down layout of its own.
        ui.scope_builder(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)), |ui| {
            egui::ScrollArea::vertical().id_salt(("settings-body", self.settings_tab as u8)).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(760.0));
                match self.settings_tab {
                    SettingsTab::Visualizer => self.settings_visualizer(ui),
                    SettingsTab::Audio => self.settings_audio(ui),
                    SettingsTab::Playback => self.settings_playback(ui),
                    SettingsTab::FileTypes => self.settings_file_types(ui),
                }
                ui.add_space(16.0);
            });
        });
    }

    fn tab_button(&mut self, ui: &mut Ui, tab: SettingsTab, size: egui::Vec2) {
        let active = self.settings_tab == tab;
        let fill = if active { theme::ACCENT2.gamma_multiply(0.32) } else { egui::Color32::TRANSPARENT };
        let stroke = if active { Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.7)) } else { Stroke::NONE };
        let text_col = if active { egui::Color32::WHITE } else { theme::TEXT_DIM };
        let btn = egui::Button::new(RichText::new(tab.label()).color(text_col).strong())
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .min_size(size);
        if ui.add(btn).clicked() && !active {
            if tab == SettingsTab::FileTypes {
                self.file_types.reset_visit();
            }
            if tab == SettingsTab::Audio && self.devices.is_empty() {
                self.devices = crate::engine::output::device_names();
            }
            self.settings_tab = tab;
        }
    }

    fn settings_visualizer(&mut self, ui: &mut Ui) {
        section_header(ui, "Visualizer", "Pick a live audio visualization or capture system audio.");

        // Live preview card.
        let preview_w = ui.available_width();
        let preview_h = (preview_w * 0.22).clamp(80.0, 130.0);
        let (preview_rect, resp) = ui.allocate_exact_size(vec2(preview_w, preview_h), egui::Sense::click());
        ui.painter().rect_filled(preview_rect, CornerRadius::same(12), theme::BG);
        ui.painter().rect_stroke(preview_rect, CornerRadius::same(12), Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);
        if self.viz_mode != VizMode::Off {
            let inner = preview_rect.shrink2(vec2(10.0, 10.0));
            self.viz.draw(self.viz_mode, &ui.painter_at(preview_rect), inner);
        } else {
            ui.painter().text(
                preview_rect.center(),
                egui::Align2::CENTER_CENTER,
                "Visualizer Off",
                egui::FontId::proportional(14.0),
                theme::TEXT_FAINT,
            );
        }
        if resp.on_hover_text("Double-click for full screen").double_clicked() {
            let ctx = ui.ctx().clone();
            self.set_fullscreen(&ctx, true);
        }

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(self.viz_mode.label()).strong().color(theme::ACCENT));
            ui.add_space(8.0);
            if ui.small_button("← Prev").on_hover_text("Previous visualizer (⇧V)").clicked() {
                self.set_viz_mode(self.viz_mode.prev());
            }
            if ui.small_button("Next →").on_hover_text("Next visualizer (V)").clicked() {
                self.set_viz_mode(self.viz_mode.next());
            }
            if ui.small_button("⛶ Full Screen").on_hover_text("Enter full screen (F)").clicked() {
                let ctx = ui.ctx().clone();
                self.set_fullscreen(&ctx, true);
            }
        });

        ui.add_space(14.0);

        // Categorized visualizer picker.
        for cat in VizCategory::ALL {
            ui.label(RichText::new(cat.label().to_uppercase()).small().strong().color(theme::TEXT_DIM));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for m in VizMode::ALL.into_iter().filter(|m| m.category() == cat) {
                    let selected = self.viz_mode == m;
                    let fill = if selected { theme::ACCENT2.gamma_multiply(0.38) } else { theme::SURFACE };
                    let stroke = if selected { Stroke::new(1.2, theme::ACCENT) } else { Stroke::new(1.0, theme::BORDER) };
                    let text_col = if selected { egui::Color32::WHITE } else { theme::TEXT };
                    let btn = egui::Button::new(RichText::new(m.label()).color(text_col))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(vec2(108.0, 26.0));
                    if ui.add(btn).clicked() {
                        self.set_viz_mode(m);
                    }
                }
            });
            ui.add_space(8.0);
        }

        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("DISPLAY").small().strong().color(theme::TEXT_DIM));
        ui.add_space(4.0);
        ui.checkbox(&mut self.viz_background, "Show as window background (B)");
        ui.add(
            egui::Label::new(
                RichText::new("Fill the whole window behind the player and playlist, not just the band under the artwork.")
                    .small()
                    .color(theme::TEXT_DIM),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        ui.add_enabled_ui(self.viz_background, |ui| {
            ui.horizontal(|ui| {
                ui.label("Dim background");
                let mut pct = self.viz_bg_dim * 100.0;
                let max = super::app::MAX_BG_DIM * 100.0;
                let r = ui.add(egui::Slider::new(&mut pct, 0.0..=max).step_by(1.0).suffix("%"));
                if r.changed() {
                    self.viz_bg_dim = pct / 100.0;
                }
                if r.double_clicked() {
                    self.viz_bg_dim = crate::persist::Saved::default().viz_bg_dim;
                }
            })
            .response
            .on_hover_text("Darkens the visualizer behind the window so text stays readable. Double-click the slider to reset.");
        });
        ui.add_space(6.0);
        ui.checkbox(&mut self.fs_hide_info, "Hide artwork and titles in full screen (H)");
        ui.add_space(10.0);
        ui.label(RichText::new("SYSTEM AUDIO").small().strong().color(theme::TEXT_DIM));
        ui.add_space(4.0);
        let mut listening = self.listen.is_some();
        if ui.checkbox(&mut listening, "Visualize system audio (I)").changed() {
            self.toggle_listen();
        }
        ui.label(
            RichText::new("Drive the visualizers from whatever your computer is playing (Spotify, browser, etc.).")
                .small()
                .color(theme::TEXT_DIM),
        );
    }

    fn settings_audio(&mut self, ui: &mut Ui) {
        section_header(ui, "Audio", "Select the output device and tune the 10-band equalizer.");

        // Output device section.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("OUTPUT DEVICE").small().strong().color(theme::TEXT_DIM));
            ui.add_space(8.0);
            if ui.small_button("Refresh Devices").clicked() {
                self.devices = crate::engine::output::device_names();
            }
        });
        ui.add_space(6.0);

        settings_card(ui, |ui| {
            if ui.radio(self.device_pref.is_none(), "System Default").clicked() {
                self.switch_device(None);
            }
            for d in self.devices.clone() {
                if ui.radio(self.device_pref.as_deref() == Some(d.as_str()), &d).clicked() {
                    self.switch_device(Some(d));
                }
            }
            if let Some((rate, ch)) = self.engine.output_format() {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                let current = self.engine.device_name().to_string();
                ui.label(RichText::new(format!("Active: {current} · {rate} Hz · {ch} ch · f32 pipeline")).small().color(theme::TEXT_DIM));
            }
        });

        ui.add_space(16.0);
        ui.label(RichText::new("EQUALIZER").small().strong().color(theme::TEXT_DIM));
        ui.add_space(6.0);

        let mut eq = self.eq.clone();
        settings_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut eq.enabled, "Enabled");
                ui.add_space(12.0);
                egui::ComboBox::from_id_salt("settings-eq-preset")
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
                egui::ScrollArea::horizontal().id_salt("settings-eq-scroll").show(ui, |ui| ui.horizontal(|ui| {
                    let r = crate::engine::dsp::EQ_RANGE_DB;
                    eq_slider(ui, &mut eq.preamp_db, -r..=r, "Pre");
                    ui.separator();
                    for (g, f) in eq.gains_db.iter_mut().zip(crate::engine::dsp::EQ_BANDS) {
                        let label = if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") };
                        eq_slider(ui, g, -r..=r, &label);
                    }
                }));
            });
        });
        self.set_eq(eq);
    }

    fn settings_playback(&mut self, ui: &mut Ui) {
        section_header(ui, "Playback & Interface", "Control queue behavior and playlist layout.");

        ui.label(RichText::new("QUEUE").small().strong().color(theme::TEXT_DIM));
        ui.add_space(6.0);
        settings_card(ui, |ui| {
            let mut shuffle = self.playlist.lock().shuffle;
            if ui.checkbox(&mut shuffle, "Shuffle playback (S)").changed() {
                self.toggle_shuffle();
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Repeat mode (R)").color(theme::TEXT_DIM));
            ui.add_space(2.0);
            let mut repeat = self.playlist.lock().repeat;
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut repeat, RepeatMode::Off, "Off");
                ui.radio_value(&mut repeat, RepeatMode::All, "Repeat All");
                ui.radio_value(&mut repeat, RepeatMode::One, "Repeat One");
            });
            self.playlist.lock().repeat = repeat;
        });

        ui.add_space(12.0);
        ui.label(RichText::new("PLAYLIST").small().strong().color(theme::TEXT_DIM));
        ui.add_space(6.0);
        settings_card(ui, |ui| {
            ui.checkbox(&mut self.follow_playing, "Follow playing track");
            ui.label(
                RichText::new("Automatically scroll the playlist to keep the active track visible.")
                    .small()
                    .color(theme::TEXT_DIM),
            );
            ui.add_space(8.0);
            ui.checkbox(&mut self.show_playlist, "Show playlist sidebar");
        });
    }

    fn settings_file_types(&mut self, ui: &mut Ui) {
        section_header(ui, "File Types", "Register Soundwave as the default player for audio files.");
        settings_card(ui, |ui| {
            self.file_types.show_inline(ui);
        });
    }
}

fn section_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(17.0).strong());
    ui.add(egui::Label::new(RichText::new(subtitle).small().color(theme::TEXT_DIM)).wrap());
    ui.add_space(10.0);
}

fn settings_card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(theme::PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            // Fill the column, never wider: a fixed minimum pushed content off narrow windows.
            ui.set_width(ui.available_width());
            body(ui);
        });
}
