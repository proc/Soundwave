//! Additional full-frame spectacle visualizations driven by the same FFT, waveform and kick
//! analysis as the other modes:
//!
//! - **Plasma:** smooth liquid-neon metaball & wave-interference field rendered to a bilinear
//!   texture, topped with kick-triggered shockwave ripples.
//! - **Black Hole:** Gargantua-style singularity with a Doppler-shifted relativistic accretion
//!   disk, gravitational lensing arches, glowing photon ring, and kick-flaring polar jets.
//! - **Lightning:** high-voltage Tesla coils connected by a live waveform plasma tether, firing
//!   recursive fractal lightning bolts and electric sparks on kicks and transients.
//! - **Kaleidoscope:** 12-fold symmetrical blooming mandala prism with counter-rotating spectrum
//!   petals, translucent crystalline meshes, and prismatic motes.
//! - **Tesseract:** 4D hypercube rotating through XW/YZ/ZW/XY planes with depth-sorted translucent
//!   faces, band-reactive glowing edges, and 3D orbital spectrum rings.
//! - **Flow Field:** hundreds of silky luminous ribbons gliding through an evolving harmonic vector
//!   field that surges and twists with the music.

use std::f32::consts::PI;

use super::*;

const PLASMA_W: usize = 128;
const PLASMA_H: usize = 72;

const BH_PARTICLES: usize = 420;
const MAX_BOLTS: usize = 18;
const MAX_BOLT_SPARKS: usize = 320;
const KALEIDO_MOTES: usize = 36;
const FLOW_PARTICLES: usize = 240;
const TRAIL_LEN: usize = 16;

struct BhParticle {
    radius: f32,
    angle: f32,
    speed: f32,
    y_off: f32,
    size: f32,
    band: usize,
    phase: f32,
}

struct Bolt {
    /// Segments in normalized [-1, 1] x [-1, 1] space (aspect-scaled by rect), plus width factor.
    segments: Vec<(Vec2, Vec2, f32)>,
    life: f32,
    max_life: f32,
    color: Color32,
}

struct BoltSpark {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max_life: f32,
    color: Color32,
}

struct KaleidoMote {
    r: f32,
    speed: f32,
    angle_off: f32,
    size: f32,
    band: usize,
    hue: f32,
}

struct FlowParticle {
    trail: [Vec2; TRAIL_LEN],
    head: usize,
    len: usize,
    life: f32,
    max_life: f32,
    band: usize,
    hue_off: f32,
    speed: f32,
}

pub(super) struct Spectacle {
    // Plasma
    plasma_tex: Option<TextureHandle>,
    plasma_buf: Vec<Color32>,
    plasma_ripples: Vec<(Vec2, f32, f32, Color32)>,
    plasma_phase: f32,

    // Black Hole
    bh_particles: Vec<BhParticle>,
    bh_spin: f32,
    bh_jet: f32,

    // Lightning
    bolts: Vec<Bolt>,
    bolt_sparks: Vec<BoltSpark>,
    bolt_cool: f32,
    bolt_flash: f32,

    // Kaleidoscope
    kaleido_rot: f32,
    kaleido_rot2: f32,
    kaleido_bloom: f32,
    kaleido_motes: Vec<KaleidoMote>,

    // Tesseract
    rot_xw: f32,
    rot_yz: f32,
    rot_zw: f32,
    rot_xy: f32,
    tess_rings: Vec<(f32, Color32)>,

    // Flow Field
    flow: Vec<FlowParticle>,
    flow_phase: f32,
    flow_swirl: f32,
}

impl Spectacle {
    pub(super) fn new() -> Self {
        Self {
            plasma_tex: None,
            plasma_buf: vec![Color32::BLACK; PLASMA_W * PLASMA_H],
            plasma_ripples: Vec::with_capacity(12),
            plasma_phase: 0.0,

            bh_particles: Vec::with_capacity(BH_PARTICLES),
            bh_spin: 0.0,
            bh_jet: 0.0,

            bolts: Vec::with_capacity(MAX_BOLTS),
            bolt_sparks: Vec::with_capacity(MAX_BOLT_SPARKS),
            bolt_cool: 0.0,
            bolt_flash: 0.0,

            kaleido_rot: 0.0,
            kaleido_rot2: 0.0,
            kaleido_bloom: 0.0,
            kaleido_motes: Vec::with_capacity(KALEIDO_MOTES),

            rot_xw: 0.3,
            rot_yz: 0.6,
            rot_zw: 0.2,
            rot_xy: 0.0,
            tess_rings: Vec::with_capacity(8),

            flow: Vec::with_capacity(FLOW_PARTICLES),
            flow_phase: 0.0,
            flow_swirl: 0.0,
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.plasma_ripples.is_empty()
            && self.bolts.is_empty()
            && self.bolt_sparks.is_empty()
            && self.tess_rings.is_empty()
            && self.bh_jet < 0.01
            && self.bolt_flash < 0.01
    }
}

/// Rich iridescent plasma palette: deep midnight → indigo → cyan → violet → magenta → gold → white.
fn plasma_palette(v: f32) -> Color32 {
    const STOPS: [(f32, [u8; 3]); 7] = [
        (0.00, [8, 9, 24]),
        (0.22, [28, 18, 78]),
        (0.42, [22, 168, 224]),
        (0.60, [156, 72, 245]),
        (0.76, [236, 72, 153]),
        (0.90, [252, 176, 69]),
        (1.00, [255, 248, 225]),
    ];
    let v = v.clamp(0.0, 1.0);
    let i = STOPS.iter().rposition(|(s, _)| *s <= v).unwrap_or(0).min(STOPS.len() - 2);
    let (s0, c0) = STOPS[i];
    let (s1, c1) = STOPS[i + 1];
    let t = ((v - s0) / (s1 - s0)).clamp(0.0, 1.0);
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    Color32::from_rgb(m(c0[0], c1[0]), m(c0[1], c1[1]), m(c0[2], c1[2]))
}

/// Smooth harmonic flow angle at normalized position `p` in [-1, 1]^2.
fn flow_angle(p: Vec2, phase: f32, swirl: f32) -> f32 {
    let f = 2.1 + swirl * 1.4;
    let a = (p.x * f + phase * 0.7).sin() * (p.y * f - phase * 0.5).cos() * PI;
    let b = ((p.x + p.y) * (f * 0.65) - phase * 0.4).sin() * 1.8;
    let c = ((p.x * p.x + p.y * p.y).sqrt() * 3.0 - phase * 0.9).cos() * 0.9;
    a + b + c
}

impl Visualizer {
    pub(super) fn seed_spectacle(&mut self) {
        for i in 0..BH_PARTICLES {
            let u = self.rand();
            let radius = 1.12 + u.powf(1.35) * 2.9;
            let angle = self.rand() * TAU;
            // Inner orbits move much faster (Keplerian-ish).
            let speed = (1.6 / radius.powf(1.15)) * (0.85 + 0.3 * self.rand());
            let y_off = (self.rand() - 0.5) * 0.08 * (radius - 1.0).max(0.1);
            let size = 0.8 + self.rand() * 1.9;
            let band = (((radius - 1.12) / 2.9).clamp(0.0, 1.0) * (BANDS - 1) as f32) as usize;
            let phase = (i as f32 * 0.37) % TAU;
            self.spectacle.bh_particles.push(BhParticle { radius, angle, speed, y_off, size, band, phase });
        }

        for _ in 0..KALEIDO_MOTES {
            let r = 0.1 + self.rand() * 0.9;
            let speed = 0.08 + self.rand() * 0.18;
            let angle_off = (self.rand() - 0.5) * (TAU / 12.0);
            let size = 2.0 + self.rand() * 4.5;
            let band = ((self.rand() * (BANDS - 1) as f32) as usize).min(BANDS - 1);
            let hue = self.rand();
            self.spectacle.kaleido_motes.push(KaleidoMote { r, speed, angle_off, size, band, hue });
        }

        for i in 0..FLOW_PARTICLES {
            let p = vec2(self.rand() * 2.0 - 1.0, self.rand() * 2.0 - 1.0);
            let max_life = 2.2 + self.rand() * 3.0;
            let life = self.rand() * max_life;
            let band = (i * BANDS / FLOW_PARTICLES).min(BANDS - 1);
            let hue_off = self.rand() * 0.25;
            let speed = 0.22 + self.rand() * 0.28;
            self.spectacle.flow.push(FlowParticle {
                trail: [p; TRAIL_LEN],
                head: 0,
                len: 1,
                life,
                max_life,
                band,
                hue_off,
                speed,
            });
        }
    }

