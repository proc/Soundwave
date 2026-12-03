//! Audio engine: owns the output stream and talks to the decoder thread.

pub mod capture;
pub mod decoder;
pub mod dsp;
pub mod meta;
pub mod nowplaying;
pub mod output;
pub mod source;
pub mod waveform;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;

use crate::playlist::Playlist;
use dsp::EqSettings;
use output::Shared;

/// Ring buffer length. Long enough to ride out UI hiccups, short enough for snappy seeks.
const RING_SECONDS: f32 = 0.35;
const VIZ_CAPACITY: usize = 1 << 15;

pub enum Command {
    Play { id: u64, path: PathBuf, start: f64, seq: u64 },
    Seek { id: u64, secs: f64, seq: u64 },
    Stop,
    SetEq(EqSettings),
    SetOutput { producer: rtrb::Producer<f32>, rate: u32, channels: usize },
    Shutdown,
}

#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub duration: Option<f64>,
    pub sample_rate: u32,
    pub channels: usize,
    pub codec: String,
}

pub enum Event {
    /// `seq` echoes the latest Play/Seek handled, so the UI can drop stale events.
    /// Audio for track `id`, starting at `start_secs`, begins at output frame `start_frame`.
    Segment { id: u64, start_frame: u64, start_secs: f64, info: Option<TrackInfo>, seq: u64 },
    /// The queue ran out; playback stops once output frame `at_frame` is reached.
    Ended { at_frame: u64, seq: u64 },
    Error { id: u64, message: String },
}

pub struct Engine {
    pub shared: Arc<Shared>,
    tx: Sender<Command>,
    pub events: Receiver<Event>,
    output: Option<output::Output>,
    pub viz: rtrb::Consumer<f32>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub error: Option<String>,
}

impl Engine {
    pub fn new(
        playlist: Arc<Mutex<Playlist>>,
        repaint: Box<dyn Fn() + Send>,
        device: Option<&str>,
        eq: EqSettings,
    ) -> Self {
        let shared = Shared::new();
        let (viz_tx, viz_rx) = rtrb::RingBuffer::new(VIZ_CAPACITY);
        let (cmd_tx, cmd_rx) = unbounded();
        let (evt_tx, evt_rx) = unbounded();

        let (output, producer, error) =
            match output::open(device, shared.clone(), RING_SECONDS, viz_tx) {
                Ok((o, p)) => (Some(o), p, None),
                Err(e) => {
                    // Keep running without sound so the UI is still usable.
                    let (p, _c) = rtrb::RingBuffer::new(4096);
                    (None, p, Some(e))
                }
            };
        let (rate, channels) = output.as_ref().map(|o| (o.rate, o.channels)).unwrap_or((48_000, 2));
        let thread = decoder::Decoder::spawn(
            cmd_rx,
            evt_tx,
            shared.clone(),
            playlist,
            repaint,
            producer,
            rate,
            channels,
            eq,
        );
        Self { shared, tx: cmd_tx, events: evt_rx, output, viz: viz_rx, thread: Some(thread), error }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    pub fn rate(&self) -> u32 {
        self.output.as_ref().map(|o| o.rate).unwrap_or(48_000)
    }

    pub fn device_name(&self) -> &str {
        self.output.as_ref().map(|o| o.device_name.as_str()).unwrap_or("No output")
    }

    pub fn output_format(&self) -> Option<(u32, usize)> {
        self.output.as_ref().map(|o| (o.rate, o.channels))
    }

    pub fn consumed(&self) -> u64 {
        self.shared.consumed.load(Ordering::Acquire)
    }

    pub fn set_paused(&self, p: bool) {
        self.shared.paused.store(p, Ordering::Relaxed);
    }

    pub fn set_volume(&self, v: f32) {
        self.shared.set_volume(v);
    }

    /// Switches to another output device. Playback is stopped; the caller restarts it.
    pub fn switch_device(&mut self, name: Option<&str>) -> Result<(), String> {
        let (viz_tx, viz_rx) = rtrb::RingBuffer::new(VIZ_CAPACITY);
        // Drop the old stream first; some backends allow only one stream per device.
        self.output = None;
        let (out, producer) = output::open(name, self.shared.clone(), RING_SECONDS, viz_tx)?;
        self.send(Command::SetOutput { producer, rate: out.rate, channels: out.channels });
        self.output = Some(out);
        self.viz = viz_rx;
        self.error = None;
        Ok(())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Command::Shutdown);
        self.output = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
