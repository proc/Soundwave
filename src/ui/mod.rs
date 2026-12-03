//! The egui user interface.

pub mod app;
mod file_types;
mod fullscreen;
mod library;
mod listen;
mod settings;
pub mod theme;
pub mod visualizer;
mod widgets;

pub use app::App;

/// The application icon / logo (rendered from `assets/icon.svg`), embedded in the binary.
pub const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// Decodes the embedded icon for the window / Dock / taskbar.
pub fn icon_data() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}