    pub(super) fn step_spectacle(&mut self, dt: f32, kicked: bool) {
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let mids = self.bands[16..42].iter().sum::<f32>() / 26.0;
        let highs = self.bands[48..].iter().sum::<f32>() / (BANDS - 48) as f32;

        // 1. Plasma
        self.spectacle.plasma_phase += dt * (0.55 + self.level * 2.2 + self.beat * 1.1);
        if kicked && self.spectacle.plasma_ripples.len() < 10 {
            let center = vec2(0.25 + self.rand() * 0.5, 0.25 + self.rand() * 0.5);
            let col = theme::gradient(self.rand());
            self.spectacle.plasma_ripples.push((center, 0.02, 1.0, col));
        }
        for r in &mut self.spectacle.plasma_ripples {
            r.1 += dt * (0.55 + self.beat * 0.45);
            r.2 -= dt * 1.15;
        }
        self.spectacle.plasma_ripples.retain(|r| r.2 > 0.0);

        // 2. Black Hole
        let bh_rate = 0.45 + self.level * 1.9 + self.beat * 1.3;
        self.spectacle.bh_spin += dt * bh_rate;
        if kicked {
            self.spectacle.bh_jet = 1.0;
        } else {
            self.spectacle.bh_jet = (self.spectacle.bh_jet - dt * 2.4).max(0.0);
        }
        for p in &mut self.spectacle.bh_particles {
            p.angle = (p.angle + p.speed * bh_rate * dt) % TAU;
        }

        // 3. Lightning
        self.spectacle.bolt_cool -= dt;
        self.spectacle.bolt_flash = (self.spectacle.bolt_flash - dt * 4.5).max(0.0);
        let high_spike = highs > 0.42 && self.spectacle.bolt_cool <= 0.0;
        let ambient = self.level > 0.06 && self.spectacle.bolt_cool < -0.55;
        if (kicked || high_spike || ambient) && self.spectacle.bolts.len() < MAX_BOLTS {
            self.spectacle.bolt_cool = if kicked { 0.09 } else { 0.16 };
            let (left, right) = self.coil_positions();
            if kicked {
                self.spectacle.bolt_flash = 0.85;
                // Main super-bolt between the coils + 1–2 outward strikes.
                let col = theme::lerp(theme::ACCENT, theme::ACCENT3, self.rand());
                self.spawn_bolt(left, right, 6, 0.24, col, 1.35);
                let origin = if self.rand() < 0.5 { left } else { right };
                let ang = self.rand() * TAU;
                let dest = origin + vec2(ang.cos(), ang.sin()) * (0.65 + self.rand() * 0.55);
                self.spawn_bolt(origin, dest, 5, 0.22, theme::ACCENT2, 1.0);
            } else {
                let col = theme::gradient(self.rand());
                if self.rand() < 0.55 {
                    self.spawn_bolt(left, right, 5, 0.18, col, 1.0);
                } else {
                    let origin = if self.rand() < 0.5 { left } else { right };
                    let ang = self.rand() * TAU;
                    let dest = origin + vec2(ang.cos(), ang.sin()) * (0.5 + self.rand() * 0.45);
                    self.spawn_bolt(origin, dest, 5, 0.18, col, 0.85);
                }
            }
        }
        for b in &mut self.spectacle.bolts {
            b.life -= dt;
        }
        self.spectacle.bolts.retain(|b| b.life > 0.0);
        for s in &mut self.spectacle.bolt_sparks {
            s.vel.y += 0.65 * dt; // subtle gravity downward (screen +y)
            s.vel *= (1.0 - dt * 2.2).max(0.0);
            s.pos += s.vel * dt;
            s.life -= dt;
        }
        self.spectacle.bolt_sparks.retain(|s| s.life > 0.0);

        // 4. Kaleidoscope
        self.spectacle.kaleido_rot += dt * (0.14 + mids * 0.55 + self.beat * 0.35);
        self.spectacle.kaleido_rot2 -= dt * (0.09 + highs * 0.45);
        self.spectacle.kaleido_bloom += (bass - self.spectacle.kaleido_bloom) * (dt * 7.0).min(1.0);
        for m in &mut self.spectacle.kaleido_motes {
            m.r += m.speed * dt * (0.6 + self.level * 2.2 + self.beat * 1.5);
            if m.r > 1.08 {
                m.r = 0.06;
            }
        }

        // 5. Tesseract
        let spin_boost = 1.0 + self.level * 2.4 + self.beat * 2.2;
        self.spectacle.rot_xw += dt * 0.42 * spin_boost;
        self.spectacle.rot_yz += dt * 0.31 * spin_boost;
        self.spectacle.rot_zw += dt * 0.23 * spin_boost;
        self.spectacle.rot_xy += dt * 0.15 * spin_boost;
        if kicked && self.spectacle.tess_rings.len() < 8 {
            let col = theme::gradient(self.rand());
            self.spectacle.tess_rings.push((0.0, col));
        }
        for r in &mut self.spectacle.tess_rings {
            r.0 += dt * 1.15;
        }
        self.spectacle.tess_rings.retain(|r| r.0 < 1.0);

        // 6. Flow Field
        self.spectacle.flow_phase += dt * (0.35 + self.level * 1.4 + self.beat * 0.8);
        if kicked {
            self.spectacle.flow_swirl = (self.spectacle.flow_swirl + 0.55).min(1.2);
        } else {
            self.spectacle.flow_swirl = (self.spectacle.flow_swirl - dt * 1.3).max(0.0);
        }
        let phase = self.spectacle.flow_phase;
        let swirl = self.spectacle.flow_swirl;
        let flow_boost = 0.45 + self.level * 2.2 + self.beat * 1.4;
        for i in 0..self.spectacle.flow.len() {
            let band = self.spectacle.flow[i].band;
            let e = self.bands[band];
            let p = self.spectacle.flow[i].trail[self.spectacle.flow[i].head];
            let ang = flow_angle(p, phase, swirl);
            let step = self.spectacle.flow[i].speed * (flow_boost + e * 0.85) * dt;
            let next = p + vec2(ang.cos(), ang.sin()) * step;
            self.spectacle.flow[i].life -= dt;
            let out = next.x.abs() > 1.15 || next.y.abs() > 1.15;
            if self.spectacle.flow[i].life <= 0.0 || out {
                let np = vec2(self.rand() * 2.0 - 1.0, self.rand() * 2.0 - 1.0);
                let ml = 2.2 + self.rand() * 3.0;
                let fp = &mut self.spectacle.flow[i];
                fp.trail = [np; TRAIL_LEN];
                fp.head = 0;
                fp.len = 1;
                fp.life = ml;
                fp.max_life = ml;
            } else {
                let fp = &mut self.spectacle.flow[i];
                fp.head = (fp.head + 1) % TRAIL_LEN;
                fp.trail[fp.head] = next;
                fp.len = (fp.len + 1).min(TRAIL_LEN);
            }
        }
    }

