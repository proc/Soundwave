//! Saving and restoring the session (playlist, settings, resume position).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::engine::dsp::EqSettings;
use crate::playlist::{RepeatMode, Track};
use crate::ui::visualizer::VizMode;

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub tracks: Vec<Track>,
    pub current_index: Option<usize>,
    pub position: f64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub eq: EqSettings,
    pub viz: VizMode,
    pub device: Option<String>,
    pub follow_playing: bool,
    pub show_playlist: bool,
    /// Draw the visualizer behind the whole window instead of in its own band.
    pub viz_background: bool,
    /// How much the background visualizer is darkened, 0 (not at all) to 0.9.
    pub viz_bg_dim: f32,
    /// Full screen shows only the visualizer: no artwork or song titles.
    pub fs_hide_info: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            current_index: None,
            position: 0.0,
            volume: 0.8,
            muted: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            eq: EqSettings::default(),
            viz: VizMode::Spectrum,
            device: None,
            follow_playing: true,
            show_playlist: true,
            viz_background: false,
            viz_bg_dim: 0.43,
            fs_hide_info: false,
        }
    }
}

fn path() -> Option<PathBuf> {
    // SOUNDWAVE_CONFIG_DIR lets tests and portable installs keep the session elsewhere.
    let dir = match std::env::var_os("SOUNDWAVE_CONFIG_DIR") {
        Some(d) => PathBuf::from(d),
        None => dirs::config_dir()?.join("soundwave"),
    };
    Some(dir.join("session.json"))
}

pub fn load() -> Saved {
    path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(s: &Saved) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Write atomically so a crash mid-save can't corrupt the session.
    let tmp = p.with_extension("json.tmp");
    if let Ok(bytes) = serde_json::to_vec(s)
        && std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
}
