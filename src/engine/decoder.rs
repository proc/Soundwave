//! The decoder thread: reads files, converts them to the device format and fills the ring buffer.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use parking_lot::Mutex;

use super::dsp::{EqSettings, Equalizer, Resampler, map_channels};
use super::output::Shared;
use super::source::Source;
use super::{Command, Event, TrackInfo};
use crate::playlist::Playlist;

struct Sink {
    producer: rtrb::Producer<f32>,
    rate: u32,
    channels: usize,
}

struct Current {
    id: u64,
    source: Source,
    src_rate: u32,
    src_channels: usize,
    resampler: Option<Resampler>,
}

pub struct Decoder {
    rx: Receiver<Command>,
    tx: Sender<Event>,
    shared: Arc<Shared>,
    playlist: Arc<Mutex<Playlist>>,
    repaint: Box<dyn Fn() + Send>,
    sink: Sink,
    eq_settings: EqSettings,
    eq: Equalizer,
    current: Option<Current>,
    /// Processed samples waiting for room in the ring buffer.
    pending: Vec<f32>,
    pending_pos: usize,
    decoded: Vec<f32>,
    mapped: Vec<f32>,
    written_samples: u64,
    seq: u64,
}

impl Decoder {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        rx: Receiver<Command>,
        tx: Sender<Event>,
        shared: Arc<Shared>,
        playlist: Arc<Mutex<Playlist>>,
        repaint: Box<dyn Fn() + Send>,
        producer: rtrb::Producer<f32>,
        rate: u32,
        channels: usize,
        eq_settings: EqSettings,
    ) -> std::thread::JoinHandle<()> {
        std::thread::Builder::new()
            .name("soundwave-decoder".into())
            .spawn(move || {
                let eq = Equalizer::new(&eq_settings, rate, channels);
                let mut d = Decoder {
                    rx,
                    tx,
                    written_samples: shared.written.load(Ordering::Acquire) * channels as u64,
                    shared,
                    playlist,
                    repaint,
                    sink: Sink { producer, rate, channels },
                    eq_settings,
                    eq,
                    current: None,
                    pending: Vec::with_capacity(16_384),
                    pending_pos: 0,
                    decoded: Vec::with_capacity(16_384),
                    mapped: Vec::with_capacity(16_384),
                    seq: 0,
                };
                d.run();
            })
            .expect("spawn decoder thread")
    }

    fn run(&mut self) {
        loop {
            // Wait for a command when idle or when the ring buffer is full; otherwise just poll.
            let cmd = if self.current.is_none() && self.pending_pos >= self.pending.len() {
                match self.rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            } else if self.sink.producer.slots() < self.sink.channels * 512 {
                match self.rx.recv_timeout(Duration::from_millis(8)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                self.rx.try_recv().ok()
            };

            if let Some(cmd) = cmd {
                if !self.handle(cmd) {
                    return;
                }
                continue;
            }

            self.drain_pending();
            if self.pending_pos < self.pending.len() {
                continue; // ring buffer still full
            }
            self.fill();
        }
    }

    fn handle(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Play { id, path, start, seq } => {
                self.seq = seq;
                self.flush();
                self.start_track(id, path, start, true);
            }
            Command::Seek { id, secs, seq } => {
                self.seq = seq;
                // The decoder may already be pre-buffering the next track; if so, reopen.
                if self.current.as_ref().map(|c| c.id) != Some(id) {
                    let path = self.playlist.lock().get(id).map(|t| t.path.clone());
                    if let Some(path) = path {
                        self.flush();
                        self.start_track(id, path, secs, true);
                    }
                } else if let Some(cur) = self.current.as_mut() {
                    let id = cur.id;
                    match cur.source.seek(secs) {
                        Ok(()) => {
                            if let Some(r) = cur.resampler.as_mut() {
                                r.reset();
                            }
                            self.flush();
                            self.eq.reset();
                            self.send(Event::Segment {
                                id,
                                start_frame: self.written_frames(),
                                start_secs: secs,
                                info: None,
                                seq: self.seq,
                            });
                        }
                        Err(e) => self.send(Event::Error { id, message: e }),
                    }
                }
            }
            Command::Stop => {
                self.flush();
                self.current = None;
            }
            Command::SetEq(s) => {
                self.eq_settings = s;
                self.eq.configure(&self.eq_settings);
            }
            Command::SetOutput { producer, rate, channels } => {
                self.current = None;
                self.pending.clear();
                self.pending_pos = 0;
                self.sink = Sink { producer, rate, channels };
                let written = self.shared.written.load(Ordering::Acquire);
                self.written_samples = written * channels as u64;
                // The new ring starts empty, so nothing is in flight.
                self.shared.consumed.store(written, Ordering::Release);
                self.eq = Equalizer::new(&self.eq_settings, rate, channels);
            }
            Command::Shutdown => return false,
        }
        true
    }

    /// Opens a track; on failure tries the following ones so a bad file doesn't stop the queue.
    fn start_track(&mut self, mut id: u64, mut path: PathBuf, start: f64, explicit: bool) {
        let max_attempts = self.playlist.lock().tracks.len().max(1);
        for attempt in 0..max_attempts {
            match self.open(id, &path, if attempt == 0 { start } else { 0.0 }) {
                Ok(()) => return,
                Err(message) => {
                    if let Some(t) = self.playlist.lock().get_mut(id) {
                        t.failed = true;
                    }
                    self.send(Event::Error { id, message });
                    let next = {
                        let mut pl = self.playlist.lock();
                        pl.next_after(id, !explicit || attempt > 0)
                            .filter(|n| *n != id)
                            .and_then(|n| pl.get(n).map(|t| (n, t.path.clone())))
                    };
                    match next {
                        Some((n, p)) => {
                            id = n;
                            path = p;
                        }
                        None => break,
                    }
                }
            }
        }
        self.current = None;
        self.send(Event::Ended { at_frame: self.written_frames(), seq: self.seq });
    }

    fn open(&mut self, id: u64, path: &std::path::Path, start: f64) -> Result<(), String> {
        let mut source = Source::open(path)?;
        if start > 0.0 {
            // A failed seek is not fatal; we just play from the beginning.
            let _ = source.seek(start);
        }
        let info = TrackInfo {
            duration: source.duration,
            sample_rate: source.sample_rate,
            channels: source.channels,
            codec: source.codec.clone(),
        };
        let (src_rate, src_channels) = (source.sample_rate, source.channels);
        self.current = Some(Current { id, source, src_rate, src_channels, resampler: None });
        self.send(Event::Segment {
            id,
            start_frame: self.written_frames() + (self.pending_len() / self.sink.channels) as u64,
            start_secs: start,
            info: Some(info),
            seq: self.seq,
        });
        Ok(())
    }

    /// Decodes one packet and stages it for the ring buffer. Handles end-of-track chaining.
    fn fill(&mut self) {
        let Some(cur) = self.current.as_mut() else { return };
        let out_ch = self.sink.channels;
        let out_rate = self.sink.rate;
        self.pending.clear();
        self.pending_pos = 0;

        match cur.source.next_chunk(&mut self.decoded) {
            Ok(Some(chunk)) => {
                // Reconfigure on format change (or first packet).
                if chunk.rate != cur.src_rate
                    || chunk.channels != cur.src_channels
                    || (cur.resampler.is_none() && chunk.rate != out_rate)
                {
                    cur.src_rate = chunk.rate;
                    cur.src_channels = chunk.channels;
                    cur.resampler = if chunk.rate != out_rate {
                        Resampler::new(chunk.rate, out_rate, out_ch).ok()
                    } else {
                        None
                    };
                }
                self.mapped.clear();
                map_channels(&self.decoded, chunk.channels, out_ch, &mut self.mapped);
                match cur.resampler.as_mut() {
                    Some(r) => r.process(&self.mapped, &mut self.pending),
                    None => self.pending.extend_from_slice(&self.mapped),
                }
            }
            Ok(None) => self.end_of_track(),
            Err(message) => {
                let id = cur.id;
                self.send(Event::Error { id, message });
                self.end_of_track();
            }
        }
        self.eq.process(&mut self.pending);
        self.drain_pending();
    }

    fn end_of_track(&mut self) {
        let Some(mut cur) = self.current.take() else { return };
        if let Some(r) = cur.resampler.as_mut() {
            r.finish(&mut self.pending);
        }
        let next = {
            let mut pl = self.playlist.lock();
            pl.next_after(cur.id, true).and_then(|n| pl.get(n).map(|t| (n, t.path.clone())))
        };
        match next {
            // No flush: the next track's audio is appended right after this one (gapless).
            Some((id, path)) => self.start_track(id, path, 0.0, false),
            None => {
                let at = self.written_frames() + (self.pending.len() / self.sink.channels) as u64;
                self.send(Event::Ended { at_frame: at, seq: self.seq });
            }
        }
    }

    fn pending_len(&self) -> usize {
        self.pending.len() - self.pending_pos
    }

    fn drain_pending(&mut self) {
        let ch = self.sink.channels;
        let free = self.sink.producer.slots() / ch * ch;
        let n = self.pending_len().min(free) / ch * ch;
        if n == 0 {
            return;
        }
        if let Ok(chunk) = self.sink.producer.write_chunk_uninit(n) {
            chunk.fill_from_iter(self.pending[self.pending_pos..self.pending_pos + n].iter().copied());
        }
        self.pending_pos += n;
        self.written_samples += n as u64;
        self.shared.written.store(self.written_samples / ch as u64, Ordering::Release);
    }

    fn written_frames(&self) -> u64 {
        self.written_samples / self.sink.channels as u64
    }

    /// Discards everything buffered, waiting for the audio callback to acknowledge.
    fn flush(&mut self) {
        self.pending.clear();
        self.pending_pos = 0;
        let req = self.shared.flush_req.fetch_add(1, Ordering::AcqRel) + 1;
        let deadline = Instant::now() + Duration::from_millis(250);
        while self.shared.flush_ack.load(Ordering::Acquire) < req && Instant::now() < deadline {
            std::thread::sleep(Duration::from_micros(500));
        }
        // If the device stalled, resynchronize the counters ourselves.
        let consumed = self.shared.consumed.load(Ordering::Acquire);
        if consumed != self.written_frames() {
            self.shared.consumed.store(self.written_frames(), Ordering::Release);
        }
    }

    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        (self.repaint)();
    }
}