    fn coil_positions(&self) -> (Vec2, Vec2) {
        let t = self.time;
        let left = vec2(-0.52 + (t * 0.65).sin() * 0.08, (t * 0.9).cos() * 0.16);
        let right = vec2(0.52 + (t * 0.55 + 1.4).cos() * 0.08, (t * 0.82 + 2.1).sin() * 0.16);
        (left, right)
    }

    fn spawn_bolt(&mut self, a: Vec2, b: Vec2, depth: u32, jitter: f32, color: Color32, width: f32) {
        let mut segments = Vec::with_capacity(1 << depth);
        self.subdivide_bolt(a, b, depth, jitter, width, &mut segments);
        let max_life = 0.22 + self.rand() * 0.18;
        self.spectacle.bolts.push(Bolt { segments, life: max_life, max_life, color });

        // Shower sparks at both endpoints.
        for origin in [a, b] {
            for _ in 0..7 {
                if self.spectacle.bolt_sparks.len() >= MAX_BOLT_SPARKS {
                    break;
                }
                let ang = self.rand() * TAU;
                let spd = 0.18 + self.rand() * 0.55;
                let ml = 0.25 + self.rand() * 0.4;
                self.spectacle.bolt_sparks.push(BoltSpark {
                    pos: origin,
                    vel: vec2(ang.cos(), ang.sin()) * spd,
                    life: ml,
                    max_life: ml,
                    color: theme::lerp(color, Color32::WHITE, 0.4),
                });
            }
        }
    }

    fn subdivide_bolt(&mut self, a: Vec2, b: Vec2, depth: u32, jitter: f32, width: f32, out: &mut Vec<(Vec2, Vec2, f32)>) {
        if depth == 0 {
            out.push((a, b, width));
            return;
        }
        let d = b - a;
        let len = d.length().max(1e-4);
        let perp = vec2(-d.y / len, d.x / len);
        let offset = (self.rand() - 0.5) * 2.0 * jitter * len;
        let mid = (a + b) * 0.5 + perp * offset;
        self.subdivide_bolt(a, mid, depth - 1, jitter * 0.72, width, out);
        self.subdivide_bolt(mid, b, depth - 1, jitter * 0.72, width, out);
        // Occasional branching fork.
        if depth >= 3 && self.rand() < 0.32 {
            let fork_ang = (self.rand() - 0.5) * 1.4;
            let (s, c) = fork_ang.sin_cos();
            let dir = vec2(d.x * c - d.y * s, d.x * s + d.y * c) * (0.45 + self.rand() * 0.25);
            self.subdivide_bolt(mid, mid + dir, depth - 2, jitter * 0.8, width * 0.55, out);
        }
    }

