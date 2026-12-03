//! Real-time spectrum analyzer and oscilloscope fed from the audio callback's tap.

use std::sync::Arc;

use egui::{Color32, CornerRadius, Mesh, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use super::theme;

const FFT_SIZE: usize = 4096;
const HISTORY: usize = FFT_SIZE * 2;
const BANDS: usize = 72;
const MIN_HZ: f32 = 28.0;
const MAX_HZ: f32 = 18_000.0;
const FLOOR_DB: f32 = -72.0;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VizMode {
    #[default]
    Spectrum,
    Scope,
    Both,
    Off,
}

impl VizMode {
    pub const ALL: [VizMode; 4] = [VizMode::Spectrum, VizMode::Scope, VizMode::Both, VizMode::Off];
    pub fn label(self) -> &'static str {
        match self {
            Self::Spectrum => "Spectrum",
            Self::Scope => "Oscilloscope",
            Self::Both => "Spectrum + Scope",
            Self::Off => "Off",
        }
    }
}

pub struct Visualizer {
    history: Vec<f32>,
    write: usize,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    scratch: Vec<Complex32>,
    fft_scratch: Vec<Complex32>,
    bands: [f32; BANDS],
    peaks: [f32; BANDS],
    peak_vel: [f32; BANDS],
    level: f32,
    pub rate: u32,
}

