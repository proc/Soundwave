//! The playlist panel: search, sortable virtualized table, selection and context actions.

use egui::{Align, CornerRadius, Layout, RichText, Sense, Ui, vec2};
use egui_extras::{Column, TableBuilder};

use super::app::{App, Status};
use super::theme;
use super::widgets::format_time;
use crate::playlist::SortKey;

enum Action {
    Play(u64),
    Remove(Vec<u64>),
    Reveal(std::path::PathBuf),
    PlayNext(Vec<u64>),
}

impl App {
    fn refresh_filter(&mut self) {
        let pl = self.playlist.lock();
        let key = (pl.version, self.search.clone());
        if key == self.filter_key {
            return;
        }
        let needle = self.search.trim().to_lowercase();
        let terms: Vec<&str> = needle.split_whitespace().collect();
        self.filtered = pl
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                terms.is_empty() || {
                    let hay = format!(
                        "{} {} {} {}",
                        t.title,
                        t.artist,
                        t.album,
                        t.path.file_name().map(|f| f.to_string_lossy()).unwrap_or_default()
                    )
                    .to_lowercase();
                    terms.iter().all(|term| hay.contains(term))
                }
            })
            .map(|(i, _)| i)
            .collect();
        self.filter_key = key;
    }

    pub(super) fn playlist_panel(&mut self, ui: &mut Ui) {
        self.refresh_filter();

        // Header
        let (count, total) = {
            let pl = self.playlist.lock();
            (pl.tracks.len(), pl.tracks.iter().filter_map(|t| t.duration).sum::<f64>())
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("Playlist").size(18.0).strong());
            ui.label(
                RichText::new(format!(
                    "{count} track{} · {}",
                    if count == 1 { "" } else { "s" },
                    format_time(total)
                ))
                .color(theme::TEXT_DIM)
                .size(12.0),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("⋯", |ui| {
                    if ui.button("Add Files…").clicked() {
                        ui.close();
                        self.open_files_dialog();
                    }
                    if ui.button("Add Folder…").clicked() {
                        ui.close();
                        self.open_folder_dialog();
                    }
                    ui.separator();
                    ui.label(RichText::new("Sort by").small().color(theme::TEXT_DIM));
                    for (label, key) in [
                        ("Title", SortKey::Title),
                        ("Artist", SortKey::Artist),
                        ("Album", SortKey::Album),
                        ("Duration", SortKey::Duration),
                        ("File path", SortKey::Path),
                    ] {
                        if ui.button(label).clicked() {
                            ui.close();
                            self.apply_sort(key);
                        }
                    }
                    ui.separator();
                    if ui.button("Shuffle Order Now").clicked() {
                        ui.close();
                        self.playlist.lock().reshuffle(self.now);
                    }
                    if ui.button(RichText::new("Clear Playlist").color(theme::DANGER)).clicked() {
                        ui.close();
                        self.clear_playlist();
                    }
                });
                if ui.button("＋ Add").on_hover_text("Add files (⌘O)").clicked() {
                    self.open_files_dialog();
                }
            });
        });
        ui.add_space(4.0);

        let search = egui::TextEdit::singleline(&mut self.search)
            .hint_text("🔍  Search title, artist, album…")
            .desired_width(f32::INFINITY)
            .margin(vec2(10.0, 6.0));
        let resp = ui.add(search);
        if std::mem::take(&mut self.focus_search) {
            resp.request_focus();
        }
        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search.clear();
            resp.surrender_focus();
        }
        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some(&i) = self.filtered.first() {
                let id = self.playlist.lock().tracks.get(i).map(|t| t.id);
                if let Some(id) = id {
                    self.play_id(id, 0.0);
                }
            }
        ui.add_space(6.0);

        if count == 0 {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Your playlist is empty").color(theme::TEXT_DIM));
                ui.label(RichText::new("Drag files here or press ⌘O").small().color(theme::TEXT_FAINT));
            });
            return;
        }
        if self.filtered.is_empty() {
            ui.label(RichText::new("No matches").color(theme::TEXT_DIM));
            return;
        }

        let mut actions = Vec::new();
        let playing_id = if self.status == Status::Stopped { None } else { self.now };
        let paused = self.status == Status::Paused;
        let now = self.now;
        let scroll_row = if std::mem::take(&mut self.scroll_to_current) {
            let pl = self.playlist.lock();
            now.and_then(|id| pl.index_of(id)).and_then(|i| self.filtered.iter().position(|&f| f == i))
        } else {
            None
        };
        let modifiers = ui.input(|i| i.modifiers);
        let row_h = 42.0;

        let playlist = self.playlist.clone();
        let pl = playlist.lock();
        let mut table = TableBuilder::new(ui)
            .striped(false)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(30.0))
            .column(Column::remainder().at_least(120.0).clip(true))
            .column(Column::initial(130.0).at_least(60.0).clip(true).resizable(true))
            .column(Column::exact(54.0))
            .min_scrolled_height(0.0);
        if let Some(r) = scroll_row {
            table = table.scroll_to_row(r, Some(Align::Center));
        }
        let mut sort_click = None;
        table
            .header(24.0, |mut h| {
                h.col(|ui| {
                    ui.label(RichText::new("#").small().color(theme::TEXT_FAINT));
                });
                for (label, key) in [("TITLE", SortKey::Title), ("ALBUM", SortKey::Album), ("TIME", SortKey::Duration)] {
                    h.col(|ui| {
                        let arrow = match self.sort {
                            Some((k, asc)) if k == key => if asc { " ▲" } else { " ▼" },
                            _ => "",
                        };
                        let r = ui.add(
                            egui::Label::new(RichText::new(format!("{label}{arrow}")).small().color(theme::TEXT_FAINT))
                                .sense(Sense::click()),
                        );
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            sort_click = Some(key);
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(row_h, self.filtered.len(), |mut row| {
                    let idx = self.filtered[row.index()];
                    let Some(t) = pl.tracks.get(idx) else { return };
                    let is_current = now == Some(t.id);
                    let selected = self.selected.contains(&t.id);
                    row.set_selected(selected);

                    let title_color = if t.failed {
                        theme::DANGER
                    } else if is_current {
                        theme::ACCENT
                    } else {
                        theme::TEXT
                    };
                    row.col(|ui| {
                        if playing_id == Some(t.id) {
                            playing_indicator(ui, paused);
                        } else {
                            ui.label(RichText::new(format!("{}", idx + 1)).small().monospace().color(theme::TEXT_FAINT));
                        }
                    });
                    row.col(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(egui::Label::new(RichText::new(&t.title).color(title_color).size(13.5)).truncate().selectable(false));
                            let sub = if t.artist.is_empty() {
                                t.path.parent().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
                            } else {
                                t.artist.clone()
                            };
                            ui.add(egui::Label::new(RichText::new(sub).color(theme::TEXT_DIM).size(11.5)).truncate().selectable(false));
                        });
                    });
                    row.col(|ui| {
                        ui.add(egui::Label::new(RichText::new(&t.album).color(theme::TEXT_DIM).size(12.0)).truncate().selectable(false));
                    });
                    row.col(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(t.duration.map(format_time).unwrap_or_default())
                                    .monospace()
                                    .size(11.5)
                                    .color(theme::TEXT_DIM),
                            );
                        });
                    });

                    let resp = row.response();
                    if resp.double_clicked() {
                        actions.push(Action::Play(t.id));
                    } else if resp.clicked() {
                        self.click_select(t.id, modifiers, &pl.tracks);
                    } else if resp.secondary_clicked() && !selected {
                        self.selected.clear();
                        self.selected.insert(t.id);
                        self.anchor = Some(t.id);
                    }
                    let id = t.id;
                    let path = t.path.clone();
                    let sel: Vec<u64> = if self.selected.contains(&id) { self.selected.iter().copied().collect() } else { vec![id] };
                    resp.on_hover_text_at_pointer(path.display().to_string()).context_menu(|ui| {
                        if ui.button("▶  Play").clicked() {
                            actions.push(Action::Play(id));
                        }
                        if ui.button("⏭  Play Next").clicked() {
                            actions.push(Action::PlayNext(sel.clone()));
                        }
                        let reveal = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Folder" };
                        if ui.button(reveal).clicked() {
                            actions.push(Action::Reveal(path.clone()));
                        }
                        ui.separator();
                        let label = if sel.len() > 1 { format!("Remove {} Tracks", sel.len()) } else { "Remove".into() };
                        if ui.button(RichText::new(label).color(theme::DANGER)).clicked() {
                            actions.push(Action::Remove(sel.clone()));
                        }
                    });
                });
            });
        drop(pl);

        if let Some(key) = sort_click {
            self.apply_sort(key);
        }
        for a in actions {
            match a {
                Action::Play(id) => self.play_id(id, 0.0),
                Action::Remove(ids) => self.remove_tracks(&ids),
                Action::Reveal(path) => reveal(&path),
                Action::PlayNext(ids) => {
                    let mut pl = self.playlist.lock();
                    let to = self.now.and_then(|n| pl.index_of(n)).map(|i| i + 1).unwrap_or(0);
                    let ids: Vec<u64> = ids.into_iter().filter(|i| Some(*i) != self.now).collect();
                    pl.move_tracks(&ids, to);
                    if pl.shuffle {
                        // In shuffle mode "play next" means: next in the shuffled order.
                        pl.shuffle = false;
                        drop(pl);
                        self.playlist.lock().set_shuffle(true, self.now);
                    }
                }
            }
        }
    }

    fn apply_sort(&mut self, key: SortKey) {
        let asc = match self.sort {
            Some((k, asc)) if k == key => !asc,
            _ => true,
        };
        self.sort = Some((key, asc));
        self.playlist.lock().sort(key, asc);
    }

    fn click_select(&mut self, id: u64, m: egui::Modifiers, tracks: &[crate::playlist::Track]) {
        if m.shift
            && let Some(anchor) = self.anchor {
                let pos = |x: u64| self.filtered.iter().position(|&i| tracks.get(i).map(|t| t.id) == Some(x));
                if let (Some(a), Some(b)) = (pos(anchor), pos(id)) {
                    let (lo, hi) = (a.min(b), a.max(b));
                    if !m.command {
                        self.selected.clear();
                    }
                    for &i in &self.filtered[lo..=hi] {
                        if let Some(t) = tracks.get(i) {
                            self.selected.insert(t.id);
                        }
                    }
                    return;
                }
            }
        if m.command {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
        } else {
            self.selected.clear();
            self.selected.insert(id);
        }
        self.anchor = Some(id);
    }
}

/// Animated equalizer-bars glyph for the playing row.
fn playing_indicator(ui: &mut Ui, paused: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(16.0, 14.0), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let p = ui.painter();
    for k in 0..3 {
        let phase = t * (5.0 + k as f32 * 1.7) + k as f32 * 1.3;
        let h = if paused { 0.35 } else { 0.3 + 0.7 * (0.5 + 0.5 * phase.sin()).powf(1.5) };
        let x = r.left() + 1.0 + k as f32 * 5.0;
        let bar = egui::Rect::from_min_max(egui::pos2(x, r.bottom() - r.height() * h), egui::pos2(x + 3.0, r.bottom()));
        p.rect_filled(bar, CornerRadius::same(1), theme::ACCENT);
    }
}

fn reveal(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(dir) = path.parent() {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}