    // -------------------------------------------------------------------------
    // 1. PLASMA — Liquid Neon Metaballs & Interference Field
    // -------------------------------------------------------------------------
    pub(super) fn draw_plasma(&mut self, p: &Painter, rect: Rect) {
        let ph = self.spectacle.plasma_phase;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let low_mid = self.bands[10..26].iter().sum::<f32>() / 16.0;
        let mid = self.bands[26..44].iter().sum::<f32>() / 18.0;
        let high_mid = self.bands[44..58].iter().sum::<f32>() / 14.0;
        let treble = self.bands[58..].iter().sum::<f32>() / (BANDS - 58) as f32;
        let beat = self.beat;

        // Six audio-reactive energy orbs in aspect-corrected [-1, 1] coordinates.
        let aspect = (rect.width() / rect.height().max(1.0)).clamp(0.5, 3.0);
        let orbs: [(f32, f32, f32); 6] = [
            ((ph * 0.71).sin() * 0.58 * aspect, (ph * 0.53).cos() * 0.55, 0.14 + bass * 0.34 + beat * 0.14),
            ((ph * 0.63 + 2.1).cos() * 0.62 * aspect, (ph * 0.89 + 0.7).sin() * 0.52, 0.13 + low_mid * 0.30),
            ((ph * 0.83 + 4.0).sin() * 0.48 * aspect, (ph * 0.47 + 2.5).cos() * 0.64, 0.12 + mid * 0.28),
            ((ph * 0.49 + 1.2).cos() * 0.70 * aspect, (ph * 0.77 + 3.8).sin() * 0.45, 0.11 + high_mid * 0.26),
            ((ph * 1.07 + 5.1).sin() * 0.38 * aspect, (ph * 0.93 + 1.9).cos() * 0.58, 0.10 + treble * 0.26),
            (0.0, 0.0, 0.09 + bass * 0.22 + beat * 0.18),
        ];

        let inv_w = 1.0 / (PLASMA_W - 1) as f32;
        let inv_h = 1.0 / (PLASMA_H - 1) as f32;
        let wave_gain = 0.18 + self.level * 0.45;
        let contour_gain = 0.06 + treble * 0.14 + beat * 0.1;

        for y in 0..PLASMA_H {
            let ny = y as f32 * inv_h * 2.0 - 1.0;
            let row_off = y * PLASMA_W;
            let sy = (ny * 3.4 - ph * 0.9).sin();
            for x in 0..PLASMA_W {
                let nx = (x as f32 * inv_w * 2.0 - 1.0) * aspect;
                let mut field = 0.0f32;
                for &(ox, oy, power) in &orbs {
                    let dx = nx - ox;
                    let dy = ny - oy;
                    field += power / (dx * dx + dy * dy + 0.11);
                }
                // Harmonic interference ripples.
                let wave = ((nx * 2.7 + ph * 0.8).sin() + sy + ((nx + ny) * 2.1 - ph * 1.1).cos()) * (1.0 / 3.0);
                let combined = (field * 0.24 + wave * wave_gain + 0.12).clamp(0.0, 1.35);
                // Iridescent contour ridges.
                let contour = ((combined * 11.0 - ph * 1.4).sin() * 0.5 + 0.5).powi(4) * contour_gain;
                let v = (combined * 0.72 + contour).clamp(0.0, 1.0);
                self.spectacle.plasma_buf[row_off + x] = plasma_palette(v);
            }
        }

        let img = ColorImage::new([PLASMA_W, PLASMA_H], self.spectacle.plasma_buf.clone());
        match &mut self.spectacle.plasma_tex {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => self.spectacle.plasma_tex = Some(p.ctx().load_texture("plasma_viz", img, egui::TextureOptions::LINEAR)),
        }
        if let Some(tex) = &self.spectacle.plasma_tex {
            p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }

        // Crisp neon shockwave rings on kicks.
        let min_dim = rect.width().min(rect.height());
        for &(uv, radius, alpha, col) in &self.spectacle.plasma_ripples {
            let c = pos2(rect.left() + uv.x * rect.width(), rect.top() + uv.y * rect.height());
            let r = radius * min_dim * 1.2;
            let a = alpha.clamp(0.0, 1.0);
            p.circle_stroke(c, r, Stroke::new(8.0 * a, col.gamma_multiply(0.14 * a)));
            p.circle_stroke(c, r, Stroke::new(1.8 * a.max(0.4), theme::lerp(col, Color32::WHITE, 0.45).gamma_multiply(0.75 * a)));
        }
    }

