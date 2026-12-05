//! Real-time visualizations fed from the audio callback's (mono) tap.
//!
//! Every mode draws from the same analysis: smoothed log-spaced band levels with falling peaks,
//! the raw sample history, a scrolling history of band frames (spectrogram and ridgeline), a
//! simple kick detector (`beat`, a 0–1 pulse) and a particle system.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
use std::sync::Arc;

use egui::{Color32, ColorImage, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2, pos2, vec2};
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use super::theme;

mod brain;
mod masterpieces;
mod matrix;
mod scenes;
mod spectacle;

const FFT_SIZE: usize = 4096;
const HISTORY: usize = FFT_SIZE * 2;
const BANDS: usize = 72;
const MIN_HZ: f32 = 28.0;
const MAX_HZ: f32 = 18_000.0;
const FLOOR_DB: f32 = -72.0;
/// Band frames kept for the spectrogram / ridgeline, and how many are recorded per second.
const ROWS: usize = 240;
const ROW_RATE: f32 = 50.0;
const MAX_PARTICLES: usize = 1800;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VizCategory {
    Classic,
    Cosmic,
    Energy,
    Organic,
}

impl VizCategory {
    pub const ALL: [VizCategory; 4] = [
        VizCategory::Classic,
        VizCategory::Cosmic,
        VizCategory::Energy,
        VizCategory::Organic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Cosmic => "Cosmic",
            Self::Energy => "Light & Energy",
            Self::Organic => "Organic & Geometric",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Debug)]
pub enum VizMode {
    #[default]
    Spectrum,
    Scope,
    Both,
    Off,
    Mirror,
    Halo,
    Spectrogram,
    Ridgeline,
    Attractor,
    Nebula,
    Galaxy,
    Hyperspace,
    Fireworks,
    Aurora,
    Synthwave,
    Plasma,
    BlackHole,
    Lightning,
    Kaleidoscope,
    Tesseract,
    FlowField,
    Jellyfish,
    Julia,
    Chronosphere,
    Ferrofluid,
    LaserShow,
    Supernova,
    CosmicCat,
    Brain,
    Matrix,
}

