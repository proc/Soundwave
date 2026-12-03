//! The real-time audio output: a cpal stream fed from a lock-free ring buffer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

/// State shared lock-free between the UI, the decoder thread and the audio callback.
pub struct Shared {
    volume: AtomicU32,
    pub paused: AtomicBool,
    /// Total frames handed to the device since startup.
    pub consumed: AtomicU64,
    /// Total frames pushed into the ring buffer since startup.
    pub written: AtomicU64,
    /// Flush handshake: decoder bumps `flush_req`, callback drains and echoes it to `flush_ack`.
    pub flush_req: AtomicU64,
    pub flush_ack: AtomicU64,
}

impl Shared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            volume: AtomicU32::new(1f32.to_bits()),
            paused: AtomicBool::new(false),
            consumed: AtomicU64::new(0),
            written: AtomicU64::new(0),
            flush_req: AtomicU64::new(0),
            flush_ack: AtomicU64::new(0),
        })
    }
    pub fn set_volume(&self, v: f32) {
        self.volume.store(v.to_bits(), Ordering::Relaxed);
    }
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }
}

pub struct Output {
    /// Held to keep audio flowing; dropping it stops the device.
    _stream: cpal::Stream,
    pub rate: u32,
    pub channels: usize,
    pub device_name: String,
}

/// The host used for playback. On Linux this stays ALSA: the PulseAudio host is compiled in
/// only for capturing system audio (see capture.rs), and cpal would otherwise prefer it.
fn host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    if let Ok(h) = cpal::host_from_id(cpal::HostId::Alsa) {
        return h;
    }
    cpal::default_host()
}

/// Lists output device names on the playback host.
pub fn device_names() -> Vec<String> {
    let host = host();
    host.output_devices()
        .map(|devs| devs.filter_map(|d| d.description().ok().map(|d| d.name().to_string())).collect())
        .unwrap_or_default()
}

/// Opens an output device (by name, or the default) and starts streaming from `consumer`.
pub fn open(
    preferred: Option<&str>,
    shared: Arc<Shared>,
    ring_seconds: f32,
    viz: rtrb::Producer<f32>,
) -> Result<(Output, rtrb::Producer<f32>), String> {
    let host = host();
    let device = preferred
        .and_then(|name| {
            host.output_devices().ok()?.find(|d| {
                d.description().map(|desc| desc.name() == name).unwrap_or(false)
            })
        })
        .or_else(|| host.default_output_device())
        .ok_or_else(|| "no audio output device available".to_string())?;
    let device_name =
        device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Unknown".into());
    let supported =
        device.default_output_config().map_err(|e| format!("output config: {e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate;
    let channels = config.channels as usize;

    let capacity = ((rate as f32 * ring_seconds) as usize).max(4096) * channels;
    let (producer, consumer) = rtrb::RingBuffer::<f32>::new(capacity);
    let cb = Callback::new(consumer, viz, shared, channels, rate);

    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, cb),
        SampleFormat::F64 => build::<f64>(&device, config, cb),
        SampleFormat::I16 => build::<i16>(&device, config, cb),
        SampleFormat::I32 => build::<i32>(&device, config, cb),
        SampleFormat::U16 => build::<u16>(&device, config, cb),
        SampleFormat::U8 => build::<u8>(&device, config, cb),
        SampleFormat::I8 => build::<i8>(&device, config, cb),
        other => return Err(format!("unsupported device sample format {other}")),
    }?;
    stream.play().map_err(|e| format!("cannot start stream: {e}"))?;
    Ok((Output { _stream: stream, rate, channels, device_name }, producer))
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, mut cb: Callback) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| cb.render(data),
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .map_err(|e| format!("cannot open output stream: {e}"))
}

struct Callback {
    ring: rtrb::Consumer<f32>,
    viz: rtrb::Producer<f32>,
    shared: Arc<Shared>,
    channels: usize,
    epoch: u64,
    gain: f32,
    /// Max gain change per frame: a ~8 ms ramp avoids clicks on pause/volume changes.
    step: f32,
}

impl Callback {
    fn new(
        ring: rtrb::Consumer<f32>,
        viz: rtrb::Producer<f32>,
        shared: Arc<Shared>,
        channels: usize,
        rate: u32,
    ) -> Self {
        let epoch = shared.flush_req.load(Ordering::Acquire);
        shared.flush_ack.store(epoch, Ordering::Release);
        Self { ring, viz, shared, channels, epoch, gain: 0.0, step: 1.0 / (rate as f32 * 0.008) }
    }

    fn render<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T]) {
        let ch = self.channels;

        // Service a flush request (seek / stop / new track) by discarding buffered audio.
        let req = self.shared.flush_req.load(Ordering::Acquire);
        if req != self.epoch {
            let n = self.ring.slots();
            if let Ok(chunk) = self.ring.read_chunk(n) {
                chunk.commit_all();
            }
            self.shared.consumed.fetch_add((n / ch) as u64, Ordering::AcqRel);
            self.epoch = req;
            self.gain = 0.0;
            self.shared.flush_ack.store(req, Ordering::Release);
        }

        let paused = self.shared.paused.load(Ordering::Relaxed);
        let target = if paused { 0.0 } else { self.shared.volume() };
        let frames = data.len() / ch;
        let avail = if paused && self.gain <= 0.0 { 0 } else { self.ring.slots() / ch };
        let n = frames.min(avail);

        if n > 0 {
            if let Ok(chunk) = self.ring.read_chunk(n * ch) {
                let (a, b) = chunk.as_slices();
                let mut it = a.iter().chain(b.iter());
                for frame in data[..n * ch].chunks_exact_mut(ch) {
                    if self.gain < target {
                        self.gain = (self.gain + self.step).min(target);
                    } else if self.gain > target {
                        self.gain = (self.gain - self.step).max(target);
                    }
                    let mut mono = 0.0;
                    for out in frame.iter_mut() {
                        let s = *it.next().unwrap_or(&0.0);
                        mono += s;
                        *out = T::from_sample((s * self.gain).clamp(-1.0, 1.0));
                    }
                    // Visualization tap (pre-volume so the display doesn't vanish at low volume).
                    let _ = self.viz.push(mono / ch as f32);
                }
                chunk.commit_all();
            }
            self.shared.consumed.fetch_add(n as u64, Ordering::AcqRel);
        }
        for s in &mut data[n * ch..] {
            *s = T::from_sample(0.0f32);
        }
    }
}