    // -------------------------------------------------------------------------
    // 2. BLACK HOLE — Gravitational Singularity & Relativistic Accretion Disk
    // -------------------------------------------------------------------------
    pub(super) fn draw_black_hole(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let m = rect.width().min(rect.height());
        let r0 = m * 0.145 * (1.0 + self.beat * 0.045);
        let tilt = 0.28f32; // disk ellipticity (vertical squash)
        let roll = -0.18f32; // slight cinematic tilt
        let (rs, rc) = roll.sin_cos();
        let rot_pt = |v: Vec2| c + vec2(v.x * rc - v.y * rs, v.x * rs + v.y * rc);

        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let mids = self.bands[16..42].iter().sum::<f32>() / 26.0;

        // Deep space starfield with gravitational lensing deflection near the horizon.
        for (uv, phase) in &self.scenes.sky {
            let raw = pos2(rect.left() + uv.x * rect.width(), rect.top() + uv.y * rect.height());
            let d = raw - c;
            let dist = d.length().max(1.0);
            let lens = (r0 * r0 * 1.45) / (dist + r0 * 0.45);
            let lensed = c + d * ((dist + lens) / dist);
            if (lensed - c).length() < r0 * 1.03 {
                continue;
            }
            let tw = 0.35 + 0.3 * (self.time * 1.8 + phase).sin();
            p.circle_filled(lensed, 0.85, Color32::WHITE.gamma_multiply(tw));
        }

        // Relativistic polar jets (flaring on kicks).
        let jet_str = (0.15 + self.spectacle.bh_jet * 0.85 + bass * 0.35).min(1.2);
        let jet_len = m * (0.45 + jet_str * 0.42);
        let mut jet_mesh = Mesh::default();
        for dir in [-1.0f32, 1.0f32] {
            for layer in 0..3 {
                let lf = layer as f32;
                let w_base = r0 * (0.14 + lf * 0.14);
                let w_tip = r0 * (0.55 + lf * 0.35);
                let alpha = (0.28 - lf * 0.08) * jet_str;
                let col_base = theme::lerp(Color32::WHITE, theme::ACCENT, 0.35 + lf * 0.25).gamma_multiply(alpha);
                let col_mid = theme::lerp(theme::ACCENT, theme::ACCENT2, 0.5).gamma_multiply(alpha * 0.35);
                let p0l = rot_pt(vec2(-w_base, dir * r0 * 0.85));
                let p0r = rot_pt(vec2(w_base, dir * r0 * 0.85));
                let pml = rot_pt(vec2(-w_tip * 0.5, dir * jet_len * 0.45));
                let pmr = rot_pt(vec2(w_tip * 0.5, dir * jet_len * 0.45));
                let p1l = rot_pt(vec2(-w_tip, dir * jet_len));
                let p1r = rot_pt(vec2(w_tip, dir * jet_len));
                quad(&mut jet_mesh, [p0l, p0r, pmr, pml], [col_base, col_base, col_mid, col_mid]);
                quad(&mut jet_mesh, [pml, pmr, p1r, p1l], [col_mid, col_mid, Color32::TRANSPARENT, Color32::TRANSPARENT]);
            }
        }
        p.add(Shape::mesh(jet_mesh));

        // Gravitational lensing arches (upper & lower bent light from the far side of the disk).
        let mut halo_mesh = Mesh::default();
        const ARCH_N: usize = 64;
        for sign in [-1.0f32, 1.0f32] {
            let arch_scale = if sign < 0.0 { 1.0 } else { 0.82 };
            for i in 0..ARCH_N {
                let u0 = i as f32 / ARCH_N as f32;
                let u1 = (i + 1) as f32 / ARCH_N as f32;
                let a0 = PI * u0;
                let a1 = PI * u1;
                let b0 = ((u0 * (BANDS - 1) as f32) as usize).min(BANDS - 1);
                let b1 = ((u1 * (BANDS - 1) as f32) as usize).min(BANDS - 1);
                let e0 = self.bands[b0];
                let e1 = self.bands[b1];
                let env0 = a0.sin().max(0.0);
                let env1 = a1.sin().max(0.0);
                let thick0 = r0 * (0.14 + 0.42 * env0 * (0.65 + e0 * 0.85) + self.beat * 0.14) * arch_scale;
                let thick1 = r0 * (0.14 + 0.42 * env1 * (0.65 + e1 * 0.85) + self.beat * 0.14) * arch_scale;

                // Doppler brightening on the left (-x) side.
                let dop0 = 0.65 + 0.35 * a0.cos();
                let dop1 = 0.65 + 0.35 * a1.cos();
                let inner_c0 = theme::lerp(Color32::from_rgb(255, 196, 110), Color32::WHITE, dop0 * 0.55)
                    .gamma_multiply((0.45 + e0 * 0.5) * env0.powf(0.45) * arch_scale);
                let inner_c1 = theme::lerp(Color32::from_rgb(255, 196, 110), Color32::WHITE, dop1 * 0.55)
                    .gamma_multiply((0.45 + e1 * 0.5) * env1.powf(0.45) * arch_scale);
                let outer_c0 = theme::lerp(theme::ACCENT3, theme::ACCENT2, u0).gamma_multiply(0.0);
                let outer_c1 = theme::lerp(theme::ACCENT3, theme::ACCENT2, u1).gamma_multiply(0.0);

                let p_in0 = rot_pt(vec2(-a0.cos() * r0 * 1.02, sign * a0.sin() * r0 * 1.02));
                let p_in1 = rot_pt(vec2(-a1.cos() * r0 * 1.02, sign * a1.sin() * r0 * 1.02));
                let p_out0 = rot_pt(vec2(-a0.cos() * (r0 * 1.02 + thick0), sign * a0.sin() * (r0 * 1.02 + thick0)));
                let p_out1 = rot_pt(vec2(-a1.cos() * (r0 * 1.02 + thick1), sign * a1.sin() * (r0 * 1.02 + thick1)));
                quad(&mut halo_mesh, [p_in0, p_in1, p_out1, p_out0], [inner_c0, inner_c1, outer_c1, outer_c0]);
            }
        }
        p.add(Shape::mesh(halo_mesh));

        // Helper to draw either back half (sin < 0) or front half (sin >= 0) of the accretion disk.
        let draw_disk_half = |front: bool| {
            // Smooth glowing concentric plasma bands.
            let mut mesh = Mesh::default();
            const RINGS: usize = 5;
            const SEGS: usize = 48;
            for ri in 0..RINGS {
                let rf = ri as f32 / RINGS as f32;
                let r_in = r0 * (1.12 + rf * 2.15);
                let r_out = r0 * (1.12 + (rf + 1.0) / RINGS as f32 * 2.15 + 0.16);
                let band_idx = ((rf * (BANDS - 1) as f32) as usize).min(BANDS - 1);
                let e = self.bands[band_idx];
                let base_col = if rf < 0.25 {
                    theme::lerp(Color32::from_rgb(255, 224, 150), Color32::from_rgb(255, 130, 75), rf * 4.0)
                } else {
                    theme::lerp(theme::ACCENT3, theme::ACCENT, (rf - 0.25) / 0.75)
                };
                for s in 0..SEGS {
                    let u0 = s as f32 / SEGS as f32;
                    let u1 = (s + 1) as f32 / SEGS as f32;
                    let a0 = if front { u0 * PI } else { PI + u0 * PI };
                    let a1 = if front { u1 * PI } else { PI + u1 * PI };
                    let dop0 = (0.55 - 0.45 * a0.cos()).clamp(0.15, 1.0);
                    let dop1 = (0.55 - 0.45 * a1.cos()).clamp(0.15, 1.0);
                    let alpha0 = (0.28 + e * 0.48) * (1.0 - rf * 0.65) * dop0;
                    let alpha1 = (0.28 + e * 0.48) * (1.0 - rf * 0.65) * dop1;
                    let c_in0 = theme::lerp(base_col, Color32::WHITE, (1.0 - rf) * dop0 * 0.4).gamma_multiply(alpha0);
                    let c_in1 = theme::lerp(base_col, Color32::WHITE, (1.0 - rf) * dop1 * 0.4).gamma_multiply(alpha1);
                    let c_out0 = base_col.gamma_multiply(alpha0 * 0.18);
                    let c_out1 = base_col.gamma_multiply(alpha1 * 0.18);
                    let pt = |a: f32, r: f32| rot_pt(vec2(a.cos() * r, a.sin() * r * tilt));
                    quad(&mut mesh, [pt(a0, r_in), pt(a1, r_in), pt(a1, r_out), pt(a0, r_out)], [c_in0, c_in1, c_out1, c_out0]);
                }
            }
            p.add(Shape::mesh(mesh));

            // Orbiting relativistic embers & streaks.
            for q in &self.spectacle.bh_particles {
                let s = q.angle.sin();
                if (front && s < 0.0) || (!front && s >= 0.0) {
                    continue;
                }
                let e = self.bands[q.band];
                let rad = r0 * (q.radius + e * 0.25);
                let pos = rot_pt(vec2(q.angle.cos() * rad, s * rad * tilt + q.y_off * r0));
                let prev_a = q.angle - 0.09 * q.speed;
                let prev = rot_pt(vec2(prev_a.cos() * rad, prev_a.sin() * rad * tilt + q.y_off * r0));
                let dop = (0.6 - 0.4 * q.angle.cos()).clamp(0.2, 1.0);
                let rf = ((q.radius - 1.12) / 2.9).clamp(0.0, 1.0);
                let col = if rf < 0.3 {
                    theme::lerp(Color32::from_rgb(255, 240, 200), Color32::from_rgb(255, 130, 80), rf / 0.3)
                } else {
                    theme::lerp(theme::ACCENT3, theme::ACCENT, (rf - 0.3) / 0.7)
                };
                let twinkle = 0.75 + 0.25 * (self.time * 4.0 + q.phase).sin();
                let col = theme::lerp(col, Color32::WHITE, dop * 0.45 * e).gamma_multiply((0.35 + e * 0.65) * dop * twinkle);
                p.line_segment([prev, pos], Stroke::new(q.size * (0.7 + e * 0.9), col));
            }
        };

        // Back half of the disk, then event horizon + photon ring, then front half on top.
        draw_disk_half(false);

        // Soft outer event-horizon aura.
        for i in 0..6 {
            let f = i as f32 / 6.0;
            p.circle_stroke(
                c,
                r0 * (1.03 + f * 0.14),
                Stroke::new(r0 * 0.06, theme::lerp(Color32::from_rgb(255, 210, 130), theme::ACCENT3, f).gamma_multiply((0.18 + mids * 0.2 + self.beat * 0.25) * (1.0 - f))),
            );
        }
        // Pitch-black singularity shadow.
        p.circle_filled(c, r0, Color32::from_rgb(3, 3, 7));
        // Razor-sharp glowing photon ring.
        let ring_col = theme::lerp(Color32::from_rgb(255, 226, 170), Color32::WHITE, 0.5 + self.beat * 0.5);
        p.circle_stroke(c, r0 * 1.01, Stroke::new(1.6 + self.beat * 2.2, ring_col.gamma_multiply(0.85 + self.beat * 0.15)));

        draw_disk_half(true);
    }

