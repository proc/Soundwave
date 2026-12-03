//! Soundwave — a fast, native audio player.
//!
//! The crate is split into the audio [`engine`] (decoding, DSP, device output), the shared
//! [`playlist`] model, session [`persist`]ence, file type [`assoc`]iations and the egui [`ui`].

pub mod assoc;
pub mod engine;
#[cfg(target_os = "macos")]
pub mod macos_open;
pub mod persist;
pub mod playlist;
#[cfg(not(target_os = "macos"))]
pub mod single_instance;
pub mod ui;
