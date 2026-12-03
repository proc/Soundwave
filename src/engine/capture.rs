//! System-audio capture ("loopback"): records whatever the computer is playing, such as Spotify,
//! a browser or a game, so the visualizers can run on it.
//!
//! - **macOS 14.6+:** cpal creates a Core Audio process tap on the default output device when an
//!   input stream is opened on it. The first time, macOS asks for permission to record system
//!   audio (the app bundle's `NSAudioCaptureUsageDescription` explains why).
//! - **Windows:** opening an input stream on the default output device uses WASAPI loopback.
//! - **Linux:** the PulseAudio host (which PipeWire also serves) exposes a `.monitor` source for
//!   every output; we record the default output's monitor.
//!
//! Samples are mixed to mono and pushed into a ring buffer the UI drains, like the playback tap.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

pub struct Capture {
    /// Held to keep capturing; dropping it stops (and on macOS removes the tap).
    _stream: cpal::Stream,
    pub rx: rtrb::Consumer<f32>,
    pub rate: u32,
    /// What is being recorded, e.g. "MacBook Pro Speakers" or "Monitor of Built-in Audio".
    pub source: String,
    failed: Arc<AtomicBool>,
}

impl Capture {
    /// The stream reported an error (e.g. the device went away).
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

/// Starts capturing system audio.
pub fn start() -> Result<Capture, String> {
    let (device, supported) = loopback_device()?;
    let source = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "System audio".into());
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate;
    let channels = (config.channels as usize).max(1);
    let (tx, rx) = rtrb::RingBuffer::<f32>::new((rate as usize / 2).max(8192));
    let failed = Arc::new(AtomicBool::new(false));
    let f = failed.clone();
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, channels, tx, f),
        SampleFormat::F64 => build::<f64>(&device, config, channels, tx, f),
        SampleFormat::I16 => build::<i16>(&device, config, channels, tx, f),
        SampleFormat::I32 => build::<i32>(&device, config, channels, tx, f),
        SampleFormat::U16 => build::<u16>(&device, config, channels, tx, f),
        SampleFormat::U8 => build::<u8>(&device, config, channels, tx, f),
        SampleFormat::I8 => build::<i8>(&device, config, channels, tx, f),
        other => return Err(format!("unsupported capture sample format {other}")),
    }?;
    stream.play().map_err(|e| format!("Couldn't start capturing system audio: {e}"))?;
    Ok(Capture { _stream: stream, rx, rate, source, failed })
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut tx: rtrb::Producer<f32>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                for frame in data.chunks_exact(channels) {
                    let mono = frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32;
                    // A full buffer just means the UI is behind; dropping samples is fine here.
                    let _ = tx.push(mono);
                }
            },
            move |err| {
                eprintln!("system audio capture error: {err}");
                failed.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| capture_error(&e.to_string()))
}

#[cfg(target_os = "macos")]
fn capture_error(e: &str) -> String {
    format!("Couldn't capture system audio ({e}). This needs macOS 14.6 or later and permission to record system audio (System Settings → Privacy & Security → Screen & System Audio Recording).")
}

#[cfg(not(target_os = "macos"))]
fn capture_error(e: &str) -> String {
    format!("Couldn't capture system audio: {e}")
}

/// The default output device, opened as an input: cpal turns that into loopback capture.
#[cfg(not(target_os = "linux"))]
fn loopback_device() -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let device = cpal::default_host().default_output_device().ok_or("No audio output device to capture from.")?;
    let config = device.default_output_config().map_err(|e| format!("Can't read the output format: {e}"))?;
    Ok((device, config))
}

/// The monitor source of the default output (PulseAudio or PipeWire).
#[cfg(target_os = "linux")]
fn loopback_device() -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let host = cpal::host_from_id(cpal::HostId::PulseAudio)
        .map_err(|_| "Capturing system audio needs PulseAudio or PipeWire (with pipewire-pulse).".to_string())?;
    let id = |d: &cpal::Device| d.id().map(|i| i.id().to_string()).unwrap_or_default();
    let default_sink = host.default_output_device().map(|d| id(&d));
    let mut monitors: Vec<cpal::Device> = host
        .input_devices()
        .map_err(|e| format!("Can't list audio sources: {e}"))?
        .filter(|d| id(d).ends_with(".monitor"))
        .collect();
    let preferred = default_sink.and_then(|s| monitors.iter().position(|d| id(d) == format!("{s}.monitor")));
    let device = match preferred {
        Some(i) => monitors.swap_remove(i),
        None => monitors.into_iter().next().ok_or("No output monitor source found to capture from.")?,
    };
    let config = device.default_input_config().map_err(|e| format!("Can't read the monitor format: {e}"))?;
    Ok((device, config))
}