    // -------------------------------------------------------------------------
    // 3. LIGHTNING — Tesla Plasma Arcs & Electric Storm
    // -------------------------------------------------------------------------
    pub(super) fn draw_lightning(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let half = rect.size() * 0.5;
        let min_dim = rect.width().min(rect.height());
        let to_pos = |v: Vec2| pos2(c.x + v.x * half.x, c.y + v.y * half.y);

        // Subtle atmospheric storm flash on kicks.
        if self.spectacle.bolt_flash > 0.01 {
            p.rect_filled(rect, 0, theme::ACCENT2.gamma_multiply(self.spectacle.bolt_flash * 0.11));
        }

        let (left_n, right_n) = self.coil_positions();
        let left = to_pos(left_n);
        let right = to_pos(right_n);
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let highs = self.bands[48..].iter().sum::<f32>() / (BANDS - 48) as f32;

        // Glowing Tesla energy coils.
        for (idx, coil) in [left, right].into_iter().enumerate() {
            let col = if idx == 0 { theme::ACCENT } else { theme::ACCENT3 };
            let energy = if idx == 0 { bass } else { highs };
            for i in 0..6 {
                let f = i as f32 / 6.0;
                p.circle_filled(
                    coil,
                    min_dim * (0.025 + f * 0.095) * (1.0 + energy * 0.6 + self.beat * 0.35),
                    col.gamma_multiply((0.14 + energy * 0.12) * (1.0 - f)),
                );
            }
            p.circle_stroke(coil, min_dim * (0.032 + energy * 0.025), Stroke::new(1.5, col.gamma_multiply(0.75)));
            p.circle_filled(coil, min_dim * 0.013 * (1.0 + self.beat * 0.4), Color32::WHITE.gamma_multiply(0.92));
        }

        // Continuous live waveform plasma tether crackling between the two coils.
        let n = 160usize;
        let samples: Vec<f32> = self.recent(n * 2).collect();
        let span = right - left;
        let span_len = span.length().max(1.0);
        let perp = vec2(-span.y / span_len, span.x / span_len);
        let amp = min_dim * (0.16 + self.beat * 0.08) / self.gain.clamp(0.08, 1.0).sqrt();

        for strand in 0..2 {
            let phase_off = strand as f32 * 1.7;
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    let u = i as f32 / (n - 1) as f32;
                    let env = (u * PI).sin();
                    let s = samples[i * 2].clamp(-1.0, 1.0);
                    let jitter = ((u * 29.0 + self.time * 18.0 + phase_off).sin() * (u * 13.0 - self.time * 11.0).cos()) * min_dim * 0.018;
                    let disp = (s * amp * (if strand == 0 { 1.0 } else { -0.65 }) + jitter) * env;
                    left + span * u + perp * disp
                })
                .collect();
            let col = if strand == 0 { theme::ACCENT } else { theme::ACCENT2 };
            p.add(Shape::line(pts.clone(), Stroke::new(8.0, col.gamma_multiply(0.11))));
            p.add(Shape::line(pts.clone(), Stroke::new(3.0, col.gamma_multiply(0.45))));
            p.add(Shape::line(pts, Stroke::new(1.1, Color32::WHITE.gamma_multiply(0.85))));
        }

        // Fractal lightning bolts (triple-layered glow).
        for bolt in &self.spectacle.bolts {
            let f = (bolt.life / bolt.max_life).clamp(0.0, 1.0);
            let flicker = 0.7 + 0.3 * (self.time * 90.0 + bolt.max_life * 37.0).sin();
            let a = f.sqrt() * flicker;
            for &(sa, sb, w) in &bolt.segments {
                let pa = to_pos(sa);
                let pb = to_pos(sb);
                p.line_segment([pa, pb], Stroke::new(9.0 * w * a, bolt.color.gamma_multiply(0.12 * a)));
                p.line_segment([pa, pb], Stroke::new(3.2 * w * a, bolt.color.gamma_multiply(0.55 * a)));
                p.line_segment([pa, pb], Stroke::new(1.2 * w * a.max(0.4), Color32::WHITE.gamma_multiply(0.95 * a)));
            }
        }

