//! Soundwave — a fast, native audio player.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use soundwave::ui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    // Files/folders passed on the command line are added and played.
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.exists()).collect();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Soundwave")
        .with_app_id("soundwave")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([820.0, 520.0])
        .with_drag_and_drop(true);
    if let Some(icon) = ui::icon_data() {
        viewport = viewport.with_icon(icon);
    }
    #[cfg(target_os = "macos")]
    soundwave::macos_open::install();

    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Soundwave", options, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, files)))))
}