impl VizMode {
    /// Menu and cycling order.
    pub const ALL: [VizMode; 30] = [
        VizMode::Spectrum,
        VizMode::Mirror,
        VizMode::Halo,
        VizMode::Spectrogram,
        VizMode::Ridgeline,
        VizMode::Scope,
        VizMode::Attractor,
        VizMode::Nebula,
        VizMode::Galaxy,
        VizMode::Hyperspace,
        VizMode::Fireworks,
        VizMode::Aurora,
        VizMode::Synthwave,
        VizMode::Plasma,
        VizMode::BlackHole,
        VizMode::Lightning,
        VizMode::Kaleidoscope,
        VizMode::Tesseract,
        VizMode::FlowField,
        VizMode::Jellyfish,
        VizMode::Julia,
        VizMode::Chronosphere,
        VizMode::Ferrofluid,
        VizMode::LaserShow,
        VizMode::Supernova,
        VizMode::CosmicCat,
        VizMode::Brain,
        VizMode::Matrix,
        VizMode::Both,
        VizMode::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Spectrum => "Spectrum",
            Self::Mirror => "Mirror",
            Self::Halo => "Halo",
            Self::Spectrogram => "Spectrogram",
            Self::Ridgeline => "Ridgeline",
            Self::Scope => "Oscilloscope",
            Self::Attractor => "Attractor",
            Self::Nebula => "Nebula",
            Self::Galaxy => "Galaxy",
            Self::Hyperspace => "Hyperspace",
            Self::Fireworks => "Fireworks",
            Self::Aurora => "Aurora",
            Self::Synthwave => "Synthwave",
            Self::Plasma => "Plasma",
            Self::BlackHole => "Black Hole",
            Self::Lightning => "Lightning",
            Self::Kaleidoscope => "Kaleidoscope",
            Self::Tesseract => "Tesseract",
            Self::FlowField => "Flow Field",
            Self::Jellyfish => "Jellyfish",
            Self::Julia => "Julia Fractal",
            Self::Chronosphere => "Chronosphere",
            Self::Ferrofluid => "Ferrofluid",
            Self::LaserShow => "Laser Show",
            Self::Supernova => "Supernova",
            Self::CosmicCat => "Cosmic Cat",
            Self::Brain => "Brain",
            Self::Matrix => "The Matrix",
            Self::Both => "Spectrum + Scope",
            Self::Off => "Off",
        }
    }

    /// In full screen, fills the whole screen behind the artwork instead of a band along the
    /// bottom.
    pub fn is_backdrop(self) -> bool {
        matches!(
            self,
            Self::Halo
                | Self::Spectrogram
                | Self::Ridgeline
                | Self::Attractor
                | Self::Nebula
                | Self::Galaxy
                | Self::Hyperspace
                | Self::Fireworks
                | Self::Aurora
                | Self::Synthwave
                | Self::Plasma
                | Self::BlackHole
                | Self::Lightning
                | Self::Kaleidoscope
                | Self::Tesseract
                | Self::FlowField
                | Self::Jellyfish
                | Self::Julia
                | Self::Chronosphere
                | Self::Ferrofluid
                | Self::LaserShow
                | Self::Supernova
                | Self::CosmicCat
                | Self::Brain
                | Self::Matrix
        )
    }

    pub fn category(self) -> VizCategory {
        match self {
            Self::Spectrum
            | Self::Mirror
            | Self::Halo
            | Self::Spectrogram
            | Self::Ridgeline
            | Self::Scope
            | Self::Attractor
            | Self::Both
            | Self::Off => VizCategory::Classic,
            Self::Nebula
            | Self::Galaxy
            | Self::Hyperspace
            | Self::BlackHole
            | Self::Supernova
            | Self::Chronosphere
            | Self::CosmicCat => VizCategory::Cosmic,
            Self::Fireworks
            | Self::Aurora
            | Self::Synthwave
            | Self::Plasma
            | Self::Lightning
            | Self::LaserShow
            | Self::Matrix => VizCategory::Energy,
            Self::Kaleidoscope
            | Self::Tesseract
            | Self::FlowField
            | Self::Jellyfish
            | Self::Julia
            | Self::Ferrofluid
            | Self::Brain => VizCategory::Organic,
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

struct Particle {
    /// Position relative to the center, in units of half the larger screen dimension.
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max_life: f32,
    size: f32,
    color: Color32,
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

    /// Ring of past band frames; `rows_head` is the next slot to write (so the oldest).
    rows: Vec<[f32; BANDS]>,
    rows_head: usize,
    row_acc: f32,
    spectro_dirty: bool,
    spectro_tex: Option<TextureHandle>,

    bass_avg: f32,
    beat: f32,
    beat_cool: f32,
    time: f32,
    /// Smoothed peak amplitude, so the attractor fills its area at any volume.
    gain: f32,
    particles: Vec<Particle>,
    rng: u64,
    /// Band frames recorded so far (the synthwave landscape scrolls by it).
    row_count: u64,
    scenes: scenes::Scenes,
    spectacle: spectacle::Spectacle,
    masterpieces: masterpieces::Masterpieces,
    brain: brain::Brain,
    matrix: matrix::Matrix,
}

impl Visualizer {
    pub fn new(rate: u32) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                // Blackman-Harris: low leakage keeps bass bands crisp.
                let x = i as f32 / (FFT_SIZE - 1) as f32 * TAU;
                0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()
            })
            .collect();
        let fft_scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        let mut v = Self {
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
            rows: vec![[0.0; BANDS]; ROWS],
            rows_head: 0,
            row_acc: 0.0,
            spectro_dirty: true,
            spectro_tex: None,
            bass_avg: 0.0,
            beat: 0.0,
            beat_cool: 0.0,
            time: 0.0,
            gain: 0.1,
            particles: Vec::with_capacity(MAX_PARTICLES),
            rng: 0x9E37_79B9_7F4A_7C15,
            row_count: 0,
            scenes: scenes::Scenes::new(),
            spectacle: spectacle::Spectacle::new(),
            masterpieces: masterpieces::Masterpieces::new(),
            brain: brain::Brain::new(),
            matrix: matrix::Matrix::new(),
        };
        v.seed_scenes();
        v.seed_spectacle();
        v.seed_masterpieces();
        v.seed_matrix();
        v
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

    fn rand(&mut self) -> f32 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Runs the FFT and updates smoothed band levels. `dt` is the frame time in seconds.
    pub fn analyze(&mut self, dt: f32) {
        let start = (self.write + HISTORY - FFT_SIZE) % HISTORY;
        for i in 0..FFT_SIZE {
            let s = self.history[(start + i) % HISTORY];
            self.scratch[i] = Complex32::new(s * self.window[i], 0.0);
        }
        let (sum_sq, peak) = self.recent(2048).fold((0.0f32, 0.0f32), |(s, p), x| (s + x * x, p.max(x.abs())));
        let rms = (sum_sq / 2048.0).sqrt();
        self.level = self.level.max(rms) * (1.0 - dt * 4.0).max(0.0) + rms * (dt * 4.0).min(1.0);
        let k = if peak > self.gain { (dt * 12.0).min(1.0) } else { (dt * 0.8).min(1.0) };
        self.gain += (peak.max(0.02) - self.gain) * k;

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

        self.time += dt;

        // Kick detector: the low bands jumping clearly above their recent average.
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        self.bass_avg += (bass - self.bass_avg) * (dt * 2.0).min(1.0);
        self.beat_cool -= dt;
        self.beat = (self.beat - dt * 3.0).max(0.0);
        let kicked = bass > 0.35 && bass - self.bass_avg > 0.05 && self.beat_cool <= 0.0;
        if kicked {
            self.beat = 1.0;
            self.beat_cool = 0.22;
        }

        // Band history at a fixed rate, independent of the frame rate.
        self.row_acc += dt;
        let mut pushed = 0;
        while self.row_acc >= 1.0 / ROW_RATE {
            self.row_acc -= 1.0 / ROW_RATE;
            self.rows[self.rows_head] = self.bands;
            self.rows_head = (self.rows_head + 1) % ROWS;
            self.spectro_dirty = true;
            self.row_count += 1;
            pushed += 1;
            if pushed >= 4 {
                self.row_acc = 0.0;
            }
        }

        self.step_particles(dt, kicked);
        self.step_scenes(dt, kicked);
        self.step_spectacle(dt, kicked);
        self.step_masterpieces(dt, kicked);
        self.brain.step(dt, kicked, &self.bands, &self.rows, self.rows_head, self.level, self.beat);
        self.step_matrix(dt, kicked);
    }

    fn step_particles(&mut self, dt: f32, kicked: bool) {
        let boost = 1.0 + self.beat * 2.5;
        let drag = 1.0 + dt * 0.7;
        for p in &mut self.particles {
            p.pos += p.vel * dt * boost;
            p.vel *= drag; // speeds up as it flies outward, like a warp field
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0 && p.pos.length() < 1.6);

        let wanted = self.level * 1400.0 * dt + if kicked { 140.0 } else { 0.0 };
        let mut emit = wanted as usize + usize::from(self.rand() < wanted.fract());
        let mut tries = emit * 4;
        while emit > 0 && tries > 0 && self.particles.len() < MAX_PARTICLES {
            tries -= 1;
            let b = ((self.rand() * BANDS as f32) as usize).min(BANDS - 1);
            let energy = self.bands[b];
            // Rejection sampling: louder bands spawn more particles.
            if energy < self.rand() * 0.6 {
                continue;
            }
            emit -= 1;
            let angle = self.rand() * TAU;
            let dir = vec2(angle.cos(), angle.sin());
            let speed = 0.06 + energy * 0.28 + self.rand() * 0.05;
            let life = 1.4 + self.rand() * 1.6;
            let start = 0.02 + self.rand() * 0.06;
            let size = 0.8 + energy * 2.2 + self.rand();
            self.particles.push(Particle {
                pos: dir * start,
                vel: dir * speed,
                life,
                max_life: life,
                size,
                color: theme::gradient(b as f32 / (BANDS - 1) as f32),
            });
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// A 0–1 pulse that jumps on each detected kick and decays over ~⅓ s.
    pub fn beat(&self) -> f32 {
        self.beat
    }

    pub fn is_silent(&self) -> bool {
        self.bands.iter().all(|b| *b < 0.002)
            && self.peaks.iter().all(|p| *p < 0.002)
            && self.particles.is_empty()
            && self.scenes.is_idle()
            && self.spectacle.is_idle()
            && self.masterpieces.is_idle()
            && self.brain.is_idle()
            && self.matrix.is_idle()
    }

    /// Center and inner radius of the [`VizMode::Halo`] ring drawn in `rect`.
    pub fn halo_geometry(&self, rect: Rect) -> (Pos2, f32) {
        let m = rect.width().min(rect.height());
        (rect.center(), m * 0.2 * (1.0 + self.beat * 0.05))
    }

    /// Draws `mode` into `rect`.
    pub fn draw(&mut self, mode: VizMode, painter: &Painter, rect: Rect) {
        let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        match mode {
            VizMode::Spectrum => self.draw_spectrum(&p, rect),
            VizMode::Mirror => self.draw_mirror(&p, rect),
            VizMode::Halo => self.draw_halo(&p, rect),
            VizMode::Spectrogram => self.draw_spectrogram(&p, rect),
            VizMode::Ridgeline => self.draw_ridgeline(&p, rect),
            VizMode::Scope => self.draw_scope(&p, rect),
            VizMode::Attractor => self.draw_attractor(&p, rect),
            VizMode::Nebula => self.draw_nebula(&p, rect),
            VizMode::Galaxy => self.draw_galaxy(&p, rect),
            VizMode::Hyperspace => self.draw_hyperspace(&p, rect),
            VizMode::Fireworks => self.draw_fireworks(&p, rect),
            VizMode::Aurora => self.draw_aurora(&p, rect),
            VizMode::Synthwave => self.draw_synthwave(&p, rect),
            VizMode::Plasma => self.draw_plasma(&p, rect),
            VizMode::BlackHole => self.draw_black_hole(&p, rect),
            VizMode::Lightning => self.draw_lightning(&p, rect),
            VizMode::Kaleidoscope => self.draw_kaleidoscope(&p, rect),
            VizMode::Tesseract => self.draw_tesseract(&p, rect),
            VizMode::FlowField => self.draw_flow_field(&p, rect),
            VizMode::Jellyfish => self.draw_jellyfish(&p, rect),
            VizMode::Julia => self.draw_julia(&p, rect),
            VizMode::Chronosphere => self.draw_chronosphere(&p, rect),
            VizMode::Ferrofluid => self.draw_ferrofluid(&p, rect),
            VizMode::LaserShow => self.draw_laser_show(&p, rect),
            VizMode::Supernova => self.draw_supernova(&p, rect),
            VizMode::CosmicCat => self.draw_cosmic_cat(&p, rect),
            VizMode::Brain => self.brain.draw(&p, rect, &self.bands, self.beat, self.level),
            VizMode::Matrix => self.draw_matrix(&p, rect),
            VizMode::Both => {
                let split = rect.top() + rect.height() * 0.62;
                self.draw_spectrum(&p, Rect::from_min_max(rect.min, pos2(rect.right(), split)));
                self.draw_scope(&p, Rect::from_min_max(pos2(rect.left(), split + 6.0), rect.max));
            }
            VizMode::Off => {}
        }
    }

    fn draw_spectrum(&self, p: &Painter, rect: Rect) {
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

    /// Bars growing up and down from a center line, bass in the middle, treble at both edges.
    fn draw_mirror(&self, p: &Painter, rect: Rect) {
        let n = BANDS * 2;
        let gap = 2.0;
        let bar_w = ((rect.width() + gap) / n as f32 - gap).max(1.0);
        let mid = rect.center().y;
        let max_h = rect.height() * 0.47;
        let mut mesh = Mesh::default();
        for i in 0..n {
            let b = if i < BANDS { BANDS - 1 - i } else { i - BANDS };
            let v = self.bands[b];
            let t = b as f32 / (BANDS - 1) as f32;
            let col = theme::gradient(t);
            let core = theme::lerp(col, Color32::WHITE, 0.35);
            let x = rect.left() + i as f32 * (bar_w + gap);
            let h = (v * max_h).max(1.5);
            gradient_rect(&mut mesh, Rect::from_min_max(pos2(x, mid - h), pos2(x + bar_w, mid)), col.gamma_multiply(0.9), core);
            gradient_rect(
                &mut mesh,
                Rect::from_min_max(pos2(x, mid), pos2(x + bar_w, mid + h * 0.85)),
                core.gamma_multiply(0.55),
                col.gamma_multiply(0.05),
            );
        }
        p.add(Shape::mesh(mesh));
        p.line_segment(
            [pos2(rect.left(), mid), pos2(rect.right(), mid)],
            Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.15 + self.beat * 0.3)),
        );
    }

    /// A ring of bars radiating outward, mirrored left/right, pulsing on kicks.
    fn draw_halo(&self, p: &Painter, rect: Rect) {
        let (c, r0) = self.halo_geometry(rect);
        let m = rect.width().min(rect.height());
        let len = m * 0.27;

        // Soft glow around the ring, brighter on a kick.
        for i in 0..8 {
            let f = i as f32 / 8.0;
            p.circle_stroke(
                c,
                r0 + f * m * 0.1,
                Stroke::new(m * 0.014, theme::ACCENT2.gamma_multiply((0.05 + self.beat * 0.09) * (1.0 - f))),
            );
        }

        let n = BANDS * 2;
        let step = TAU / n as f32;
        let mut mesh = Mesh::default();
        for i in 0..n {
            let b = if i < BANDS { i } else { n - 1 - i };
            let v = self.bands[b];
            let t = b as f32 / (BANDS - 1) as f32;
            let a = -FRAC_PI_2 + (i as f32 + 0.5) * step;
            let half = step * 0.34;
            let r1 = r0 + 5.0;
            let r2 = r1 + (v * len).max(2.0);
            let col = theme::gradient(t);
            let at = |ang: f32, r: f32| c + vec2(ang.cos(), ang.sin()) * r;
            quad(
                &mut mesh,
                [at(a - half, r1), at(a + half, r1), at(a + half * 1.4, r2), at(a - half * 1.4, r2)],
                [col.gamma_multiply(0.35), col.gamma_multiply(0.35), col, col],
            );
            let pr = r1 + (self.peaks[b] * len).max(2.0) + 5.0;
            p.circle_filled(at(a, pr), 1.6, Color32::WHITE.gamma_multiply(0.7));
        }
        p.add(Shape::mesh(mesh));
        p.circle_stroke(c, r0, Stroke::new(2.0, theme::ACCENT.gamma_multiply((0.35 + self.level * 2.0).min(1.0))));
    }

    /// Time scrolls right to left, frequency bottom (bass) to top.
    fn draw_spectrogram(&mut self, p: &Painter, rect: Rect) {
        if self.spectro_dirty || self.spectro_tex.is_none() {
            let mut pixels = vec![Color32::TRANSPARENT; ROWS * BANDS];
            for row in 0..BANDS {
                let b = BANDS - 1 - row;
                for col in 0..ROWS {
                    let frame = &self.rows[(self.rows_head + col) % ROWS];
                    pixels[row * ROWS + col] = heat(frame[b]);
                }
            }
            let img = ColorImage::new([ROWS, BANDS], pixels);
            match &mut self.spectro_tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.spectro_tex = Some(p.ctx().load_texture("spectrogram", img, egui::TextureOptions::LINEAR)),
            }
            self.spectro_dirty = false;
        }
        if let Some(t) = &self.spectro_tex {
            p.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        // Frequency guides.
        let ratio = (MAX_HZ / MIN_HZ).ln() / BANDS as f32;
        for (hz, label) in [(100.0f32, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
            let b = (hz / MIN_HZ).ln() / ratio;
            let y = rect.bottom() - (b + 0.5) / BANDS as f32 * rect.height();
            p.line_segment([pos2(rect.left() + 28.0, y), pos2(rect.right(), y)], Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.07)));
            p.text(pos2(rect.left() + 2.0, y), egui::Align2::LEFT_CENTER, label, egui::FontId::monospace(10.0), theme::TEXT_FAINT);
        }
    }

    /// Recent spectra stacked into receding ridges, each hiding the ones behind it.
    fn draw_ridgeline(&self, p: &Painter, rect: Rect) {
        const LINES: usize = 34;
        const SPACING: usize = 3; // rows between ridges
        let h = rect.height();
        let fill = theme::BG.gamma_multiply(0.94);
        for k in (0..LINES).rev() {
            let age = k as f32 / (LINES - 1) as f32;
            let frame = &self.rows[(self.rows_head + ROWS - 1 - k * SPACING) % ROWS];
            let base = rect.bottom() - h * 0.06 - age * h * 0.62;
            let amp = h * 0.32 * (1.0 - age * 0.45);
            let inset = rect.width() * (0.03 + age * 0.14);
            let (x0, x1) = (rect.left() + inset, rect.right() - inset);
            let pts: Vec<Pos2> = (0..BANDS)
                .map(|b| {
                    let v = (frame[b.saturating_sub(1)] + 2.0 * frame[b] + frame[(b + 1).min(BANDS - 1)]) * 0.25;
                    let u = b as f32 / (BANDS - 1) as f32;
                    let taper = (u * std::f32::consts::PI).sin().sqrt(); // flat at both ends
                    pos2(x0 + (x1 - x0) * u, base - v * amp * taper)
                })
                .collect();
            let mut mesh = Mesh::default();
            for w in pts.windows(2) {
                quad(&mut mesh, [w[0], w[1], pos2(w[1].x, base + 1.0), pos2(w[0].x, base + 1.0)], [fill; 4]);
            }
            p.add(Shape::mesh(mesh));
            let col = theme::gradient(1.0 - age).gamma_multiply(1.0 - age * 0.75);
            p.add(Shape::line(pts, Stroke::new(1.0 + (1.0 - age) * 0.8, col)));
        }
    }

    fn draw_scope(&self, p: &Painter, rect: Rect) {
        let n = 1024usize;
        let samples: Vec<f32> = self.recent(n + 512).collect();
        // Trigger on a rising zero crossing for a stable picture.
        let start = (1..512).find(|&i| samples[i - 1] <= 0.0 && samples[i] > 0.0).unwrap_or(0);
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

    /// Phase portrait: each sample plotted against one ~1 ms later, slowly rotating. Pure tones
    /// draw ellipses; rich music draws tangled, breathing knots.
    fn draw_attractor(&self, p: &Painter, rect: Rect) {
        let n = 2048usize;
        let d = ((self.rate as f32 / 1000.0) as usize).clamp(4, 96);
        let s: Vec<f32> = self.recent(n + d).collect();
        let c = rect.center();
        let scale = rect.width().min(rect.height()) * 0.42 / self.gain.max(0.02) * (1.0 + self.beat * 0.06);
        let rot = FRAC_PI_4 + self.time * 0.12;
        let (sin, cos) = rot.sin_cos();
        let pt = |i: usize| {
            let (x, y) = (s[i], s[i + d]);
            pos2(c.x + (x * cos - y * sin) * scale, c.y - (x * sin + y * cos) * scale)
        };
        const CHUNKS: usize = 16;
        for ci in 0..CHUNKS {
            let t = (ci + 1) as f32 / CHUNKS as f32;
            let pts: Vec<Pos2> = (ci * n / CHUNKS..=((ci + 1) * n / CHUNKS).min(n - 1)).map(pt).collect();
            let col = theme::gradient(1.0 - t);
            p.add(Shape::line(pts.clone(), Stroke::new(4.0, col.gamma_multiply(0.08 * t))));
            p.add(Shape::line(pts, Stroke::new(1.2, col.gamma_multiply(0.15 + 0.85 * t))));
        }
    }

    /// Particles streaming out of the center, spawned by loud bands and bursting on kicks.
    fn draw_nebula(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let s = rect.width().max(rect.height()) * 0.5;
        for i in 0..6 {
            let f = i as f32 / 6.0;
            p.circle_filled(c, s * (0.02 + f * 0.1) * (1.0 + self.beat * 0.5), theme::ACCENT2.gamma_multiply(0.025 + self.level * 0.05));
        }
        let streak = 0.035 * (1.0 + self.beat * 2.0);
        for q in &self.particles {
            let pos = c + q.pos * s;
            let dist = q.pos.length();
            let fade = (q.life / q.max_life).min(1.0).sqrt() * (dist * 6.0).min(1.0);
            let r = q.size * (0.5 + dist * 2.2);
            let col = q.color.gamma_multiply(fade);
            p.line_segment([pos - q.vel * s * streak, pos], Stroke::new(r * 0.9, col.gamma_multiply(0.45)));
            p.circle_filled(pos, r * 0.6, theme::lerp(col, Color32::WHITE, 0.3 * fade));
        }
    }
}

/// Spectrogram color map: transparent → violet → magenta → orange → pale yellow.
fn heat(v: f32) -> Color32 {
    const STOPS: [(f32, [u8; 3]); 6] = [
        (0.0, [12, 8, 32]),
        (0.3, [58, 22, 120]),
        (0.5, [168, 85, 247]),
        (0.68, [236, 72, 153]),
        (0.84, [251, 146, 60]),
        (1.0, [254, 240, 138]),
    ];
    let v = v.clamp(0.0, 1.0);
    let i = STOPS.iter().rposition(|(s, _)| *s <= v).unwrap_or(0).min(STOPS.len() - 2);
    let (s0, c0) = STOPS[i];
    let (s1, c1) = STOPS[i + 1];
    let t = ((v - s0) / (s1 - s0)).clamp(0.0, 1.0);
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    let alpha = ((v / 0.3).min(1.0) * 255.0) as u8;
    Color32::from_rgba_unmultiplied(m(c0[0], c1[0]), m(c0[1], c1[1]), m(c0[2], c1[2]), alpha)
}

fn gradient_rect(mesh: &mut Mesh, r: Rect, top: Color32, bottom: Color32) {
    quad(mesh, [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], [top, top, bottom, bottom]);
}

fn quad(mesh: &mut Mesh, p: [Pos2; 4], c: [Color32; 4]) {
    let i = mesh.vertices.len() as u32;
    for (p, c) in p.into_iter().zip(c) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cycle_round_trips() {
        for m in VizMode::ALL {
            assert_eq!(m.next().prev(), m);
            assert!(VizCategory::ALL.contains(&m.category()));
        }
        assert_eq!(VizMode::Off.next(), VizMode::Spectrum);
    }

    #[test]
    fn analysis_runs_on_a_tone() {
        let mut v = Visualizer::new(48_000);
        for (i, s) in v.history.iter_mut().enumerate() {
            *s = (i as f32 * TAU * 60.0 / 48_000.0).sin() * 0.8;
        }
        for _ in 0..60 {
            v.analyze(1.0 / 60.0);
        }
        assert!(!v.is_silent());
        assert!(v.bands[..10].iter().any(|b| *b > 0.5), "60 Hz should light the low bands");
        assert!(!v.particles.is_empty());
        assert!(v.particles.len() <= MAX_PARTICLES);
    }

    #[test]
    fn every_mode_draws() {
        let mut v = Visualizer::new(44_100);
        for (i, s) in v.history.iter_mut().enumerate() {
            *s = (i as f32 * TAU * 80.0 / 44_100.0).sin() * 0.7;
        }
        for _ in 0..90 {
            v.analyze(1.0 / 60.0);
        }
        v.explode(vec2(0.8, 0.6), 0.3);
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            for rect in [Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0)), Rect::from_min_size(pos2(10.0, 10.0), vec2(600.0, 120.0))] {
                for m in VizMode::ALL {
                    v.draw(m, &painter, rect);
                }
            }
        });
        out.textures_delta.clear(); // No renderer here to hand the font atlas to.
        assert!(!v.scenes.is_idle());
    }
}
