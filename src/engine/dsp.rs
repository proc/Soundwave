//! Signal processing: channel mapping, sample-rate conversion and a 10-band graphic equalizer.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Indexing, Resampler as _, SincInterpolationParameters,
    SincInterpolationType, WindowFunction,
};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Channel mapping

/// Converts interleaved audio from `src_ch` to `dst_ch` channels, appending to `out`.
pub fn map_channels(input: &[f32], src_ch: usize, dst_ch: usize, out: &mut Vec<f32>) {
    let frames = input.len() / src_ch;
    out.reserve(frames * dst_ch);
    if src_ch == dst_ch {
        out.extend_from_slice(input);
        return;
    }
    const M3DB: f32 = std::f32::consts::FRAC_1_SQRT_2;
    for f in input.chunks_exact(src_ch) {
        // Fold everything down to a stereo pair first (ITU-style downmix for surround).
        let (l, r) = match src_ch {
            1 => (f[0], f[0]),
            2 => (f[0], f[1]),
            3 => (f[0] + M3DB * f[2], f[1] + M3DB * f[2]),
            4 => (f[0] + M3DB * f[2], f[1] + M3DB * f[3]),
            5 => (f[0] + M3DB * (f[2] + f[3]), f[1] + M3DB * (f[2] + f[4])),
            _ => (f[0] + M3DB * (f[2] + f[4]), f[1] + M3DB * (f[2] + f[5])),
        };
        let norm = if src_ch > 2 { 1.0 / (1.0 + 2.0 * M3DB) } else { 1.0 };
        let (l, r) = (l * norm, r * norm);
        match dst_ch {
            1 => out.push((l + r) * 0.5),
            _ => {
                out.push(l);
                out.push(r);
                // Extra output channels (beyond stereo) get silence.
                out.extend(std::iter::repeat_n(0.0, dst_ch - 2));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Resampling

const CHUNK: usize = 1024;

/// Streaming high-quality sinc resampler with delay compensation, so tracks stay sample-aligned.
pub struct Resampler {
    inner: Async<f32>,
    channels: usize,
    ratio: f64,
    pending: Vec<f32>,
    scratch: Vec<f32>,
    delay_left: usize,
    in_frames: u64,
    out_frames: u64,
}

impl Resampler {
    pub fn new(from: u32, to: u32, channels: usize) -> Result<Self, String> {
        let ratio = to as f64 / from as f64;
        let params = SincInterpolationParameters::new(128, WindowFunction::Blackman2)
            .oversampling_factor(128)
            .interpolation(SincInterpolationType::Cubic);
        let inner = Async::<f32>::new_sinc(ratio, 1.0, &params, CHUNK, channels, FixedAsync::Input)
            .map_err(|e| format!("resampler: {e}"))?;
        let delay_left = inner.output_delay();
        let scratch = vec![0.0; inner.output_frames_max() * channels];
        Ok(Self {
            inner,
            channels,
            ratio,
            pending: Vec::with_capacity(CHUNK * channels * 2),
            scratch,
            delay_left,
            in_frames: 0,
            out_frames: 0,
        })
    }

    pub fn reset(&mut self) {
        self.inner.reset();
        self.pending.clear();
        self.delay_left = self.inner.output_delay();
        self.in_frames = 0;
        self.out_frames = 0;
    }

    /// Feeds interleaved input; appends any finished output to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.pending.extend_from_slice(input);
        self.in_frames += (input.len() / self.channels) as u64;
        let ch = self.channels;
        loop {
            let need = self.inner.input_frames_next();
            if self.pending.len() / ch < need {
                break;
            }
            let used = self.run(None, out);
            self.pending.drain(..used * ch);
        }
    }

    /// Flushes the remaining tail at end of stream.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let target = (self.in_frames as f64 * self.ratio).round() as u64;
        let mut guard = 0;
        while self.out_frames < target && guard < 16 {
            let partial = self.pending.len() / self.channels;
            let need = self.inner.input_frames_next();
            self.pending.resize(need.max(partial) * self.channels, 0.0);
            let used = self.run(Some(partial.min(need)), out);
            self.pending.drain(..(used * self.channels).min(self.pending.len()));
            self.pending.clear();
            guard += 1;
        }
        // Trim any overshoot from zero padding.
        if self.out_frames > target {
            let extra = ((self.out_frames - target) as usize * self.channels).min(out.len());
            out.truncate(out.len() - extra);
            self.out_frames = target;
        }
    }

    fn run(&mut self, partial: Option<usize>, out: &mut Vec<f32>) -> usize {
        let ch = self.channels;
        let in_frames = self.pending.len() / ch;
        let out_cap = self.scratch.len() / ch;
        let Ok(input) = InterleavedSlice::new(&self.pending[..in_frames * ch], ch, in_frames) else {
            return in_frames;
        };
        let Ok(mut output) = InterleavedSlice::new_mut(&mut self.scratch[..], ch, out_cap) else {
            return in_frames;
        };
        let mut idx = Indexing::new();
        idx.partial_len = partial;
        let (used, produced) =
            match self.inner.process_into_buffer(&input, &mut output, Some(&idx)) {
                Ok(r) => r,
                Err(_) => return in_frames,
            };
        let skip = self.delay_left.min(produced);
        self.delay_left -= skip;
        out.extend_from_slice(&self.scratch[skip * ch..produced * ch]);
        self.out_frames += (produced - skip) as u64;
        used
    }
}

// ---------------------------------------------------------------------------------------------
// Equalizer

pub const EQ_BANDS: [f32; 10] =
    [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const EQ_RANGE_DB: f32 = 12.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqSettings {
    pub enabled: bool,
    pub preamp_db: f32,
    pub gains_db: [f32; 10],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self { enabled: false, preamp_db: 0.0, gains_db: [0.0; 10] }
    }
}

pub const EQ_PRESETS: &[(&str, [f32; 10])] = &[
    ("Flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass Boost", [6.0, 5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.0]),
    ("Rock", [4.5, 3.5, 2.0, 0.5, -1.0, -0.5, 1.5, 3.0, 4.0, 4.5]),
    ("Pop", [-1.0, 0.5, 2.0, 3.5, 4.0, 3.0, 1.5, 0.0, -0.5, -1.0]),
    ("Electronic", [5.0, 4.0, 1.5, 0.0, -1.5, 1.0, 0.5, 1.5, 4.0, 5.0]),
    ("Classical", [3.5, 2.5, 1.5, 1.0, -1.0, -1.0, 0.0, 1.5, 2.5, 3.5]),
    ("Loudness", [5.0, 3.5, 0.0, 0.0, -1.5, 0.0, -0.5, -3.0, 4.0, 2.0]),
];

#[derive(Clone, Copy, Default)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[derive(Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

/// RBJ cookbook peaking / shelving filter coefficients.
fn design(kind: usize, freq: f32, gain_db: f32, rate: u32) -> Option<Coeffs> {
    let fs = rate as f32;
    if gain_db.abs() < 0.01 || freq >= fs * 0.45 {
        return None;
    }
    let a = 10f32.powf(gain_db / 40.0);
    let w0 = 2.0 * std::f32::consts::PI * freq / fs;
    let (sin, cos) = w0.sin_cos();
    let q = 1.1;
    let alpha = sin / (2.0 * q);
    let (b0, b1, b2, a0, a1, a2) = match kind {
        // Low shelf
        0 => {
            let sq = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) - (a - 1.0) * cos + sq),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - sq),
                (a + 1.0) + (a - 1.0) * cos + sq,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - sq,
            )
        }
        // High shelf
        2 => {
            let sq = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) + (a - 1.0) * cos + sq),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - sq),
                (a + 1.0) - (a - 1.0) * cos + sq,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - sq,
            )
        }
        // Peaking
        _ => (
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        ),
    };
    Some(Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 })
}