impl Visualizer {
    pub fn new(rate: u32) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                // Blackman-Harris: low leakage keeps bass bands crisp.
                let x = i as f32 / (FFT_SIZE - 1) as f32 * std::f32::consts::TAU;
                0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()
            })
            .collect();
        let fft_scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        Self {
            history: vec![0.0; HISTORY],
            write: 0,
            fft,
            window,
            scratch: vec![Complex32::default(); FFT_SIZE],
            fft_scratch,
            bands: [0.0; BANDS],
            peaks: [0.0; BANDS],
            peak_vel: [0.0; BANDS],
            level: 0.0,
            rate,
        }
    }

    /// Pulls new samples from the audio tap. Returns how many arrived.
    pub fn ingest(&mut self, rx: &mut rtrb::Consumer<f32>) -> usize {
        let n = rx.slots();
        if let Ok(chunk) = rx.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            for &s in a.iter().chain(b) {
                self.history[self.write] = s;
                self.write = (self.write + 1) % HISTORY;
            }
            chunk.commit_all();
        }
        n
    }

    fn recent(&self, n: usize) -> impl Iterator<Item = f32> + '_ {
        let start = (self.write + HISTORY - n) % HISTORY;
        (0..n).map(move |i| self.history[(start + i) % HISTORY])
    }

    /// Runs the FFT and updates smoothed band levels. `dt` is the frame time in seconds.
    pub fn analyze(&mut self, dt: f32) {
        let start = (self.write + HISTORY - FFT_SIZE) % HISTORY;
        for i in 0..FFT_SIZE {
            let s = self.history[(start + i) % HISTORY];
            self.scratch[i] = Complex32::new(s * self.window[i], 0.0);
        }
        let rms = (self.recent(2048).map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        self.level = self.level.max(rms) * (1.0 - dt * 4.0).max(0.0) + rms * (dt * 4.0).min(1.0);

        self.fft.process_with_scratch(&mut self.scratch, &mut self.fft_scratch);
        let bin_hz = self.rate as f32 / FFT_SIZE as f32;
        let norm = 2.0 / (FFT_SIZE as f32 * 0.36);
        let mags: Vec<f32> = self.scratch[..FFT_SIZE / 2].iter().map(|c| c.norm() * norm).collect();

        let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / BANDS as f32);
        let attack = (dt * 30.0).min(1.0);
        let release = (dt * 5.0).min(1.0);
        for b in 0..BANDS {
            let lo = MIN_HZ * ratio.powi(b as i32);
            let hi = lo * ratio;
            let center = (lo * hi).sqrt();
            let (i0, i1) = ((lo / bin_hz) as usize, ((hi / bin_hz).ceil() as usize).max((lo / bin_hz) as usize + 1));
            let mag = if i1 - i0 <= 1 {
                // Narrow low band: interpolate between bins.
                let f = center / bin_hz;
                let i = f.floor() as usize;
                let t = f - i as f32;
                mags.get(i).copied().unwrap_or(0.0) * (1.0 - t) + mags.get(i + 1).copied().unwrap_or(0.0) * t
            } else {
                mags[i0.min(mags.len() - 1)..i1.min(mags.len())].iter().copied().fold(0.0, f32::max)
            };
            // Tilt +3 dB/oct so pink-ish music reads flat, then map dB to 0..1.
            let tilt = 3.0 * (center / 1000.0).log2();
            let db = 20.0 * mag.max(1e-9).log10() + tilt;
            let v = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
            let k = if v > self.bands[b] { attack } else { release };
            self.bands[b] += (v - self.bands[b]) * k;

            if self.bands[b] >= self.peaks[b] {
                self.peaks[b] = self.bands[b];
                self.peak_vel[b] = 0.0;
            } else {
                self.peak_vel[b] += dt * 1.6;
                self.peaks[b] = (self.peaks[b] - self.peak_vel[b] * dt).max(self.bands[b]);
            }
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn is_silent(&self) -> bool {
        self.bands.iter().all(|b| *b < 0.002) && self.peaks.iter().all(|p| *p < 0.002)
    }

    pub fn draw_spectrum(&self, ui: &Ui, rect: Rect) {
        let p = ui.painter_at(rect);
        let gap = 2.0;
        let bar_w = ((rect.width() + gap) / BANDS as f32 - gap).max(1.0);
        let base = rect.bottom() - rect.height() * 0.22; // leave room for reflection
        let max_h = base - rect.top() - 4.0;
        let mut mesh = Mesh::default();
        let mut refl = Mesh::default();
        for (i, (&v, &pk)) in self.bands.iter().zip(&self.peaks).enumerate() {
            let x = rect.left() + i as f32 * (bar_w + gap);
            let h = (v * max_h).max(2.0);
            let t = i as f32 / (BANDS - 1) as f32;
            let top_col = theme::gradient(t);
            let bot_col = theme::lerp(top_col, theme::BG, 0.55);
            gradient_rect(&mut mesh, Rect::from_min_max(pos2(x, base - h), pos2(x + bar_w, base)), top_col, bot_col);
            let rh = h * 0.35;
            gradient_rect(
                &mut refl,
                Rect::from_min_max(pos2(x, base + 3.0), pos2(x + bar_w, base + 3.0 + rh)),
                top_col.gamma_multiply(0.22),
                Color32::TRANSPARENT,
            );
            let py = base - (pk * max_h).max(2.0) - 3.0;
            p.rect_filled(
                Rect::from_min_size(pos2(x, py - 2.0), vec2(bar_w, 2.0)),
                CornerRadius::same(1),
                Color32::WHITE.gamma_multiply(0.75),
            );
        }
        p.add(Shape::mesh(mesh));
        p.add(Shape::mesh(refl));
    }

    pub fn draw_scope(&self, ui: &Ui, rect: Rect) {
        let p = ui.painter_at(rect);
        let n = 1024usize;
        let samples: Vec<f32> = self.recent(n + 512).collect();
        // Trigger on a rising zero crossing for a stable picture.
        let start = (1..512)
            .find(|&i| samples[i - 1] <= 0.0 && samples[i] > 0.0)
            .unwrap_or(0);
        let mid = rect.center().y;
        let amp = rect.height() * 0.45;
        let pts: Vec<Pos2> = (0..n)
            .step_by(2)
            .map(|i| {
                let x = rect.left() + rect.width() * i as f32 / n as f32;
                pos2(x, mid - samples[start + i].clamp(-1.0, 1.0) * amp)
            })
            .collect();
        p.line_segment([pos2(rect.left(), mid), pos2(rect.right(), mid)], Stroke::new(1.0, theme::BORDER));
        p.add(Shape::line(pts.clone(), Stroke::new(5.0, theme::ACCENT2.gamma_multiply(0.18))));
        p.add(Shape::line(pts, Stroke::new(1.6, theme::ACCENT)));
    }
}

fn gradient_rect(mesh: &mut Mesh, r: Rect, top: Color32, bottom: Color32) {
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}