        // Electric sparks.
        for s in &self.spectacle.bolt_sparks {
            let f = (s.life / s.max_life).clamp(0.0, 1.0);
            let head = to_pos(s.pos);
            let tail = to_pos(s.pos - s.vel * 0.04);
            p.line_segment([tail, head], Stroke::new(1.6 * f + 0.5, s.color.gamma_multiply(f)));
        }
    }

    // -------------------------------------------------------------------------
    // 4. KALEIDOSCOPE — 12-Fold Blooming Sacred Geometry Prism
    // -------------------------------------------------------------------------
    pub(super) fn draw_kaleidoscope(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let rad = rect.width().min(rect.height()) * 0.49;
        const FOLDS: usize = 12;
        let wedge = TAU / FOLDS as f32;
        let bloom = self.spectacle.kaleido_bloom;

        // Soft pulsing cosmic core glow.
        for i in 0..8 {
            let f = i as f32 / 8.0;
            let col = theme::lerp(theme::ACCENT2, theme::ACCENT, f).gamma_multiply((0.06 + bloom * 0.08 + self.beat * 0.06) * (1.0 - f));
            p.circle_filled(c, rad * (0.08 + f * 0.55) * (1.0 + self.beat * 0.12), col);
        }

        // Three counter-rotating petal/ribbon layers mapped to treble (outer), mids (middle), bass (inner).
        let layers: [(usize, usize, f32, f32, f32, f32); 3] = [
            (40, BANDS, 0.44, 0.54, self.spectacle.kaleido_rot2, 0.38),
            (14, 42, 0.22, 0.46, self.spectacle.kaleido_rot, 0.52),
            (0, 16, 0.06, 0.34, -self.spectacle.kaleido_rot * 1.35, 0.72),
        ];

        for (li, (b0, b1, r_base, r_span, rot, alpha_scale)) in layers.into_iter().enumerate() {
            let mut mesh = Mesh::default();
            let count = (b1 - b0).max(1);
            const STEPS: usize = 10;

            for fold in 0..FOLDS {
                let base_a = fold as f32 * wedge + rot;
                let mirror = if fold % 2 == 0 { 1.0 } else { -1.0 };
                let mut outer_pts = Vec::with_capacity(STEPS + 1);

                for s in 0..=STEPS {
                    let u = s as f32 / STEPS as f32;
                    let mu = if mirror > 0.0 { u } else { 1.0 - u };
                    let bi = (b0 + ((mu * (count - 1) as f32) as usize)).min(BANDS - 1);
                    let e = self.bands[bi];
                    let ang = base_a + u * wedge;
                    let r_in = rad * (r_base * (0.85 + bloom * 0.35));
                    let r_out = rad * (r_base + (0.14 + e * 0.86) * r_span * (0.85 + 0.3 * (mu * PI).sin())) * (1.0 + self.beat * 0.08);
                    let dir = vec2(ang.cos(), ang.sin());
                    let p_in = c + dir * r_in;
                    let p_out = c + dir * r_out;
                    outer_pts.push(p_out);

                    let hue = (mu * 0.75 + li as f32 * 0.28 + self.time * 0.04).rem_euclid(1.0);
                    let col = theme::gradient((hue * 2.0 - 1.0).abs());
                    let c_in = col.gamma_multiply((0.12 + e * 0.25) * alpha_scale);
                    let c_out = theme::lerp(col, Color32::WHITE, e * 0.45).gamma_multiply((0.28 + e * 0.62) * alpha_scale);

                    let idx = mesh.vertices.len() as u32;
                    mesh.colored_vertex(p_in, c_in);
                    mesh.colored_vertex(p_out, c_out);
                    if s > 0 {
                        mesh.add_triangle(idx - 2, idx - 1, idx + 1);
                        mesh.add_triangle(idx - 2, idx + 1, idx);
                    }
                }
                let edge_col = theme::gradient(li as f32 * 0.45).gamma_multiply(0.55 + self.beat * 0.35);
                p.add(Shape::line(outer_pts, Stroke::new(1.2 + self.beat * 0.8, edge_col)));
            }
            p.add(Shape::mesh(mesh));
        }

        // Prismatic diamond motes mirrored across all 12 folds.
        for m in &self.spectacle.kaleido_motes {
            let e = self.bands[m.band];
            let r = m.r * rad;
            let sz = m.size * (0.65 + e * 1.1 + self.beat * 0.4);
            let col = theme::lerp(theme::gradient(m.hue), Color32::WHITE, e * 0.5).gamma_multiply((0.25 + e * 0.75) * (1.0 - m.r * 0.55).max(0.15));
            for fold in 0..FOLDS {
                let a = fold as f32 * wedge + self.spectacle.kaleido_rot + if fold % 2 == 0 { m.angle_off } else { -m.angle_off };
                let dir = vec2(a.cos(), a.sin());
                let perp = vec2(-dir.y, dir.x);
                let center = c + dir * r;
                let pts = vec![center + dir * sz, center + perp * (sz * 0.55), center - dir * sz, center - perp * (sz * 0.55)];
                p.add(Shape::closed_line(pts, Stroke::new(1.1, col)));
            }
        }

        // Luminous sacred-geometry core star.
        let core_r = rad * (0.05 + bloom * 0.06 + self.beat * 0.04);
        let star: Vec<Pos2> = (0..FOLDS * 2)
            .map(|i| {
                let a = i as f32 * PI / FOLDS as f32 + self.spectacle.kaleido_rot * 2.0;
                let r = if i % 2 == 0 { core_r } else { core_r * 0.48 };
                c + vec2(a.cos(), a.sin()) * r
            })
            .collect();
        p.add(Shape::closed_line(star, Stroke::new(1.8, Color32::WHITE.gamma_multiply(0.85))));
    }

    // -------------------------------------------------------------------------
    // 5. TESSERACT — 4D Rotating Hypercube & Orbital Spectrum Rings
    // -------------------------------------------------------------------------
    pub(super) fn draw_tesseract(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let m = rect.width().min(rect.height());
        let scale = m * 0.42 * (1.0 + self.beat * 0.08);

        // Expanding kick shockwave rings behind the hypercube.
        for &(age, col) in &self.spectacle.tess_rings {
            let a = (1.0 - age).max(0.0).powf(1.3);
            let r = m * (0.12 + age * 0.52);
            p.circle_stroke(c, r, Stroke::new(5.0 * a, col.gamma_multiply(0.14 * a)));
            p.circle_stroke(c, r, Stroke::new(1.4, col.gamma_multiply(0.65 * a)));
        }

        // Two tilted 3D orbital spectrum rings around the tesseract.
        for ring_i in 0..2 {
            let tilt_x: f32 = if ring_i == 0 { 0.52 } else { -0.45 };
            let tilt_z: f32 = if ring_i == 0 { 0.35 } else { -0.58 };
            let spin = self.time * (if ring_i == 0 { 0.38 } else { -0.29 });
            let mut pts = Vec::with_capacity(BANDS);
            for b in 0..BANDS {
                let a = b as f32 / BANDS as f32 * TAU + spin;
                let r = 1.02 + self.bands[b] * 0.34;
                let (x0, y0, z0) = (a.cos() * r, 0.0f32, a.sin() * r);
                // Rotate around X then Z.
                let (sx, cx) = tilt_x.sin_cos();
                let (y1, z1) = (y0 * cx - z0 * sx, y0 * sx + z0 * cx);
                let (sz, cz) = tilt_z.sin_cos();
                let (x2, y2) = (x0 * cz - y1 * sz, x0 * sz + y1 * cz);
                let persp = 1.8 / (3.4 - z1);
                pts.push(pos2(c.x + x2 * scale * persp, c.y + y2 * scale * persp));
            }
            let col = if ring_i == 0 { theme::ACCENT } else { theme::ACCENT3 };
            p.add(Shape::closed_line(pts.clone(), Stroke::new(4.5, col.gamma_multiply(0.1))));
            p.add(Shape::closed_line(pts, Stroke::new(1.3, col.gamma_multiply(0.62))));
        }

        // 16 vertices of a unit 4D hypercube in [-1, 1]^4.
        let (sxw, cxw) = self.spectacle.rot_xw.sin_cos();
        let (syz, cyz) = self.spectacle.rot_yz.sin_cos();
        let (szw, czw) = self.spectacle.rot_zw.sin_cos();
        let (sxy, cxy) = self.spectacle.rot_xy.sin_cos();

        let w_dist = 2.55 - self.beat * 0.22;
        let z_dist = 3.5;

        let mut proj = [(Pos2::ZERO, 0.0f32, 0.0f32); 16]; // (screen_pos, z3, w4)
        for (v, slot) in proj.iter_mut().enumerate() {
            let mut x = if v & 1 != 0 { 1.0f32 } else { -1.0 };
            let mut y = if v & 2 != 0 { 1.0f32 } else { -1.0 };
            let mut z = if v & 4 != 0 { 1.0f32 } else { -1.0 };
            let mut w = if v & 8 != 0 { 1.0f32 } else { -1.0 };

            // 4D rotations: XW, ZW, YZ, XY.
            let (nx, nw) = (x * cxw - w * sxw, x * sxw + w * cxw);
            x = nx;
            w = nw;
            let (nz, nw) = (z * czw - w * szw, z * szw + w * czw);
            z = nz;
            w = nw;
            let (ny, nz) = (y * cyz - z * syz, y * syz + z * cyz);
            y = ny;
            z = nz;
            let (nx, ny) = (x * cxy - y * sxy, x * sxy + y * cxy);
            x = nx;
            y = ny;

            // Perspective 4D → 3D → 2D.
            let p4 = 1.65 / (w_dist - w);
            let (x3, y3, z3) = (x * p4, y * p4, z * p4);
            let p3 = 1.85 / (z_dist - z3);
            *slot = (pos2(c.x + x3 * scale * p3, c.y + y3 * scale * p3), z3, w);
        }

        // 24 square faces, depth-sorted back-to-front for lush translucent shading.
        let mut faces: Vec<([usize; 4], f32, f32, usize)> = Vec::with_capacity(24);
        let mut face_idx = 0usize;
        for a in 0..4usize {
            for b in (a + 1)..4usize {
                let rest: Vec<usize> = (0..4).filter(|&k| k != a && k != b).collect();
                for mask in 0..4usize {
                    let mut base = 0usize;
                    if mask & 1 != 0 {
                        base |= 1 << rest[0];
                    }
                    if mask & 2 != 0 {
                        base |= 1 << rest[1];
                    }
                    let vs = [base, base | (1 << a), base | (1 << a) | (1 << b), base | (1 << b)];
                    let avg_z = vs.iter().map(|&i| proj[i].1).sum::<f32>() * 0.25;
                    let avg_w = vs.iter().map(|&i| proj[i].2).sum::<f32>() * 0.25;
                    faces.push((vs, avg_z, avg_w, face_idx));
                    face_idx += 1;
                }
            }
        }
        faces.sort_by(|a, b| a.1.total_cmp(&b.1));

        let mut face_mesh = Mesh::default();
        for (vs, _z, w, fi) in faces {
            let e = self.bands[(fi * 3) % BANDS];
            let t = ((w + 1.4) / 2.8).clamp(0.0, 1.0);
            let alpha = (0.045 + e * 0.14 + self.beat * 0.04).min(0.26);
            let col = theme::gradient(t).gamma_multiply(alpha);
            let pts = [proj[vs[0]].0, proj[vs[1]].0, proj[vs[2]].0, proj[vs[3]].0];
            quad(&mut face_mesh, pts, [col; 4]);
        }
        p.add(Shape::mesh(face_mesh));

        // 32 edges (pairs differing by exactly 1 bit), each pulsing with its frequency band.
        let mut edge_i = 0usize;
        for u in 0..16usize {
            for bit in 0..4usize {
                let v = u | (1 << bit);
                if v == u {
                    continue;
                }
                let (pu, zu, wu) = proj[u];
                let (pv, zv, wv) = proj[v];
                let e = self.bands[(edge_i * 2) % BANDS];
                edge_i += 1;
                let depth = (((zu + zv) * 0.5 + 1.5) / 3.0).clamp(0.25, 1.0);
                let w_t = (((wu + wv) * 0.5 + 1.4) / 2.8).clamp(0.0, 1.0);
                let col = theme::lerp(theme::gradient(w_t), Color32::WHITE, e * 0.35);
                let width = (1.1 + e * 2.2 + self.beat * 0.9) * depth;
                p.line_segment([pu, pv], Stroke::new(width * 3.8, col.gamma_multiply(0.1 * depth)));
                p.line_segment([pu, pv], Stroke::new(width, col.gamma_multiply((0.45 + e * 0.55) * depth)));
            }
        }

        // Luminous vertex nodes.
        for (idx, &(pos, z, w)) in proj.iter().enumerate() {
            let e = self.bands[(idx * 4) % BANDS];
            let depth = ((z + 1.5) / 3.0).clamp(0.3, 1.0);
            let col = theme::gradient(((w + 1.4) / 2.8).clamp(0.0, 1.0));
            let r = (2.2 + e * 3.2 + self.beat * 1.4) * depth;
            p.circle_filled(pos, r * 2.1, col.gamma_multiply(0.22 * depth));
            p.circle_filled(pos, r, theme::lerp(col, Color32::WHITE, 0.55).gamma_multiply(0.95 * depth));
        }
    }

    // -------------------------------------------------------------------------
    // 6. FLOW FIELD — Silky Luminous Curl-Field Ribbons
    // -------------------------------------------------------------------------
    pub(super) fn draw_flow_field(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let half = rect.size() * 0.5;
        let to_pos = |v: Vec2| pos2(c.x + v.x * half.x, c.y + v.y * half.y);

        // Soft ambient radial glow in the center that breathes with bass.
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        for i in 0..5 {
            let f = i as f32 / 5.0;
            p.circle_filled(
                c,
                rect.width().min(rect.height()) * (0.12 + f * 0.38) * (1.0 + self.beat * 0.2),
                theme::ACCENT2.gamma_multiply((0.025 + bass * 0.04) * (1.0 - f)),
            );
        }

        let mut pts = Vec::with_capacity(TRAIL_LEN);
        for fp in &self.spectacle.flow {
            if fp.len < 2 {
                continue;
            }
            pts.clear();
            // Oldest to newest.
            let start = (fp.head + TRAIL_LEN + 1 - fp.len) % TRAIL_LEN;
            for k in 0..fp.len {
                pts.push(to_pos(fp.trail[(start + k) % TRAIL_LEN]));
            }
            let e = self.bands[fp.band];
            let life_f = (fp.life / fp.max_life).clamp(0.0, 1.0);
            let life_env = (life_f * 5.0).min(1.0) * ((1.0 - life_f) * 5.0).min(1.0);
            let head_pos = fp.trail[fp.head];
            let hue = ((fp.band as f32 / (BANDS - 1) as f32) * 0.7 + (head_pos.x * 0.25 + 0.25) + fp.hue_off + self.time * 0.03).rem_euclid(1.0);
            let tri_hue = (hue * 2.0 - 1.0).abs();
            let base_col = theme::gradient(tri_hue);
            let alpha = (0.22 + e * 0.78) * life_env;
            let w = 1.0 + e * 2.4 + self.beat * 0.6;

            // Soft outer neon silk glow.
            p.add(Shape::line(pts.clone(), Stroke::new(w * 3.4, base_col.gamma_multiply(0.12 * alpha))));
            // Crisp luminous ribbon body.
            p.add(Shape::line(pts.clone(), Stroke::new(w, theme::lerp(base_col, Color32::WHITE, e * 0.35).gamma_multiply(0.85 * alpha))));
            // Bright head spark.
            if let Some(&tip) = pts.last() {
                p.circle_filled(tip, w * 0.85, Color32::WHITE.gamma_multiply(0.75 * alpha));
            }
        }
    }
}