pub struct Equalizer {
    rate: u32,
    channels: usize,
    preamp: f32,
    active: bool,
    filters: Vec<Coeffs>,
    /// One state per (channel, filter).
    states: Vec<State>,
}

impl Equalizer {
    pub fn new(settings: &EqSettings, rate: u32, channels: usize) -> Self {
        let mut eq = Self {
            rate,
            channels,
            preamp: 1.0,
            active: false,
            filters: Vec::new(),
            states: Vec::new(),
        };
        eq.configure(settings);
        eq
    }

    pub fn configure(&mut self, s: &EqSettings) {
        self.filters.clear();
        if s.enabled {
            for (i, (&f, &g)) in EQ_BANDS.iter().zip(&s.gains_db).enumerate() {
                let kind = match i {
                    0 => 0,
                    9 => 2,
                    _ => 1,
                };
                if let Some(c) = design(kind, f, g, self.rate) {
                    self.filters.push(c);
                }
            }
        }
        self.preamp = if s.enabled { 10f32.powf(s.preamp_db / 20.0) } else { 1.0 };
        self.active = s.enabled && (!self.filters.is_empty() || s.preamp_db.abs() > 0.01);
        self.states = vec![State::default(); self.filters.len() * self.channels];
    }

    pub fn reset(&mut self) {
        self.states.iter_mut().for_each(|s| *s = State::default());
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        if !self.active {
            return;
        }
        let nf = self.filters.len();
        for frame in buf.chunks_exact_mut(self.channels) {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * self.preamp;
                let states = &mut self.states[ch * nf..(ch + 1) * nf];
                for (c, st) in self.filters.iter().zip(states.iter_mut()) {
                    // Transposed direct form II.
                    let y = c.b0 * x + st.z1;
                    st.z1 = c.b1 * x - c.a1 * y + st.z2;
                    st.z2 = c.b2 * x - c.a2 * y;
                    x = y;
                }
                *sample = x;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_to_stereo_duplicates() {
        let mut out = Vec::new();
        map_channels(&[0.5, -0.25], 1, 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5, -0.25, -0.25]);
    }

    #[test]
    fn resampler_preserves_length() {
        let mut r = Resampler::new(44_100, 48_000, 2).unwrap();
        let input = vec![0.1f32; 44_100 * 2];
        let mut out = Vec::new();
        for chunk in input.chunks(2 * 1000) {
            r.process(chunk, &mut out);
        }
        r.finish(&mut out);
        assert_eq!(out.len() / 2, 48_000);
    }

    #[test]
    fn flat_eq_is_bypass() {
        let mut eq = Equalizer::new(
            &EqSettings { enabled: true, ..Default::default() },
            48_000,
            2,
        );
        let mut buf = vec![0.3, -0.3, 0.1, 0.2];
        eq.process(&mut buf);
        assert_eq!(buf, vec![0.3, -0.3, 0.1, 0.2]);
    }
}
