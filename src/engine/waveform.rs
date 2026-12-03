//! Background computation of a track's waveform overview (used for the seek bar).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::source::Source;

/// Peak values per 1/`BINS_PER_SEC` second, normalized to 0..=1.
pub const BINS_PER_SEC: f64 = 50.0;

pub struct Waveform {
    pub id: u64,
    pub peaks: Arc<Vec<f32>>,
    /// Seconds of audio the peaks cover.
    pub seconds: f64,
}

pub struct WaveformLoader {
    generation: Arc<AtomicU64>,
    tx: Sender<Waveform>,
    pub rx: Receiver<Waveform>,
}

impl WaveformLoader {
    pub fn new() -> Self {
        let (tx, rx) = unbounded();
        Self { generation: Arc::new(AtomicU64::new(0)), tx, rx }
    }

    /// Starts computing peaks for `path`, cancelling any computation already in progress.
    pub fn request(&self, id: u64, path: PathBuf, repaint: impl Fn() + Send + 'static) {
        let my_gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let generation = self.generation.clone();
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("soundwave-waveform".into()).spawn(move || {
            let Ok(mut src) = Source::open(&path) else { return };
            let mut buf = Vec::new();
            let mut peaks = Vec::new();
            let mut acc = 0f32;
            let mut count = 0usize;
            let mut total_frames = 0u64;
            let mut rate = src.sample_rate.max(1);
            while let Ok(Some(chunk)) = src.next_chunk(&mut buf) {
                if generation.load(Ordering::Acquire) != my_gen {
                    return; // superseded by a newer request
                }
                rate = chunk.rate.max(1);
                let per_bin = (rate as f64 / BINS_PER_SEC).max(1.0) as usize;
                for frame in buf.chunks_exact(chunk.channels) {
                    let m = frame.iter().fold(0f32, |m, s| m.max(s.abs()));
                    acc = acc.max(m);
                    count += 1;
                    if count >= per_bin {
                        peaks.push(acc);
                        acc = 0.0;
                        count = 0;
                    }
                }
                total_frames += (buf.len() / chunk.channels) as u64;
            }
            if count > 0 {
                peaks.push(acc);
            }
            // Normalize so quiet recordings still show shape.
            let max = peaks.iter().copied().fold(0.0f32, f32::max).max(1e-4);
            for p in &mut peaks {
                *p = (*p / max).min(1.0);
            }
            let seconds = total_frames as f64 / rate as f64;
            if generation.load(Ordering::Acquire) == my_gen {
                let _ = tx.send(Waveform { id, peaks: Arc::new(peaks), seconds });
                repaint();
            }
        });
    }
}

impl Default for WaveformLoader {
    fn default() -> Self {
        Self::new()
    }
}
