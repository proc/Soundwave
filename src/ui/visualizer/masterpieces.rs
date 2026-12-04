//! Six showcase visualizers pushing pure-egui real-time rendering to the limit:
//!
//! - **Jellyfish:** bioluminescent deep-sea medusae with spring-pulsed translucent bells,
//!   underwater caustic shafts, and wave-propagating spectrum tentacles.
//! - **Julia Fractal:** real-time smooth-colored Julia set fractal morphing continuously along
//!   the Mandelbrot cardioid boundary in sync with bass, mids, and kicks.
//! - **Chronosphere:** 3D gimbaled arcane astrolabe and celestial orrery with carved spectrum
//!   rings, rotating sacred-geometry crystal, and orbiting planets.
//! - **Ferrofluid:** gleaming obsidian liquid-metal sphere erupting into iridescent magnetic
//!   spikes with detached droplets that leap outward on kicks and snap back.
//! - **Laser Show:** volumetric arena laser fans, liquid-sky planes, drifting concert haze, and a
//!   central crystal prism refracting a spectral rainbow fan.
//! - **Supernova:** spinning twin-beam pulsar neutron star inside an expanding shockwave remnant
//!   and a living 3D cosmic web with starlight pulses racing along its filaments.

use std::f32::consts::PI;

use super::*;

const JULIA_W: usize = 160;
const JULIA_H: usize = 90;
const JULIA_MAX_ITER: u32 = 30;

const PLANKTON: usize = 65;
const FERRO_DROPS: usize = 48;
const LASER_GLINTS: usize = 55;
const WEB_NODES: usize = 84;
const MAX_WEB_PULSES: usize = 48;
const MAX_CAT_BURSTS: usize = 90;

struct CatBurst {
    pos: Vec2,
    vel: Vec2,
    rot: f32,
    spin: f32,
    life: f32,
    max_life: f32,
    size: f32,
    hue: f32,
    is_paw: bool,
}

struct Plankton {
    pos: Vec2,
    speed: f32,
    size: f32,
    phase: f32,
    hue: f32,
}

struct FerroDrop {
    angle: f32,
    dist: f32,
    vel: f32,
    size: f32,
    band: usize,
}

struct WebNode {
    pos: [f32; 3],
    vel: [f32; 3],
    band: usize,
    size: f32,
    phase: f32,
}

struct WebPulse {
    a: usize,
    b: usize,
    t: f32,
    speed: f32,
    color: Color32,
}

pub(super) struct Masterpieces {
    // Jellyfish
    plankton: Vec<Plankton>,
    jelly_pulse: f32,
    jelly_vel: f32,
    jelly_wave: f32,

    // Julia Fractal
    julia_tex: Option<TextureHandle>,
    julia_buf: Vec<Color32>,
    julia_theta: f32,
    julia_hue: f32,
    julia_zoom: f32,

    // Chronosphere
    chrono_angles: [f32; 5],
    chrono_pulse: f32,

    // Ferrofluid
    ferro_phase: f32,
    ferro_drops: Vec<FerroDrop>,

    // Laser Show
    laser_phase: f32,
    laser_mode: f32,
    laser_strobe: f32,
    laser_glints: Vec<(Vec2, f32, f32)>,

    // Supernova
    pulsar_spin: f32,
    web_rot: f32,
    web_nodes: Vec<WebNode>,
    web_pulses: Vec<WebPulse>,
    nova_waves: Vec<(f32, Color32)>,

    // Cosmic Cat
    cat_vortex: f32,
    cat_bob: f32,
    cat_bob_vel: f32,
    cat_tilt: f32,
    cat_laser: f32,
    cat_ear_l: f32,
    cat_ear_r: f32,
    cat_pounce: f32,
    cat_vocal: f32,
    cat_vocal_avg: f32,
    cat_vowel: f32,
    cat_bursts: Vec<CatBurst>,
}

impl Masterpieces {
    pub(super) fn new() -> Self {
        Self {
            plankton: Vec::with_capacity(PLANKTON),
            jelly_pulse: 0.0,
            jelly_vel: 0.0,
            jelly_wave: 0.0,

            julia_tex: None,
            julia_buf: vec![Color32::BLACK; JULIA_W * JULIA_H],
            julia_theta: 0.4,
            julia_hue: 0.0,
            julia_zoom: 1.0,

            chrono_angles: [0.0, 1.1, 2.3, 0.7, 3.5],
            chrono_pulse: 0.0,

            ferro_phase: 0.0,
            ferro_drops: Vec::with_capacity(FERRO_DROPS),

            laser_phase: 0.0,
            laser_mode: 0.0,
            laser_strobe: 0.0,
            laser_glints: Vec::with_capacity(LASER_GLINTS),

            pulsar_spin: 0.0,
            web_rot: 0.0,
            web_nodes: Vec::with_capacity(WEB_NODES),
            web_pulses: Vec::with_capacity(MAX_WEB_PULSES),
            nova_waves: Vec::with_capacity(8),

            cat_vortex: 0.0,
            cat_bob: 0.0,
            cat_bob_vel: 0.0,
            cat_tilt: 0.0,
            cat_laser: 0.0,
            cat_ear_l: 0.0,
            cat_ear_r: 0.0,
            cat_pounce: 0.0,
            cat_vocal: 0.0,
            cat_vocal_avg: 0.0,
            cat_vowel: 0.5,
            cat_bursts: Vec::with_capacity(MAX_CAT_BURSTS),
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.web_pulses.is_empty()
            && self.nova_waves.is_empty()
            && self.cat_bursts.is_empty()
            && self.laser_strobe < 0.01
            && self.chrono_pulse < 0.01
            && self.jelly_pulse.abs() < 0.01
            && self.cat_laser < 0.01
    }
}

/// Iridescent cosine palette (Inigo Quilez style) for silky, band-free fractal coloring.
fn cosine_palette(t: f32, shift: f32) -> Color32 {
    let x = TAU * (t + shift);
    let r = (0.5 + 0.5 * (x + 0.0).cos()).clamp(0.0, 1.0);
    let g = (0.5 + 0.5 * (x + 2.09).cos()).clamp(0.0, 1.0);
    let b = (0.5 + 0.5 * (x + 4.18).cos()).clamp(0.0, 1.0);
    // Bias toward vibrant electric cyan/violet/magenta/gold.
    Color32::from_rgb(
        (r.powf(0.85) * 255.0) as u8,
        (g.powf(0.95) * 245.0) as u8,
        ((0.15 + b * 0.85).powf(0.8) * 255.0) as u8,
    )
}

/// 3D rotation around X, Y, then Z axes.
fn rot3(p: [f32; 3], ax: f32, ay: f32, az: f32) -> [f32; 3] {
    let (sx, cx) = ax.sin_cos();
    let (y1, z1) = (p[1] * cx - p[2] * sx, p[1] * sx + p[2] * cx);
    let (sy, cy) = ay.sin_cos();
    let (x2, z2) = (p[0] * cy + z1 * sy, -p[0] * sy + z1 * cy);
    let (sz, cz) = az.sin_cos();
    [x2 * cz - y1 * sz, x2 * sz + y1 * cz, z2]
}

fn spectrum_rainbow(u: f32) -> Color32 {
    const COLORS: [[u8; 3]; 7] = [
        [255, 65, 108],  // hot coral-red
        [255, 154, 60],  // solar orange
        [254, 240, 118], // laser gold
        [52, 232, 158],  // neon emerald
        [34, 211, 238],  // electric cyan
        [139, 92, 246],  // ultraviolet
        [236, 72, 153],  // magenta
    ];
    let f = u.rem_euclid(1.0) * (COLORS.len() - 1) as f32;
    let i = (f.floor() as usize).min(COLORS.len() - 2);
    let t = f - i as f32;
    let c0 = COLORS[i];
    let c1 = COLORS[i + 1];
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    Color32::from_rgb(m(c0[0], c1[0]), m(c0[1], c1[1]), m(c0[2], c1[2]))
}

impl Visualizer {
    pub(super) fn seed_masterpieces(&mut self) {
        for _ in 0..PLANKTON {
            let p = vec2(self.rand(), self.rand());
            let speed = 0.015 + self.rand() * 0.04;
            let size = 1.0 + self.rand() * 2.2;
            let phase = self.rand() * TAU;
            let hue = self.rand();
            self.masterpieces.plankton.push(Plankton { pos: p, speed, size, phase, hue });
        }

        for i in 0..FERRO_DROPS {
            let angle = (i as f32 / FERRO_DROPS as f32) * TAU + self.rand() * 0.1;
            let size = 2.0 + self.rand() * 4.5;
            let band = (i * BANDS / FERRO_DROPS).min(BANDS - 1);
            self.masterpieces.ferro_drops.push(FerroDrop { angle, dist: 0.92, vel: 0.0, size, band });
        }

        for _ in 0..LASER_GLINTS {
            let pos = vec2(self.rand(), self.rand());
            let phase = self.rand() * TAU;
            let hue = self.rand();
            self.masterpieces.laser_glints.push((pos, phase, hue));
        }

        // Distribute 3D cosmic web nodes roughly on a thick spherical shell.
        for i in 0..WEB_NODES {
            let u = self.rand() * 2.0 - 1.0;
            let theta = self.rand() * TAU;
            let s = (1.0 - u * u).max(0.0).sqrt();
            let r = 0.45 + self.rand().powf(0.7) * 0.95;
            let pos = [s * theta.cos() * r, u * r, s * theta.sin() * r];
            let vel = [(self.rand() - 0.5) * 0.18, (self.rand() - 0.5) * 0.18, (self.rand() - 0.5) * 0.18];
            let band = (i * BANDS / WEB_NODES).min(BANDS - 1);
            let size = 1.4 + self.rand() * 2.4;
            let phase = self.rand() * TAU;
            self.masterpieces.web_nodes.push(WebNode { pos, vel, band, size, phase });
        }
    }

    pub(super) fn step_masterpieces(&mut self, dt: f32, kicked: bool) {
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let mids = self.bands[16..42].iter().sum::<f32>() / 26.0;
        let highs = self.bands[48..].iter().sum::<f32>() / (BANDS - 48) as f32;

        // 1. Jellyfish spring bell pulse & rising plankton.
        if kicked {
            self.masterpieces.jelly_vel += 4.5;
        }
        let spring = -28.0 * self.masterpieces.jelly_pulse - 5.2 * self.masterpieces.jelly_vel;
        self.masterpieces.jelly_vel += spring * dt;
        self.masterpieces.jelly_pulse = (self.masterpieces.jelly_pulse + self.masterpieces.jelly_vel * dt).clamp(-0.6, 1.2);
        self.masterpieces.jelly_wave += dt * (2.6 + self.level * 5.0 + self.beat * 3.0);
        for pl in &mut self.masterpieces.plankton {
            pl.pos.y -= pl.speed * dt * (1.0 + self.level * 2.0);
            if pl.pos.y < -0.05 {
                pl.pos.y = 1.05;
            }
        }

        // 2. Julia Fractal parameters smoothly orbiting the Mandelbrot cardioid.
        self.masterpieces.julia_theta += dt * (0.16 + mids * 0.55 + self.beat * 0.35);
        self.masterpieces.julia_hue = (self.masterpieces.julia_hue + dt * (0.04 + highs * 0.16)).rem_euclid(1.0);
        let target_zoom = 1.0 + bass * 0.28 + self.beat * 0.16;
        self.masterpieces.julia_zoom += (target_zoom - self.masterpieces.julia_zoom) * (dt * 5.0).min(1.0);

        // 3. Chronosphere 3D gimbal rotations.
        let c_spd = 1.0 + self.level * 2.2 + self.beat * 1.8;
        let rates = [0.22, -0.34, 0.48, -0.62, 0.85];
        for (ang, rate) in self.masterpieces.chrono_angles.iter_mut().zip(rates) {
            *ang += dt * rate * c_spd;
        }
        if kicked {
            self.masterpieces.chrono_pulse = 1.0;
        } else {
            self.masterpieces.chrono_pulse = (self.masterpieces.chrono_pulse - dt * 2.5).max(0.0);
        }

        // 4. Ferrofluid magnetic poles & leaping droplets.
        self.masterpieces.ferro_phase += dt * (0.75 + self.level * 2.5 + self.beat * 1.4);
        for d in &mut self.masterpieces.ferro_drops {
            let e = self.bands[d.band];
            if kicked && e > 0.35 && d.dist < 1.08 {
                d.vel = 0.85 + e * 1.4;
            }
            // Magnetic attraction pulls droplets back to the liquid core.
            let pull = -4.2 * (d.dist - 0.92);
            d.vel += pull * dt;
            d.vel *= (1.0 - dt * 2.4).max(0.0);
            d.dist = (d.dist + d.vel * dt).clamp(0.90, 2.05);
            d.angle = (d.angle + dt * (0.12 + e * 0.35)) % TAU;
        }

        // 5. Laser Show sweep & strobe.
        self.masterpieces.laser_phase += dt * (0.85 + self.level * 2.4 + self.beat * 1.5);
        self.masterpieces.laser_mode += dt * 0.18;
        if kicked {
            self.masterpieces.laser_strobe = 1.0;
        } else {
            self.masterpieces.laser_strobe = (self.masterpieces.laser_strobe - dt * 4.2).max(0.0);
        }

        // 6. Supernova pulsar, shockwaves & 3D cosmic web.
        self.masterpieces.pulsar_spin += dt * (1.8 + self.level * 3.8 + self.beat * 3.5);
        self.masterpieces.web_rot += dt * (0.16 + mids * 0.45);
        if kicked && self.masterpieces.nova_waves.len() < 7 {
            let col = theme::gradient(self.rand());
            self.masterpieces.nova_waves.push((0.0, col));
        }
        for w in &mut self.masterpieces.nova_waves {
            w.0 += dt * 0.72;
        }
        self.masterpieces.nova_waves.retain(|w| w.0 < 1.0);

        // Gently drift cosmic web nodes inside a spherical shell [0.42, 1.45].
        let drift = dt * (0.4 + self.level * 1.2);
        for n in &mut self.masterpieces.web_nodes {
            n.pos[0] += n.vel[0] * drift;
            n.pos[1] += n.vel[1] * drift;
            n.pos[2] += n.vel[2] * drift;
            let r = (n.pos[0] * n.pos[0] + n.pos[1] * n.pos[1] + n.pos[2] * n.pos[2]).sqrt().max(1e-4);
            if r > 1.45 || r < 0.42 {
                let target = r.clamp(0.45, 1.40);
                let s = target / r;
                n.pos[0] *= s;
                n.pos[1] *= s;
                n.pos[2] *= s;
                n.vel[0] = -n.vel[0];
                n.vel[1] = -n.vel[1];
                n.vel[2] = -n.vel[2];
            }
        }
        // Spawn starlight pulses racing along close cosmic web edges on kicks.
        if kicked && self.masterpieces.web_pulses.len() < MAX_WEB_PULSES {
            for _ in 0..5 {
                if self.masterpieces.web_pulses.len() >= MAX_WEB_PULSES {
                    break;
                }
                let a = ((self.rand() * WEB_NODES as f32) as usize).min(WEB_NODES - 1);
                let pa = self.masterpieces.web_nodes[a].pos;
                // Find a nearby partner node.
                let mut best = None;
                let mut best_d2 = 0.55f32;
                for (b, nb) in self.masterpieces.web_nodes.iter().enumerate() {
                    if b == a {
                        continue;
                    }
                    let dx = pa[0] - nb.pos[0];
                    let dy = pa[1] - nb.pos[1];
                    let dz = pa[2] - nb.pos[2];
                    let d2 = dx * dx + dy * dy + dz * dz;
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best = Some(b);
                    }
                }
                if let Some(b) = best {
                    let col = theme::gradient(self.rand());
                    let speed = 1.6 + self.rand() * 1.6;
                    self.masterpieces.web_pulses.push(WebPulse { a, b, t: 0.0, speed, color: col });
                }
            }
        }
        for wp in &mut self.masterpieces.web_pulses {
            wp.t += wp.speed * dt;
        }
        self.masterpieces.web_pulses.retain(|wp| wp.t < 1.0);

        // 7. Cosmic Cat: vortex spin, head-bob spring, laser eyes & paw/star bursts.
        self.masterpieces.cat_vortex += dt * (0.45 + self.level * 2.4 + self.beat * 1.8);
        if kicked {
            self.masterpieces.cat_bob_vel += 5.8;
            self.masterpieces.cat_laser = 1.0;
            self.masterpieces.cat_tilt = if self.rand() < 0.5 { 0.16 } else { -0.16 };
            // Explode glowing paw prints & stars outward!
            for i in 0..8 {
                if self.masterpieces.cat_bursts.len() >= MAX_CAT_BURSTS {
                    break;
                }
                let ang = self.rand() * TAU;
                let spd = 0.45 + self.rand() * 0.75;
                let ml = 0.9 + self.rand() * 0.9;
                let spin = (self.rand() - 0.5) * 6.0;
                let size = 0.65 + self.rand() * 0.85;
                let rot = self.rand() * TAU;
                let hue = self.rand();
                self.masterpieces.cat_bursts.push(CatBurst {
                    pos: vec2(ang.cos(), ang.sin()) * 0.16,
                    vel: vec2(ang.cos(), ang.sin()) * spd,
                    rot,
                    spin,
                    life: ml,
                    max_life: ml,
                    size,
                    hue,
                    is_paw: i % 2 == 0,
                });
            }
        } else {
            self.masterpieces.cat_laser = (self.masterpieces.cat_laser - dt * 2.2).max(0.0);
        }
        let cat_spring = -42.0 * self.masterpieces.cat_bob - 6.5 * self.masterpieces.cat_bob_vel;
        self.masterpieces.cat_bob_vel += cat_spring * dt;
        self.masterpieces.cat_bob = (self.masterpieces.cat_bob + self.masterpieces.cat_bob_vel * dt).clamp(-0.5, 1.0);
        self.masterpieces.cat_tilt *= (1.0 - dt * 5.0).max(0.0);
        // Ear twitches on treble hits.
        if highs > 0.38 {
            if self.rand() < 0.25 {
                self.masterpieces.cat_ear_l = 1.0;
            }
            if self.rand() < 0.25 {
                self.masterpieces.cat_ear_r = 1.0;
            }
        }
        self.masterpieces.cat_ear_l = (self.masterpieces.cat_ear_l - dt * 6.0).max(0.0);
        self.masterpieces.cat_ear_r = (self.masterpieces.cat_ear_r - dt * 6.0).max(0.0);

        // Pose energy: 0 = relaxed lazy-loaf (curled tucked paws, tall ears),
        // 1 = coiled pounce crouch + flattened "airplane" ear-back threat on heavy bass/kicks.
        let pounce_target = (bass * 0.95 + self.beat * 0.75 + self.level * 0.45 - 0.25).clamp(0.0, 1.0);
        let p_rate = if pounce_target > self.masterpieces.cat_pounce { 9.0 } else { 2.8 };
        self.masterpieces.cat_pounce += (pounce_target - self.masterpieces.cat_pounce) * (dt * p_rate).min(1.0);

        // Vocal lip-sync: isolate human vocal formants (~300 Hz–3 kHz, bands 27..52) and
        // contrast against bass/cymbals so kicks don't trigger mouth movement.
        let v_low = self.bands[27..39].iter().sum::<f32>() / 12.0; // ~300–900 Hz (F1 / warm vowels)
        let v_high = self.bands[39..52].iter().sum::<f32>() / 13.0; // ~900–3000 Hz (F2–F3 / vocal presence)
        let vocal_raw = v_low * 0.45 + v_high * 0.55;
        // Track a slow adaptive floor so syllables & phrasing pop cleanly above instrumental bed.
        self.masterpieces.cat_vocal_avg += (vocal_raw - self.masterpieces.cat_vocal_avg) * (dt * 1.4).min(1.0);
        let vocal_prom = ((vocal_raw - self.masterpieces.cat_vocal_avg * 0.72) * 3.4).clamp(0.0, 1.0);
        let vocal_target = if vocal_raw > 0.14 { vocal_prom.max((vocal_raw - 0.28).max(0.0) * 1.6).min(1.0) } else { 0.0 };
        let v_rate = if vocal_target > self.masterpieces.cat_vocal { 26.0 } else { 14.0 };
        self.masterpieces.cat_vocal += (vocal_target - self.masterpieces.cat_vocal) * (dt * v_rate).min(1.0);
        // Vowel brightness (0 = round "ooo", 1 = wide "eee/ahh") from high vs low vocal formants.
        let vowel_target = (v_high / (v_low + v_high + 1e-4)).clamp(0.0, 1.0);
        self.masterpieces.cat_vowel += (vowel_target - self.masterpieces.cat_vowel) * (dt * 14.0).min(1.0);
        for cb in &mut self.masterpieces.cat_bursts {
            cb.pos += cb.vel * dt * (1.0 + self.beat * 1.4);
            cb.rot += cb.spin * dt;
            cb.life -= dt;
        }
        self.masterpieces.cat_bursts.retain(|cb| cb.life > 0.0 && cb.pos.length() < 1.8);
    }

    // =========================================================================
    // 1. JELLYFISH — Bioluminescent Deep-Sea Medusae
    // =========================================================================
    pub(super) fn draw_jellyfish(&self, p: &Painter, rect: Rect) {
        let (w, h) = (rect.width(), rect.height());
        let t = self.time;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;

        // Deep abyssal ocean gradient backdrop.
        let mut bg = Mesh::default();
        gradient_rect(
            &mut bg,
            rect,
            Color32::from_rgba_unmultiplied(6, 22, 44, 240),
            Color32::from_rgba_unmultiplied(4, 5, 16, 250),
        );
        p.add(Shape::mesh(bg));

        // Shimmering underwater caustic light shafts from the surface.
        let mut shafts = Mesh::default();
        for i in 0..6 {
            let fi = i as f32;
            let x_top = rect.left() + w * ((0.12 + fi * 0.16 + (t * 0.14 + fi * 1.3).sin() * 0.05).clamp(0.0, 1.0));
            let spread = w * (0.04 + 0.02 * (t * 0.3 + fi).sin().abs());
            let sway = w * 0.12;
            let alpha = (0.03 + bass * 0.045) * (0.6 + 0.4 * (t * 0.7 + fi * 1.9).sin());
            let top_c = theme::ACCENT.gamma_multiply(alpha.max(0.0));
            quad(
                &mut shafts,
                [
                    pos2(x_top - spread * 0.5, rect.top()),
                    pos2(x_top + spread * 0.5, rect.top()),
                    pos2(x_top + sway + spread * 1.6, rect.bottom()),
                    pos2(x_top + sway - spread * 1.6, rect.bottom()),
                ],
                [top_c, top_c, Color32::TRANSPARENT, Color32::TRANSPARENT],
            );
        }
        p.add(Shape::mesh(shafts));

        // Drifting bioluminescent plankton.
        for pl in &self.masterpieces.plankton {
            let x = rect.left() + (pl.pos.x + (t * 0.6 + pl.phase).sin() * 0.015) * w;
            let y = rect.top() + pl.pos.y * h;
            let tw = (0.3 + 0.45 * (t * 2.2 + pl.phase).sin()).clamp(0.05, 0.85);
            let col = theme::gradient(pl.hue).gamma_multiply(tw);
            p.circle_filled(pos2(x, y), pl.size * 2.2, col.gamma_multiply(0.2));
            p.circle_filled(pos2(x, y), pl.size * 0.7, theme::lerp(col, Color32::WHITE, 0.5));
        }

        // Draw 3 medusae: two background companions first, then the large central royal medusa.
        let medusae: [(f32, f32, f32, f32, Color32, Color32); 3] = [
            (0.22, 0.44, 0.56, 1.8, theme::ACCENT2, theme::ACCENT),
            (0.79, 0.40, 0.50, 3.6, theme::ACCENT3, theme::ACCENT2),
            (0.50, 0.36, 1.00, 0.0, theme::ACCENT, theme::ACCENT3),
        ];

        let min_dim = w.min(h);
        for (mx, my, scale, phase, col_a, col_b) in medusae {
            let pulse = (self.masterpieces.jelly_pulse * 0.65 + (t * 1.45 + phase).sin() * 0.16).clamp(-0.35, 0.85);
            let bob_x = (t * 0.42 + phase).sin() * min_dim * 0.04 * scale;
            let bob_y = (t * 0.65 + phase * 1.3).cos() * min_dim * 0.035 * scale - pulse * min_dim * 0.03 * scale;
            let center = pos2(rect.left() + mx * w + bob_x, rect.top() + my * h + bob_y);

            let rx = min_dim * 0.165 * scale * (1.0 - pulse * 0.18 + bass * 0.08);
            let ry = min_dim * 0.135 * scale * (1.0 + pulse * 0.22 + bass * 0.06);

            // Soft ambient bioluminescent halo around the bell.
            for i in 0..6 {
                let f = i as f32 / 6.0;
                p.circle_filled(
                    center,
                    rx * (0.9 + f * 0.85),
                    theme::lerp(col_a, col_b, f).gamma_multiply(((0.06 + bass * 0.08) * (1.0 - f)).max(0.0)),
                );
            }

            // 1. Trailing wave-propagating spectrum tentacles (drawn behind the bell).
            const TENTACLES: usize = 12;
            const SEGMENTS: usize = 22;
            let tentacle_len = h * 0.46 * scale;
            for ti in 0..TENTACLES {
                let u = ti as f32 / (TENTACLES - 1) as f32;
                let attach_x = center.x + (u * 2.0 - 1.0) * rx * 0.86;
                let attach_y = center.y + ry * 0.16 + ((u - 0.5).abs() * 0.18) * ry;
                let band_base = (ti * (BANDS / TENTACLES)).min(BANDS - 1);
                let mut pts = Vec::with_capacity(SEGMENTS);
                for s in 0..SEGMENTS {
                    let sf = s as f32 / (SEGMENTS - 1) as f32;
                    let bi = (band_base + s * 2) % BANDS;
                    let e = self.bands[bi];
                    let sway = (sf * 5.2 - self.masterpieces.jelly_wave + ti as f32 * 0.7 + phase).sin()
                        * rx
                        * (0.14 + sf * 0.36)
                        * (1.0 + e * 0.8);
                    let drift = (u - 0.5) * rx * 0.35 * sf;
                    pts.push(pos2(attach_x + sway + drift, attach_y + sf * tentacle_len * (0.78 + 0.22 * (ti % 3) as f32 * 0.5)));
                }
                let e_avg = self.bands[band_base];
                let col = theme::lerp(col_a, col_b, u);
                let glow_a = (0.12 + e_avg * 0.25).clamp(0.0, 0.5);
                let core_a = (0.35 + e_avg * 0.65).clamp(0.0, 1.0);
                p.add(Shape::line(pts.clone(), Stroke::new(5.5 * scale, col.gamma_multiply(glow_a))));
                p.add(Shape::line(pts.clone(), Stroke::new((1.2 + e_avg * 1.4) * scale, theme::lerp(col, Color32::WHITE, 0.35).gamma_multiply(core_a))));
                // Bioluminescent bead pulses traveling down the tentacle.
                let bead_idx = (((self.masterpieces.jelly_wave * 2.4 + ti as f32 * 3.1) as usize) % (SEGMENTS - 1)).max(1);
                p.circle_filled(pts[bead_idx], (2.2 + e_avg * 2.6) * scale, Color32::WHITE.gamma_multiply(0.85));
            }

            // 2. Sculpted translucent bell dome (vertex-colored radial Mesh).
            const DOME_N: usize = 36;
            let mut dome = Mesh::default();
            let apex = pos2(center.x, center.y - ry * 0.25);
            let apex_col = theme::lerp(col_a, Color32::WHITE, 0.35).gamma_multiply(0.28 + bass * 0.25);
            let mut rim_pts = Vec::with_capacity(DOME_N + 1);
            for i in 0..=DOME_N {
                let u = i as f32 / DOME_N as f32;
                let a = PI * (1.0 + u); // PI (left) -> TAU (right) across top dome
                let ruffle = 1.0 + 0.045 * (u * 16.0 * PI + t * 3.0).sin();
                let b = ((u * (BANDS - 1) as f32) as usize).min(BANDS - 1);
                let e = self.bands[b];
                let px = center.x + a.cos() * rx * ruffle;
                let py = center.y + a.sin() * ry * (1.0 + e * 0.14);
                rim_pts.push(pos2(px, py));
            }
            for i in 0..DOME_N {
                let u0 = i as f32 / DOME_N as f32;
                let u1 = (i + 1) as f32 / DOME_N as f32;
                let c0 = theme::lerp(col_a, col_b, u0).gamma_multiply(0.52 + self.beat * 0.28);
                let c1 = theme::lerp(col_a, col_b, u1).gamma_multiply(0.52 + self.beat * 0.28);
                let idx = dome.vertices.len() as u32;
                dome.colored_vertex(apex, apex_col);
                dome.colored_vertex(rim_pts[i], c0);
                dome.colored_vertex(rim_pts[i + 1], c1);
                dome.add_triangle(idx, idx + 1, idx + 2);
            }
            // Lower bell underside scallop closing the dome.
            let mut skirt = Vec::with_capacity(DOME_N + 1);
            for i in 0..=DOME_N {
                let u = i as f32 / DOME_N as f32;
                let x = center.x + (u * 2.0 - 1.0) * rx;
                let wave = (u * 8.0 * PI + t * 3.5 + phase).sin() * ry * 0.08;
                let y = center.y + ry * 0.18 * (u * PI).sin() + wave;
                skirt.push(pos2(x, y));
            }
            p.add(Shape::mesh(dome));
            p.add(Shape::line(rim_pts.clone(), Stroke::new(5.0 * scale, col_a.gamma_multiply(0.22))));
            p.add(Shape::line(rim_pts, Stroke::new(1.8 * scale, theme::lerp(col_a, Color32::WHITE, 0.55).gamma_multiply(0.9))));
            p.add(Shape::line(skirt.clone(), Stroke::new(4.0 * scale, col_b.gamma_multiply(0.25))));
            p.add(Shape::line(skirt, Stroke::new(1.5 * scale, theme::lerp(col_b, Color32::WHITE, 0.5).gamma_multiply(0.85))));

            // 3. Glowing internal radial organs inside the translucent bell.
            for k in 0..4 {
                let a = (k as f32 - 1.5) * 0.42;
                let organ_c = pos2(center.x + a * rx * 0.42, center.y - ry * 0.38);
                let e = self.bands[(k * 12 + 8) % BANDS];
                p.circle_filled(organ_c, rx * (0.09 + e * 0.07), theme::lerp(col_b, Color32::WHITE, 0.45).gamma_multiply(0.35 + e * 0.5));
            }
        }
    }

    // =========================================================================
    // 2. JULIA FRACTAL — Real-Time Audio-Morphing Escape-Time Fractal
    // =========================================================================
    pub(super) fn draw_julia(&mut self, p: &Painter, rect: Rect) {
        let th = self.masterpieces.julia_theta;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let highs = self.bands[48..].iter().sum::<f32>() / (BANDS - 48) as f32;

        // Orbit the sweet-spot boundary around the Mandelbrot cardioid: dramatic spirals & dendrites.
        let radius = 0.765 + 0.032 * (th * 1.7).sin() + bass * 0.025;
        let cr = radius * th.cos();
        let ci = radius * th.sin();

        let aspect = (rect.width() / rect.height().max(1.0)).clamp(0.5, 3.0);
        let scale = 1.48 / self.masterpieces.julia_zoom;
        let hue_shift = self.masterpieces.julia_hue;
        let inv_w = 1.0 / (JULIA_W - 1) as f32;
        let inv_h = 1.0 / (JULIA_H - 1) as f32;
        let rot = th * 0.22;
        let (rs, rc) = rot.sin_cos();

        for y in 0..JULIA_H {
            let uy = (y as f32 * inv_h * 2.0 - 1.0) * scale;
            let row_off = y * JULIA_W;
            for x in 0..JULIA_W {
                let ux = (x as f32 * inv_w * 2.0 - 1.0) * aspect * scale;
                let mut zr = ux * rc - uy * rs;
                let mut zi = ux * rs + uy * rc;

                let mut iter = 0u32;
                let mut mag2 = zr * zr + zi * zi;
                while iter < JULIA_MAX_ITER && mag2 < 16.0 {
                    let nzr = zr * zr - zi * zi + cr;
                    zi = 2.0 * zr * zi + ci;
                    zr = nzr;
                    mag2 = zr * zr + zi * zi;
                    iter += 1;
                }

                let col = if iter == JULIA_MAX_ITER {
                    // Velvet-deep interior glowing softly with trapped orbit magnitude.
                    let inner = (1.0 - (mag2 * 0.25).clamp(0.0, 1.0)) * (0.18 + bass * 0.35);
                    theme::lerp(Color32::from_rgb(5, 6, 16), theme::ACCENT2, inner)
                } else {
                    // Smooth continuous coloring (zero banding).
                    let smooth = iter as f32 + 1.0 - mag2.sqrt().max(1.0001).ln().max(1e-4).ln() / 2.0f32.ln();
                    let t = (smooth / JULIA_MAX_ITER as f32).clamp(0.0, 1.0);
                    let base = cosine_palette(t * 1.45, hue_shift);
                    // Brighten filament boundaries with treble & kicks.
                    let edge_boost = (t.powf(2.2) * (0.45 + highs * 0.65 + self.beat * 0.5)).clamp(0.0, 1.0);
                    let col = theme::lerp(base, Color32::WHITE, edge_boost);
                    let lum = (0.15 + t.sqrt() * 0.95).clamp(0.0, 1.0);
                    col.gamma_multiply(lum)
                };
                self.masterpieces.julia_buf[row_off + x] = col;
            }
        }

        let img = ColorImage::new([JULIA_W, JULIA_H], self.masterpieces.julia_buf.clone());
        match &mut self.masterpieces.julia_tex {
            Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
            None => self.masterpieces.julia_tex = Some(p.ctx().load_texture("julia_viz", img, egui::TextureOptions::LINEAR)),
        }
        if let Some(tex) = &self.masterpieces.julia_tex {
            p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }

        // Subtle luminous kick halo framing the fractal core.
        if self.beat > 0.02 {
            let c = rect.center();
            let r = rect.width().min(rect.height()) * (0.18 + (1.0 - self.beat) * 0.35);
            p.circle_stroke(c, r, Stroke::new(2.0, Color32::WHITE.gamma_multiply(self.beat * 0.45)));
        }
    }

    // =========================================================================
    // 3. CHRONOSPHERE — 3D Gimbaled Arcane Astrolabe & Celestial Orrery
    // =========================================================================
    pub(super) fn draw_chronosphere(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let m = rect.width().min(rect.height());
        let scale = m * 0.44;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let pulse = self.masterpieces.chrono_pulse;

        // Subtle deep-space background stars.
        for (uv, phase) in self.scenes.sky.iter().take(100) {
            let a = (0.2 + 0.25 * (self.time * 1.5 + phase).sin()).clamp(0.05, 0.55);
            p.circle_filled(pos2(rect.left() + uv.x * rect.width(), rect.top() + uv.y * rect.height()), 0.85, Color32::WHITE.gamma_multiply(a));
        }

        let proj = |pt: [f32; 3]| -> (Pos2, f32) {
            let persp = 2.6 / (3.8 - pt[2]);
            (pos2(c.x + pt[0] * scale * persp, c.y + pt[1] * scale * persp), persp)
        };

        // 5 concentric 3D gimbaled arcane astrolabe rings with carved spectrum spikes.
        let gold = Color32::from_rgb(252, 211, 112);
        let ring_specs: [(f32, usize, Color32, [f32; 3]); 5] = [
            (1.06, 0, gold, [0.42, self.masterpieces.chrono_angles[0], 0.18]),
            (0.88, 1, theme::ACCENT, [self.masterpieces.chrono_angles[1], 0.55, -0.35]),
            (0.70, 2, theme::ACCENT2, [-0.62, self.masterpieces.chrono_angles[2], self.masterpieces.chrono_angles[0] * 0.5]),
            (0.52, 3, theme::ACCENT3, [self.masterpieces.chrono_angles[3], -0.48, self.masterpieces.chrono_angles[1] * 0.6]),
            (0.34, 4, Color32::from_rgb(220, 245, 255), [0.35, self.masterpieces.chrono_angles[4], -self.masterpieces.chrono_angles[2] * 0.5]),
        ];

        for (ri, (rad, _, col, [ax, ay, az])) in ring_specs.into_iter().enumerate() {
            const N: usize = 72;
            let mut ring_pts = Vec::with_capacity(N);
            let mut inner_pts = Vec::with_capacity(N);
            let band_start = (ri * 14) % BANDS;

            for i in 0..N {
                let a = i as f32 / N as f32 * TAU;
                let b = (band_start + i) % BANDS;
                let e = self.bands[b];
                let r_out = rad * (1.0 + e * 0.16 + pulse * 0.04);
                let r_in = rad * 0.93;
                let p_out = rot3([a.cos() * r_out, a.sin() * r_out, 0.0], ax, ay, az);
                let p_in = rot3([a.cos() * r_in, a.sin() * r_in, 0.0], ax, ay, az);
                let (so, _) = proj(p_out);
                let (si, _) = proj(p_in);
                ring_pts.push(so);
                inner_pts.push(si);

                // Arcane clockwork notches & radial spectrum ticks every 3 steps.
                if i % 3 == 0 {
                    let tick_len = rad * (1.03 + e * 0.22);
                    let pt_t = rot3([a.cos() * tick_len, a.sin() * tick_len, 0.0], ax, ay, az);
                    let (st, depth) = proj(pt_t);
                    let a_tick = ((0.25 + e * 0.75) * (depth * 0.9).clamp(0.3, 1.0)).clamp(0.0, 1.0);
                    p.line_segment([si, st], Stroke::new(1.1 + e * 1.2, col.gamma_multiply(a_tick)));
                }
            }
            p.add(Shape::closed_line(ring_pts.clone(), Stroke::new(5.5, col.gamma_multiply(0.10 + pulse * 0.08))));
            p.add(Shape::closed_line(ring_pts, Stroke::new(1.6 + pulse * 0.6, col.gamma_multiply(0.85))));
            p.add(Shape::closed_line(inner_pts, Stroke::new(0.8, col.gamma_multiply(0.35))));

            // Orbiting celestial jewel planet riding each gimbal ring.
            let orb_a = self.time * (0.7 + ri as f32 * 0.35) * if ri % 2 == 0 { 1.0 } else { -1.0 };
            let orb_3d = rot3([orb_a.cos() * rad, orb_a.sin() * rad, 0.0], ax, ay, az);
            let (orb_pos, depth) = proj(orb_3d);
            let orb_r = (3.5 + bass * 3.0) * depth;
            p.circle_filled(orb_pos, orb_r * 2.6, col.gamma_multiply(0.22));
            p.circle_filled(orb_pos, orb_r, theme::lerp(col, Color32::WHITE, 0.6));
        }

        // Inscribed 3D sacred-geometry octahedron crystal at the heart.
        let oct_r = 0.24 * (1.0 + bass * 0.25 + pulse * 0.2);
        let oct_verts: [[f32; 3]; 6] = [
            [oct_r, 0.0, 0.0],
            [-oct_r, 0.0, 0.0],
            [0.0, oct_r, 0.0],
            [0.0, -oct_r, 0.0],
            [0.0, 0.0, oct_r],
            [0.0, 0.0, -oct_r],
        ];
        let [ax, ay, az] = [self.masterpieces.chrono_angles[2], self.masterpieces.chrono_angles[4], self.masterpieces.chrono_angles[1]];
        let ov: Vec<Pos2> = oct_verts.iter().map(|&v| proj(rot3(v, ax, ay, az)).0).collect();
        const OCT_EDGES: [(usize, usize); 12] = [
            (0, 2), (0, 3), (0, 4), (0, 5),
            (1, 2), (1, 3), (1, 4), (1, 5),
            (2, 4), (4, 3), (3, 5), (5, 2),
        ];
        for (a, b) in OCT_EDGES {
            p.line_segment([ov[a], ov[b]], Stroke::new(4.0, gold.gamma_multiply(0.14 + pulse * 0.16)));
            p.line_segment([ov[a], ov[b]], Stroke::new(1.3, theme::lerp(gold, Color32::WHITE, 0.4 + pulse * 0.5)));
        }

        // Blazing starlight heart.
        for i in 0..8 {
            let f = i as f32 / 8.0;
            let col = theme::lerp(Color32::WHITE, gold, f).gamma_multiply(((0.22 + bass * 0.2 + pulse * 0.25) * (1.0 - f)).max(0.0));
            p.circle_filled(c, m * (0.014 + f * 0.075) * (1.0 + pulse * 0.3), col);
        }
    }

    // =========================================================================
    // 4. FERROFLUID — Iridescent Magnetic Liquid Metal Spikes
    // =========================================================================
    pub(super) fn draw_ferrofluid(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let m = rect.width().min(rect.height());
        let base_r = m * 0.225 * (1.0 + self.beat * 0.06);
        let ph = self.masterpieces.ferro_phase;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let highs = self.bands[48..].iter().sum::<f32>() / (BANDS - 48) as f32;

        // Ambient magnetic field aura behind the liquid chrome sphere.
        for i in 0..7 {
            let f = i as f32 / 7.0;
            let col = theme::lerp(theme::ACCENT2, theme::ACCENT, f).gamma_multiply(((0.06 + bass * 0.09) * (1.0 - f)).max(0.0));
            p.circle_filled(c, base_r * (1.1 + f * 1.15), col);
        }

        // Helper computing the spiky magnetic ferrofluid contour radius at angle `a` for a given layer.
        let spike_r = |a: f32, layer_scale: f32, phase_off: f32| -> (f32, f32) {
            // Mirrored around the circle so bass & treble distribute cleanly.
            let norm = (a / TAU).rem_euclid(1.0);
            let mir = if norm < 0.5 { norm * 2.0 } else { (1.0 - norm) * 2.0 };
            let b = ((mir * (BANDS - 1) as f32) as usize).min(BANDS - 1);
            let e = self.bands[b];
            // Sharp positive magnetic lobes (Rosensweig instability aesthetic!).
            let lobe1 = ((a * 7.0 + ph * 1.1 + phase_off).sin() * 0.5 + 0.5).powi(3);
            let lobe2 = ((a * 13.0 - ph * 1.6 + phase_off * 1.7).sin() * 0.5 + 0.5).powi(4);
            let lobe3 = ((a * 19.0 + ph * 2.3).cos() * 0.5 + 0.5).powi(4);
            let spike = (lobe1 * (0.22 + bass * 0.55) + lobe2 * (0.14 + e * 0.65) + lobe3 * (0.08 + highs * 0.45)) * layer_scale;
            (base_r * (layer_scale + spike), (spike / layer_scale).clamp(0.0, 1.4))
        };

        // Detached leaping magnetic droplets (drawn with chrome specular highlights).
        for d in &self.masterpieces.ferro_drops {
            if d.dist <= 0.96 {
                continue;
            }
            let e = self.bands[d.band];
            let dir = vec2(d.angle.cos(), d.angle.sin());
            let pos = c + dir * (base_r * d.dist);
            let r = d.size * (0.7 + e * 0.9) * (m / 720.0).clamp(0.6, 1.8);
            let rim_col = theme::gradient((d.angle / TAU).rem_euclid(1.0));
            p.circle_filled(pos, r * 1.65, rim_col.gamma_multiply(0.28));
            p.circle_filled(pos, r, Color32::from_rgb(12, 14, 24));
            p.circle_stroke(pos, r, Stroke::new(1.2, theme::lerp(rim_col, Color32::WHITE, 0.55)));
            p.circle_filled(pos - vec2(r * 0.32, r * 0.32), r * 0.32, Color32::WHITE.gamma_multiply(0.85));
        }

        // Three concentric sculpted metallic shells for lush 3D liquid-chrome depth.
        const N: usize = 144;
        let shells: [(f32, f32, Color32, Color32); 3] = [
            (1.06, 0.0, Color32::from_rgb(10, 11, 20), theme::ACCENT3),
            (0.94, 0.9, Color32::from_rgb(16, 18, 32), theme::ACCENT2),
            (0.76, 1.9, Color32::from_rgb(24, 28, 46), theme::ACCENT),
        ];

        for (si, (lscale, poff, core_col, rim_tint)) in shells.into_iter().enumerate() {
            let mut mesh = Mesh::default();
            let mut pts = Vec::with_capacity(N);
            let mut spikes = Vec::with_capacity(N);
            for i in 0..N {
                let a = i as f32 / N as f32 * TAU;
                let (r, sp) = spike_r(a, lscale, poff);
                pts.push(c + vec2(a.cos(), a.sin()) * r);
                spikes.push(sp);
            }
            // Fan mesh from a slightly offset specular core to the spiky rim.
            let light_center = c - vec2(base_r * 0.18, base_r * 0.22);
            let center_col = if si == 2 { Color32::from_rgb(44, 52, 78) } else { core_col };
            for i in 0..N {
                let j = (i + 1) % N;
                let sp0 = spikes[i];
                let sp1 = spikes[j];
                let u0 = (i as f32 / N as f32 + ph * 0.08).rem_euclid(1.0);
                let u1 = (j as f32 / N as f32 + ph * 0.08).rem_euclid(1.0);
                // Iridescent thin-film chrome sheen strongest on protruding spikes.
                let edge0 = theme::lerp(core_col, theme::lerp(rim_tint, theme::gradient(u0), 0.5), (0.28 + sp0 * 0.72).clamp(0.0, 1.0));
                let edge1 = theme::lerp(core_col, theme::lerp(rim_tint, theme::gradient(u1), 0.5), (0.28 + sp1 * 0.72).clamp(0.0, 1.0));
                let idx = mesh.vertices.len() as u32;
                mesh.colored_vertex(light_center, center_col);
                mesh.colored_vertex(pts[i], edge0);
                mesh.colored_vertex(pts[j], edge1);
                mesh.add_triangle(idx, idx + 1, idx + 2);
            }
            p.add(Shape::mesh(mesh));

            // Razor-sharp liquid-chrome specular rim.
            let rim_w = if si == 0 { 2.2 + self.beat * 1.4 } else { 1.3 };
            p.add(Shape::closed_line(pts.clone(), Stroke::new(rim_w * 3.2, rim_tint.gamma_multiply(0.14))));
            p.add(Shape::closed_line(pts, Stroke::new(rim_w, theme::lerp(rim_tint, Color32::WHITE, 0.45 + self.beat * 0.35).gamma_multiply(0.9))));
        }

        // Gleaming specular highlight crescent on the upper-left metallic surface.
        let hl_pos = c - vec2(base_r * 0.28, base_r * 0.30);
        p.circle_filled(hl_pos, base_r * 0.22, Color32::WHITE.gamma_multiply(0.12 + self.beat * 0.08));
        p.circle_filled(hl_pos - vec2(base_r * 0.05, base_r * 0.05), base_r * 0.08, Color32::WHITE.gamma_multiply(0.45));
    }

    // =========================================================================
    // 5. LASER SHOW — Volumetric Arena Lasers & Refracting Crystal Prism
    // =========================================================================
    pub(super) fn draw_laser_show(&self, p: &Painter, rect: Rect) {
        let (w, h) = (rect.width(), rect.height());
        let c = rect.center();
        let ph = self.masterpieces.laser_phase;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let strobe = self.masterpieces.laser_strobe;

        // Dark arena atmosphere with subtle kick strobe tint.
        p.rect_filled(rect, 0, Color32::from_rgba_unmultiplied(6, 7, 14, 245));
        if strobe > 0.02 {
            p.rect_filled(rect, 0, theme::ACCENT2.gamma_multiply(strobe * 0.09));
        }

        // Drifting volumetric concert haze clouds.
        for i in 0..7 {
            let fi = i as f32;
            let hx = rect.left() + ((fi * 0.17 + self.time * 0.025 * (if i % 2 == 0 { 1.0 } else { -1.0 })).rem_euclid(1.0)) * w;
            let hy = rect.top() + h * (0.35 + 0.35 * (fi * 2.1 + self.time * 0.18).sin());
            let r = w.min(h) * (0.22 + 0.08 * (fi * 1.7).sin().abs());
            let col = theme::gradient((fi / 7.0 + self.time * 0.03).rem_euclid(1.0));
            p.circle_filled(pos2(hx, hy), r, col.gamma_multiply(0.035 + bass * 0.04));
        }

        // Volumetric laser fans from 4 overhead truss projectors.
        let emitters = [
            pos2(rect.left() + w * 0.12, rect.top()),
            pos2(rect.left() + w * 0.36, rect.top()),
            pos2(rect.left() + w * 0.64, rect.top()),
            pos2(rect.left() + w * 0.88, rect.top()),
        ];

        let mut cones = Mesh::default();
        let diag = (w * w + h * h).sqrt();
        for (ei, origin) in emitters.into_iter().enumerate() {
            let ef = ei as f32;
            let sweep = (ph * (0.55 + ef * 0.12) + ef * 1.55).sin() * 0.72;
            let base_ang = FRAC_PI_2 + sweep;
            let rays = 5usize;
            let fan_spread = 0.28 + bass * 0.32 + strobe * 0.18;
            let col = spectrum_rainbow((ef * 0.23 + self.masterpieces.laser_mode * 0.35).rem_euclid(1.0));

            for ri in 0..rays {
                let u = ri as f32 / (rays - 1) as f32 - 0.5;
                let a = base_ang + u * fan_spread;
                let bi = ((ei * 16 + ri * 3) % BANDS).min(BANDS - 1);
                let e = self.bands[bi];
                let spread_w = 0.022 + e * 0.025;
                let p_left = origin + vec2((a - spread_w).cos(), (a - spread_w).sin()) * diag;
                let p_right = origin + vec2((a + spread_w).cos(), (a + spread_w).sin()) * diag;
                let p_mid = origin + vec2(a.cos(), a.sin()) * diag;

                let cone_a = (0.045 + e * 0.13 + strobe * 0.08).clamp(0.0, 0.35);
                let idx = cones.vertices.len() as u32;
                cones.colored_vertex(origin, col.gamma_multiply(cone_a * 1.5));
                cones.colored_vertex(p_left, Color32::TRANSPARENT);
                cones.colored_vertex(p_right, Color32::TRANSPARENT);
                cones.add_triangle(idx, idx + 1, idx + 2);

                // Razor-sharp glowing laser beam core.
                let beam_a = (0.35 + e * 0.65).clamp(0.0, 1.0);
                p.line_segment([origin, p_mid], Stroke::new(3.5 + e * 2.5, col.gamma_multiply(0.18 * beam_a)));
                p.line_segment([origin, p_mid], Stroke::new(1.1 + e * 0.8, theme::lerp(col, Color32::WHITE, 0.65).gamma_multiply(beam_a)));
            }
            // Glowing projector lens.
            p.circle_filled(origin, 7.0 + strobe * 5.0, col.gamma_multiply(0.45));
            p.circle_filled(origin, 3.0, Color32::WHITE);
        }
        p.add(Shape::mesh(cones));

        // Central floating crystal prism refracting a white beam into a 7-ray rainbow fan!
        let prism_r = w.min(h) * 0.115 * (1.0 + self.beat * 0.08);
        let prism_rot = self.time * 0.35 + (ph * 0.4).sin() * 0.25;
        let inc_origin = pos2(rect.left(), c.y + (self.time * 0.6).sin() * h * 0.15);
        // Incoming pure white-cyan beam hitting the prism.
        p.line_segment([inc_origin, c], Stroke::new(10.0, theme::ACCENT.gamma_multiply(0.14 + strobe * 0.14)));
        p.line_segment([inc_origin, c], Stroke::new(3.5, Color32::WHITE.gamma_multiply(0.55)));
        p.line_segment([inc_origin, c], Stroke::new(1.5, Color32::WHITE));

        // Refracted 7-band spectral rainbow fan shooting out the right side!
        let mut rainbow_mesh = Mesh::default();
        for ri in 0..7 {
            let u = ri as f32 / 6.0;
            let bi = ((u * (BANDS - 1) as f32) as usize).min(BANDS - 1);
            let e = self.bands[bi];
            let a = (u - 0.5) * (0.62 + bass * 0.35) + (self.time * 0.5).sin() * 0.12;
            let half_s = 0.032 + e * 0.025;
            let col = spectrum_rainbow(u);
            let p1 = c + vec2((a - half_s).cos(), (a - half_s).sin()) * diag;
            let p2 = c + vec2((a + half_s).cos(), (a + half_s).sin()) * diag;
            let pm = c + vec2(a.cos(), a.sin()) * diag;
            let idx = rainbow_mesh.vertices.len() as u32;
            rainbow_mesh.colored_vertex(c, col.gamma_multiply((0.20 + e * 0.28).clamp(0.0, 0.55)));
            rainbow_mesh.colored_vertex(p1, Color32::TRANSPARENT);
            rainbow_mesh.colored_vertex(p2, Color32::TRANSPARENT);
            rainbow_mesh.add_triangle(idx, idx + 1, idx + 2);

            p.line_segment([c, pm], Stroke::new(2.2 + e * 2.0, theme::lerp(col, Color32::WHITE, 0.5).gamma_multiply((0.45 + e * 0.55).clamp(0.0, 1.0))));
        }
        p.add(Shape::mesh(rainbow_mesh));

        // Faceted crystalline glass prism triangle.
        let tri_pts: Vec<Pos2> = (0..3)
            .map(|i| {
                let a = prism_rot + i as f32 * TAU / 3.0 - FRAC_PI_2;
                c + vec2(a.cos(), a.sin()) * prism_r
            })
            .collect();
        let mut prism_mesh = Mesh::default();
        prism_mesh.colored_vertex(tri_pts[0], theme::ACCENT.gamma_multiply(0.28));
        prism_mesh.colored_vertex(tri_pts[1], theme::ACCENT2.gamma_multiply(0.22));
        prism_mesh.colored_vertex(tri_pts[2], theme::ACCENT3.gamma_multiply(0.28));
        prism_mesh.add_triangle(0, 1, 2);
        p.add(Shape::mesh(prism_mesh));
        p.add(Shape::closed_line(tri_pts.clone(), Stroke::new(6.0, Color32::WHITE.gamma_multiply(0.15 + strobe * 0.15))));
        p.add(Shape::closed_line(tri_pts, Stroke::new(1.8, Color32::WHITE.gamma_multiply(0.92))));

        // Mirror-ball scatter glints dancing on kicks & treble.
        for &(uv, phase, hue) in &self.masterpieces.laser_glints {
            let x = rect.left() + ((uv.x + self.time * 0.04).rem_euclid(1.0)) * w;
            let y = rect.top() + uv.y * h;
            let tw = ((self.time * 5.0 + phase).sin() * 0.5 + 0.5).powi(3);
            let a = (tw * (0.25 + strobe * 0.75 + self.level * 0.6)).clamp(0.0, 1.0);
            if a > 0.08 {
                let col = spectrum_rainbow(hue);
                p.circle_filled(pos2(x, y), 1.5 + a * 2.5, theme::lerp(col, Color32::WHITE, 0.5).gamma_multiply(a));
            }
        }
    }

    // =========================================================================
    // 6. SUPERNOVA — Twin-Beam Pulsar, Shockwave Remnant & 3D Cosmic Web
    // =========================================================================
    pub(super) fn draw_supernova(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let m = rect.width().min(rect.height());
        let scale = m * 0.44;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;

        let proj = |pt: [f32; 3]| -> (Pos2, f32) {
            let persp = 2.4 / (3.4 - pt[2]);
            (pos2(c.x + pt[0] * scale * persp, c.y + pt[1] * scale * persp), persp)
        };

        // 1. Expanding supernova shockwave shells.
        for &(age, col) in &self.masterpieces.nova_waves {
            let a = (1.0 - age).max(0.0).powf(1.4);
            let r = m * (0.08 + age * 0.62);
            p.circle_stroke(c, r, Stroke::new(12.0 * a, col.gamma_multiply(0.11 * a)));
            p.circle_stroke(c, r, Stroke::new(2.0 * a.max(0.3), theme::lerp(col, Color32::WHITE, 0.45).gamma_multiply(0.75 * a)));
        }

        // 2. Project all 3D cosmic web nodes.
        let ry = self.masterpieces.web_rot;
        let rx = (self.time * 0.14).sin() * 0.42;
        let mut screen_nodes: Vec<(Pos2, [f32; 3], f32)> = Vec::with_capacity(WEB_NODES);
        for n in &self.masterpieces.web_nodes {
            let rp = rot3(n.pos, rx, ry, 0.0);
            let (sp, depth) = proj(rp);
            screen_nodes.push((sp, rp, depth));
        }

        // Connect nearby 3D nodes into a glowing neural/cosmic web.
        let thresh2 = 0.50f32;
        for i in 0..WEB_NODES {
            let (pi, rpi, di) = screen_nodes[i];
            let ei = self.bands[self.masterpieces.web_nodes[i].band];
            for &(pj, rpj, dj) in &screen_nodes[(i + 1)..] {
                let dx = rpi[0] - rpj[0];
                let dy = rpi[1] - rpj[1];
                let dz = rpi[2] - rpj[2];
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 < thresh2 {
                    let prox = 1.0 - (d2 / thresh2).sqrt();
                    let depth = ((di + dj) * 0.5).clamp(0.35, 1.3);
                    let col = theme::gradient((i as f32 / WEB_NODES as f32 + self.time * 0.03).rem_euclid(1.0));
                    let alpha = (prox * (0.14 + ei * 0.48 + self.beat * 0.18) * depth).clamp(0.0, 0.85);
                    p.line_segment([pi, pj], Stroke::new(0.7 + prox * 1.4, col.gamma_multiply(alpha)));
                }
            }
        }

        // Racing starlight pulses traveling along cosmic web edges!
        for wp in &self.masterpieces.web_pulses {
            let pa = screen_nodes[wp.a].0;
            let pb = screen_nodes[wp.b].0;
            let head = pa + (pb - pa) * wp.t;
            let tail = pa + (pb - pa) * (wp.t - 0.18).max(0.0);
            let env = (wp.t * PI).sin().max(0.0);
            p.line_segment([tail, head], Stroke::new(5.0, wp.color.gamma_multiply(0.25 * env)));
            p.line_segment([tail, head], Stroke::new(1.8, Color32::WHITE.gamma_multiply(0.95 * env)));
            p.circle_filled(head, 3.2 * env + 1.0, Color32::WHITE.gamma_multiply(0.9 * env));
        }

        // Cosmic web star nodes.
        for (i, &(sp, _, depth)) in screen_nodes.iter().enumerate() {
            let n = &self.masterpieces.web_nodes[i];
            let e = self.bands[n.band];
            let tw = 0.75 + 0.25 * (self.time * 3.5 + n.phase).sin();
            let r = n.size * (0.65 + e * 1.15) * depth.clamp(0.4, 1.4);
            let col = theme::gradient((n.band as f32 / (BANDS - 1) as f32).clamp(0.0, 1.0));
            p.circle_filled(sp, r * 2.2, col.gamma_multiply((0.18 + e * 0.22) * tw));
            p.circle_filled(sp, r * 0.85, theme::lerp(col, Color32::WHITE, 0.55).gamma_multiply((0.55 + e * 0.45) * tw));
        }

        // 3. Spinning twin-beam pulsar lighthouse at the center!
        let p_ang = self.masterpieces.pulsar_spin;
        let beam_len = m * (0.55 + bass * 0.35 + self.beat * 0.25);
        let mut beams = Mesh::default();
        for dir in [-1.0f32, 1.0f32] {
            let tip_3d = rot3([dir * 1.35, 0.0, 0.0], 0.48, p_ang, 0.22);
            let (tip_p, depth) = proj(tip_3d);
            let vec = tip_p - c;
            let len = vec.length().max(1.0);
            let unit = vec / len;
            let perp = vec2(-unit.y, unit.x);
            let end = c + unit * beam_len;
            let spread = m * (0.045 + self.beat * 0.035) * depth.clamp(0.5, 1.4);
            let beam_a = (0.24 + bass * 0.32 + self.beat * 0.35).clamp(0.0, 0.9);
            let col = theme::lerp(theme::ACCENT, Color32::WHITE, 0.45);

            let idx = beams.vertices.len() as u32;
            beams.colored_vertex(c, col.gamma_multiply(beam_a));
            beams.colored_vertex(end - perp * spread, Color32::TRANSPARENT);
            beams.colored_vertex(end + perp * spread, Color32::TRANSPARENT);
            beams.add_triangle(idx, idx + 1, idx + 2);

            p.line_segment([c, end], Stroke::new(2.2 + self.beat * 2.0, Color32::WHITE.gamma_multiply(beam_a * 0.85)));
        }
        p.add(Shape::mesh(beams));

        // Blinding pulsar neutron star core.
        for i in 0..9 {
            let f = i as f32 / 9.0;
            let col = theme::lerp(Color32::WHITE, theme::ACCENT, f).gamma_multiply(((0.28 + bass * 0.2 + self.beat * 0.3) * (1.0 - f)).max(0.0));
            p.circle_filled(c, m * (0.015 + f * 0.11) * (1.0 + self.beat * 0.35), col);
        }
        p.circle_filled(c, m * 0.016 * (1.0 + self.beat * 0.4), Color32::WHITE);
    }

    // =========================================================================
    // 7. COSMIC CAT — Insane Laser-Eyed Spotted White Cat Rave God
    // =========================================================================
    pub(super) fn draw_cosmic_cat(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let (w, h) = (rect.width(), rect.height());
        let m = w.min(h);
        let diag = (w * w + h * h).sqrt();
        let t = self.time;
        let bass = self.bands[..10].iter().sum::<f32>() / 10.0;
        let beat = self.beat;

        // 1. Hypnotic spinning psychedelic rainbow vortex backdrop!
        const RAYS: usize = 24;
        let mut vortex = Mesh::default();
        for i in 0..RAYS {
            let a0 = i as f32 / RAYS as f32 * TAU + self.masterpieces.cat_vortex;
            let a1 = (i as f32 + 0.55) / RAYS as f32 * TAU + self.masterpieces.cat_vortex;
            let bi = (i * (BANDS / RAYS)).min(BANDS - 1);
            let e = self.bands[bi];
            let col = spectrum_rainbow((i as f32 / RAYS as f32 + t * 0.12).rem_euclid(1.0));
            let inner_a = (0.12 + e * 0.22 + beat * 0.14).clamp(0.0, 0.55);
            let outer_a = (0.04 + e * 0.14).clamp(0.0, 0.35);
            let p1 = c + vec2(a0.cos(), a0.sin()) * diag;
            let p2 = c + vec2(a1.cos(), a1.sin()) * diag;
            let idx = vortex.vertices.len() as u32;
            vortex.colored_vertex(c, col.gamma_multiply(inner_a));
            vortex.colored_vertex(p1, col.gamma_multiply(outer_a));
            vortex.colored_vertex(p2, col.gamma_multiply(outer_a));
            vortex.add_triangle(idx, idx + 1, idx + 2);
        }
        p.add(Shape::mesh(vortex));

        // 2. Booming circular rainbow spectrum crown behind the cat!
        let crown_r = m * 0.27 * (1.0 + beat * 0.08);
        let mut crown = Mesh::default();
        let step = TAU / BANDS as f32;
        for b in 0..BANDS {
            let e = self.bands[b];
            let a = b as f32 * step - FRAC_PI_2 - self.masterpieces.cat_vortex * 0.35;
            let half_a = step * 0.36;
            let r1 = crown_r;
            let r2 = crown_r + m * (0.03 + e * 0.24 + beat * 0.04);
            let col = spectrum_rainbow((b as f32 / BANDS as f32 + t * 0.18).rem_euclid(1.0));
            let at = |ang: f32, r: f32| c + vec2(ang.cos(), ang.sin()) * r;
            quad(
                &mut crown,
                [at(a - half_a, r1), at(a + half_a, r1), at(a + half_a * 1.4, r2), at(a - half_a * 1.4, r2)],
                [col.gamma_multiply(0.35), col.gamma_multiply(0.35), col, col],
            );
        }
        p.add(Shape::mesh(crown));

        // 3. Flying neon paw prints & 4-point stars exploding on kicks!
        let half_max = w.max(h) * 0.5;
        for cb in &self.masterpieces.cat_bursts {
            let f = (cb.life / cb.max_life).clamp(0.0, 1.0);
            let pos = c + cb.pos * half_max;
            let col = spectrum_rainbow(cb.hue).gamma_multiply(f.sqrt());
            let sz = m * 0.022 * cb.size * (0.6 + (1.0 - f) * 0.7);
            if cb.is_paw {
                // Cute glowing neon paw print (main pad + 3 toes).
                let (sr, cr) = cb.rot.sin_cos();
                let xform = |v: Vec2| pos + vec2(v.x * cr - v.y * sr, v.x * sr + v.y * cr) * sz;
                p.circle_filled(xform(vec2(0.0, 0.25)), sz * 0.55, col);
                for toe in [vec2(-0.62, -0.42), vec2(0.0, -0.68), vec2(0.62, -0.42)] {
                    p.circle_filled(xform(toe), sz * 0.28, theme::lerp(col, Color32::WHITE, 0.35));
                }
            } else {
                // 4-point cosmic sparkle star.
                let mut pts = Vec::with_capacity(8);
                for k in 0..8 {
                    let a = cb.rot + k as f32 * FRAC_PI_4;
                    let r = if k % 2 == 0 { sz * 1.3 } else { sz * 0.35 };
                    pts.push(pos + vec2(a.cos(), a.sin()) * r);
                }
                p.add(Shape::closed_line(pts, Stroke::new(1.8, theme::lerp(col, Color32::WHITE, 0.5))));
            }
        }

        // 4. THE USER'S WHITE & CHARCOAL-TABBY SPOTTED CAT (with loaf → pounce & airplane ears!)
        let pounce = self.masterpieces.cat_pounce; // 0 = cozy lazy-loaf, 1 = coiled pounce + ear-back
        let s = m * 0.36 * (1.0 + beat * 0.045);
        // Crouches lower into a coiled pounce when energy surges; gently breathes in loaf mode.
        let bob_y = -self.masterpieces.cat_bob * m * 0.045 + pounce * s * 0.14 + (t * 2.6).sin() * m * 0.008;
        let tilt = self.masterpieces.cat_tilt + (t * 1.9).sin() * (0.045 + bass * 0.055);
        let cat_c = pos2(c.x, c.y + m * 0.05 + bob_y);

        let white = Color32::from_rgb(246, 248, 254);
        let fur_shade = Color32::from_rgb(212, 218, 234);
        let charcoal = Color32::from_rgb(38, 40, 48);
        let stripe_dark = Color32::from_rgb(16, 17, 24);
        let ear_pink = Color32::from_rgb(216, 142, 162);
        let nose_dark = Color32::from_rgb(34, 24, 30);
        let tongue_pink = Color32::from_rgb(246, 128, 174);
        let aura_col = spectrum_rainbow((t * 0.28).rem_euclid(1.0));

        // Helper: transform point in head-local space (rotated by head tilt).
        let (ts, tc) = tilt.sin_cos();
        // In pounce crouch, head drops forward & slightly lower between the shoulders.
        let head_c = pos2(cat_c.x, cat_c.y - s * (0.14 - pounce * 0.11));
        let hpt = |x: f32, y: f32| head_c + vec2(x * tc - y * ts, x * ts + y * tc) * s;

        // 4a. Gracefully tapered domestic-shorthair tail with charcoal-tabby rings & dark tip!
        // In lazy-loaf, curls softly around the haunch; in pounce, lashes high in a sharp S-curve.
        const TAIL_N: usize = 20;
        let mut tail_pts = Vec::with_capacity(TAIL_N);
        let mut tail_w = Vec::with_capacity(TAIL_N);
        for i in 0..TAIL_N {
            let u = i as f32 / (TAIL_N - 1) as f32;
            let lash = (t * (3.2 + pounce * 5.2) - u * 4.2).sin() * (0.08 + pounce * 0.24) * u.powf(0.8);
            let loaf_curl_x = 0.54 + (u * PI * 0.85).sin() * 0.36 + u * 0.16;
            let loaf_curl_y = 0.56 - u * 0.32 + (u * PI).sin() * 0.14;
            let pounce_x = 0.50 + u * 0.68 + lash;
            let pounce_y = 0.44 - u * 0.86 + (u * TAU * 0.65).sin() * 0.12;
            let tx = cat_c.x + s * (loaf_curl_x * (1.0 - pounce) + pounce_x * pounce + lash * (1.0 - pounce));
            let ty = cat_c.y + s * (loaf_curl_y * (1.0 - pounce) + pounce_y * pounce);
            tail_pts.push(pos2(tx, ty));
            // Smoothly taper from fluffy base (0.11) down to sleek narrow tip (0.028).
            tail_w.push(s * (0.115 * (1.0 - u * 0.74) * (1.0 + pounce * 0.15)));
        }
        draw_tapered_tail(p, &tail_pts, &tail_w, white, charcoal, stripe_dark, aura_col.gamma_multiply(0.32 + beat * 0.26));

        // 4b. Natural feline loaf / coiled-pounce body silhouette (no upright standing stance!).
        let body_c = pos2(cat_c.x, cat_c.y + s * (0.44 + pounce * 0.05));
        let body_rx = s * (0.72 + pounce * 0.14); // wide cozy loaf or coiled haunches
        let body_ry = s * (0.42 - pounce * 0.07); // flattens lower in pounce crouch
        // Neon aura behind body.
        draw_ellipse(p, body_c, body_rx + s * 0.06, body_ry + s * 0.06, 0.0, aura_col.gamma_multiply(0.30 + beat * 0.28));
        // Rear haunches & loaf curve.
        draw_ellipse(p, pos2(body_c.x - s * 0.24, body_c.y + s * 0.04), body_rx * 0.68, body_ry * 0.92, -0.14, white);
        draw_ellipse(p, pos2(body_c.x + s * 0.24, body_c.y + s * 0.04), body_rx * 0.68, body_ry * 0.92, 0.14, white);
        draw_ellipse(p, body_c, body_rx, body_ry, 0.0, white);
        // Soft fluffy chest ruff & subtle belly shading.
        draw_ellipse(p, pos2(body_c.x, body_c.y + s * 0.10), body_rx * 0.72, body_ry * 0.52, 0.0, fur_shade.gamma_multiply(0.45));
        draw_ellipse(p, pos2(cat_c.x, cat_c.y + s * 0.22), s * 0.34, s * 0.24, 0.0, white);
        // Big charcoal-tabby saddle patch prominently on the left back/shoulder (matching photo!),
        // with crisp white chest & right side and subtle mackerel tabby stripes.
        let saddle_l = pos2(body_c.x - body_rx * 0.50, body_c.y - s * 0.06);
        draw_ellipse(p, saddle_l, s * 0.30, s * 0.22, -0.32, charcoal);
        draw_ellipse(p, saddle_l + vec2(-s * 0.08, s * 0.08), s * 0.20, s * 0.16, -0.18, charcoal);
        for k in 0..4 {
            let kf = (k as f32 - 1.5) * s * 0.055;
            p.line_segment(
                [saddle_l + vec2(-s * 0.20, kf - s * 0.04), saddle_l + vec2(s * 0.16, kf + s * 0.05)],
                Stroke::new(s * 0.025, stripe_dark.gamma_multiply(0.8)),
            );
        }

        // 4c. Natural curled/tucked front paws (curled inward in loaf like the photo, bracing forward in pounce!).
        let paw_spread = s * (0.23 + pounce * 0.24);
        let paw_y = body_c.y + body_ry * (0.62 - pounce * 0.08);
        let curl_rot = 0.36 * (1.0 - pounce) - 0.14 * pounce; // tucked inward when loafing, angled out when pouncing
        for side in [-1.0f32, 1.0f32] {
            let elbow = pos2(cat_c.x + side * (paw_spread + s * 0.12), body_c.y + s * 0.06);
            let wrist = pos2(cat_c.x + side * paw_spread, paw_y);
            // Soft curved foreleg connecting shoulder into the curled paw.
            p.line_segment([elbow, wrist], Stroke::new(s * 0.19, white));
            p.line_segment([elbow, wrist], Stroke::new(s * 0.03, fur_shade.gamma_multiply(0.6)));
            // Curled furry paw with subtle toe-fur separation lines (no flat cartoon footsocks!).
            let paw_c = wrist + vec2(-side * s * 0.08 * (1.0 - pounce), s * 0.02);
            draw_ellipse(p, paw_c, s * 0.17, s * 0.10, side * curl_rot, white);
            stroke_ellipse(p, paw_c, s * 0.17, s * 0.10, side * curl_rot, Stroke::new(1.5, fur_shade));
            // Subtle toe crease lines on the curled paw.
            for toe_off in [-0.045f32, 0.015] {
                let tp = paw_c + vec2(side * s * toe_off, s * 0.01);
                p.line_segment([tp, tp + vec2(-side * s * 0.04, s * 0.065)], Stroke::new(1.3, fur_shade));
            }
        }

        // 4d. Glowing neon aura behind head.
        draw_ellipse(p, head_c, s * 0.66, s * 0.56, tilt, aura_col.gamma_multiply(0.35 + beat * 0.35));

        // 4e. Straight domestic-shorthair ears with sassy asymmetric radar-ear + full airplane flatten!
        let ear_l_tw = self.masterpieces.cat_ear_l * 0.14;
        let ear_r_tw = self.masterpieces.cat_ear_r * 0.14;
        // Left ear naturally carries a sassy partial radar-tilt like in the photo; both flatten full airplane on drops!
        let sassy_l = (0.28 + 0.14 * (t * 1.3).sin()).clamp(0.0, 0.45);
        for (side, tw, extra_flat) in [(-1.0f32, ear_l_tw, sassy_l), (1.0f32, ear_r_tw, 0.0f32)] {
            let airplane = (pounce * 0.85 + beat * 0.22 + extra_flat * (1.0 - pounce * 0.5)).clamp(0.0, 1.05);
            let base_out = hpt(side * 0.50, -0.18 + airplane * 0.12);
            let base_in = hpt(side * 0.12, -0.45 + airplane * 0.06);
            // Straight domestic-shorthair ear tip (no lynx tufts) that flattens back/outward on airplane!
            let tip_x = side * (0.56 + airplane * 0.44 + tw);
            let tip_y = -0.92 + airplane * 0.48 + tw * 0.35;
            let tip = hpt(tip_x, tip_y);
            let tip_l = hpt(tip_x - side * 0.055, tip_y + 0.03);
            let tip_r = hpt(tip_x + side * 0.035, tip_y + 0.055);
            let ear_poly = [base_out, tip_r, tip, tip_l, base_in];
            fill_convex_poly(p, &ear_poly, charcoal);
            p.line_segment([base_out, tip], Stroke::new(s * 0.035, stripe_dark.gamma_multiply(0.75)));
            let in_out = hpt(side * 0.44, -0.23 + airplane * 0.10);
            let in_in = hpt(side * 0.20, -0.42 + airplane * 0.05);
            let in_tip = hpt(tip_x - side * 0.07, tip_y + 0.14 - airplane * 0.04);
            fill_tri(p, [in_out, in_tip, in_in], ear_pink);
            // Fine wispy white ear-furnishing hairs along the inner/lower ear rim (just like the photo!).
            for fi in 0..4 {
                let fu = (fi as f32 + 0.6) / 4.5;
                let root = in_out + (in_tip - in_out) * fu;
                let dir = (in_in - in_out) * 0.42 + vec2(0.0, s * 0.03);
                p.line_segment([root, root + dir], Stroke::new(1.2, white.gamma_multiply(0.85)));
            }
            p.add(Shape::closed_line(ear_poly.to_vec(), Stroke::new(1.8, aura_col.gamma_multiply(0.72))));
        }

        // 4f. White domestic-shorthair head with photo-matched ASYMMETRIC charcoal-tabby bangs cap!
        draw_ellipse(p, head_c, s * 0.58, s * 0.49, tilt, white);
        draw_ellipse(p, hpt(0.0, 0.09), s * 0.54, s * 0.36, tilt, white);

        // Full dark crown across the top, swooping LOW down over the viewer's left brow/temple,
        // while leaving an open white forehead curve above the right eye (exact match to photo #2!).
        draw_ellipse(p, hpt(0.0, -0.40), s * 0.36, s * 0.12, tilt, charcoal);
        draw_ellipse(p, hpt(-0.30, -0.29), s * 0.29, s * 0.20, tilt - 0.32, charcoal);
        draw_ellipse(p, hpt(-0.44, -0.14), s * 0.15, s * 0.16, tilt - 0.18, charcoal); // low left brow swoop!
        draw_ellipse(p, hpt(0.32, -0.34), s * 0.23, s * 0.13, tilt + 0.34, charcoal); // higher right ear-base cap
        // Clean white forehead curve opening above the right eye (asymmetric side-part bangs!).
        draw_ellipse(p, hpt(0.14, -0.20), s * 0.21, s * 0.15, tilt + 0.18, white);
        // Crisp mackerel tabby stripes etched through the left bangs & crown!
        for si in 0..4 {
            let sf = si as f32 * 0.062;
            p.line_segment(
                [hpt(-0.10 - sf * 1.1, -0.40 + sf * 0.35), hpt(-0.22 - sf * 1.2, -0.20 + sf * 0.65)],
                Stroke::new(s * 0.023, stripe_dark.gamma_multiply(0.88)),
            );
        }
        for si in 0..2 {
            let sf = si as f32 * 0.07;
            p.line_segment(
                [hpt(0.18 + sf, -0.40 + sf * 0.3), hpt(0.40 + sf * 0.4, -0.28 + sf * 0.4)],
                Stroke::new(s * 0.021, stripe_dark.gamma_multiply(0.82)),
            );
        }
        // Neon aura outline around head.
        stroke_ellipse(p, head_c, s * 0.58, s * 0.49, tilt, Stroke::new(2.0 + beat * 1.4, aura_col.gamma_multiply(0.8)));

        // 4g. Prominent white whisker pads (whorls) + dark nose smudge + dark chin goatee (from photo!).
        let pad_l = hpt(-0.13, 0.15);
        let pad_r = hpt(0.13, 0.15);
        draw_ellipse(p, pad_l, s * 0.16, s * 0.115, tilt - 0.12, white);
        draw_ellipse(p, pad_r, s * 0.16, s * 0.115, tilt + 0.12, white);
        stroke_ellipse(p, pad_l, s * 0.16, s * 0.115, tilt - 0.12, Stroke::new(1.1, fur_shade));
        stroke_ellipse(p, pad_r, s * 0.16, s * 0.115, tilt + 0.12, Stroke::new(1.1, fur_shade));
        // Visible whisker-follicle dots on the whorls!
        for side in [-1.0f32, 1.0f32] {
            for &(dx, dy) in &[(0.11f32, 0.13f32), (0.17, 0.15), (0.12, 0.185), (0.185, 0.195)] {
                p.circle_filled(hpt(side * dx, dy), s * 0.011, charcoal.gamma_multiply(0.6));
            }
        }

        // Photo-matched dark nose tip & upper-lip smudge!
        let nose = [hpt(-0.072, 0.065), hpt(0.072, 0.065), hpt(0.0, 0.14)];
        fill_tri(p, nose, nose_dark);
        // Subtle dark smudge hugging the upper lip/nostrils like the photo.
        draw_ellipse(p, hpt(0.0, 0.11), s * 0.065, s * 0.032, tilt, nose_dark.gamma_multiply(0.75));
        // Cute little dark chin spot ("goatee") right under the mouth from the photo!
        draw_ellipse(p, hpt(0.0, 0.34), s * 0.095, s * 0.055, tilt, charcoal);

        // Vocal lip-sync mouth (driven strictly by vocal formants, NOT kicks!).
        let vocal = self.masterpieces.cat_vocal;
        let vowel = self.masterpieces.cat_vowel;
        if vocal > 0.08 {
            let open_rx = s * (0.055 + vocal * (0.065 + vowel * 0.085));
            let open_ry = s * (0.022 + vocal * (0.125 - vowel * 0.035));
            let mc = hpt(0.0, 0.215 + vocal * 0.045);
            draw_ellipse(p, mc, open_rx, open_ry, tilt, Color32::from_rgb(42, 12, 30));
            if vocal > 0.22 {
                let tongue_rx = open_rx * 0.66;
                let tongue_ry = (open_ry * 0.44).max(s * 0.016);
                draw_ellipse(p, hpt(0.0, 0.235 + vocal * 0.07), tongue_rx, tongue_ry, tilt, tongue_pink);
            }
            stroke_ellipse(p, mc, open_rx, open_ry, tilt, Stroke::new(1.6, stripe_dark));
        } else {
            let m_pts_l = [hpt(0.0, 0.14), hpt(-0.038, 0.215), hpt(-0.105, 0.225), hpt(-0.15, 0.19)];
            let m_pts_r = [hpt(0.0, 0.14), hpt(0.038, 0.215), hpt(0.105, 0.225), hpt(0.15, 0.19)];
            p.add(Shape::line(m_pts_l.to_vec(), Stroke::new(2.0, stripe_dark)));
            p.add(Shape::line(m_pts_r.to_vec(), Stroke::new(2.0, stripe_dark)));
        }

        // 4h. Long sweeping cheek whiskers (4 per side, vibrating with live waveform) + long arched eyebrow whiskers!
        let wave: Vec<f32> = self.recent(64).collect();
        for side in [-1.0f32, 1.0f32] {
            // 4 fine sweeping cheek whiskers rooted in the whisker whorls.
            for wi in 0..4 {
                let wf = wi as f32 - 1.5;
                let root_x = side * (0.14 + (wi % 2) as f32 * 0.05);
                let root_y = 0.145 + wf * 0.025;
                let mut wpts = Vec::with_capacity(8);
                for k in 0..8 {
                    let u = k as f32 / 7.0;
                    let sample = wave[(wi * 14 + k) % wave.len()].clamp(-1.0, 1.0);
                    let wx = root_x + side * u * (0.58 + (wi % 2) as f32 * 0.10);
                    // Graceful downward cat-whisker droop + live waveform ripple.
                    let wy = root_y + u * wf * 0.11 + u * u * 0.09 + sample * 0.065 * u;
                    wpts.push(hpt(wx, wy));
                }
                p.add(Shape::line(wpts.clone(), Stroke::new(3.0, aura_col.gamma_multiply(0.22))));
                p.add(Shape::line(wpts, Stroke::new(1.25, Color32::WHITE.gamma_multiply(0.92))));
            }
            // 2 long expressive eyebrow whiskers (superciliary vibrissae) arching up above each eye!
            for ei in 0..2 {
                let ef = ei as f32;
                let mut bpts = Vec::with_capacity(6);
                for k in 0..6 {
                    let u = k as f32 / 5.0;
                    let sample = wave[(ei * 19 + k) % wave.len()].clamp(-1.0, 1.0);
                    let bx = side * (0.17 + ef * 0.05 + u * (0.28 + ef * 0.08));
                    let by = -0.17 - ef * 0.02 - u * (0.26 - u * 0.08) + sample * 0.03 * u;
                    bpts.push(hpt(bx, by));
                }
                p.add(Shape::line(bpts, Stroke::new(1.1, Color32::WHITE.gamma_multiply(0.85))));
            }
        }

        // 4i. Expressive almond feline eyes (slanted slightly, dilating in pounce mode) + INSANE LASER BEAMS!
        let eye_l = hpt(-0.21, -0.045);
        let eye_r = hpt(0.21, -0.045);
        let laser_power = (self.masterpieces.cat_laser * 0.85 + bass * 0.55 + beat * 0.45).clamp(0.0, 1.3);
        let eye_glow = if laser_power > 0.45 {
            spectrum_rainbow((t * 0.7).rem_euclid(1.0))
        } else {
            Color32::from_rgb(174, 162, 92) // warm olive-hazel eyes matching the photos
        };

        for (ei, eye) in [eye_l, eye_r].into_iter().enumerate() {
            let slant = if ei == 0 { 0.18 } else { -0.18 };
            // Eye socket glow & dark feline eyeliner rim.
            p.circle_filled(eye, s * (0.145 + beat * 0.04), eye_glow.gamma_multiply(0.32 + beat * 0.3));
            draw_ellipse(p, eye, s * 0.125, s * 0.102, tilt + slant, stripe_dark);
            draw_ellipse(p, eye, s * 0.112, s * 0.090, tilt + slant, theme::lerp(eye_glow, Color32::WHITE, 0.25));
            // Pupils dilate huge in pounce mode (just like a real cat locking onto prey!).
            let pupil_w = s * (0.032 + pounce * 0.052 + beat * 0.025);
            let pupil_h = s * (0.080 + pounce * 0.008);
            draw_ellipse(p, eye, pupil_w, pupil_h, tilt, Color32::from_rgb(8, 8, 14));
            // Crisp glossy dual catchlights.
            p.circle_filled(eye + vec2(-s * 0.036, -s * 0.032), s * 0.027, Color32::WHITE);
            p.circle_filled(eye + vec2(s * 0.032, s * 0.024), s * 0.012, Color32::WHITE.gamma_multiply(0.75));
        }

        // BLAST TWIN VOLUMETRIC RAINBOW LASER BEAMS FROM BOTH EYES!
        if laser_power > 0.25 {
            let intensity = ((laser_power - 0.25) / 0.85).clamp(0.0, 1.0);
            let sweep = (t * 4.6).sin() * 0.42;
            let mut laser_mesh = Mesh::default();
            for (ei, eye) in [eye_l, eye_r].into_iter().enumerate() {
                let side = if ei == 0 { -1.0f32 } else { 1.0f32 };
                // Beams angle dynamically down-outward and sweep wildly across the screen!
                let ang = FRAC_PI_2 - side * (0.48 + sweep * side * 0.7) + (t * 9.0 + ei as f32).sin() * 0.06;
                let dir = vec2(ang.cos(), ang.sin());
                let perp = vec2(-dir.y, dir.x);
                let end = eye + dir * diag;
                let spread = s * (0.18 + intensity * 0.22);
                let col = spectrum_rainbow((t * 0.9 + ei as f32 * 0.35).rem_euclid(1.0));

                // Wide translucent volumetric laser cone.
                let idx = laser_mesh.vertices.len() as u32;
                laser_mesh.colored_vertex(eye, col.gamma_multiply(0.55 * intensity));
                laser_mesh.colored_vertex(end - perp * spread, Color32::TRANSPARENT);
                laser_mesh.colored_vertex(end + perp * spread, Color32::TRANSPARENT);
                laser_mesh.add_triangle(idx, idx + 1, idx + 2);

                // Blinding layered neon laser beam!
                p.line_segment([eye, end], Stroke::new(s * 0.14 * intensity, col.gamma_multiply(0.28 * intensity)));
                p.line_segment([eye, end], Stroke::new(s * 0.055 * intensity, theme::lerp(col, Color32::WHITE, 0.5).gamma_multiply(0.85 * intensity)));
                p.line_segment([eye, end], Stroke::new(s * 0.022 * intensity, Color32::WHITE.gamma_multiply(intensity)));

                // Starburst flare right on the eye!
                for k in 0..4 {
                    let fa = t * 5.0 + k as f32 * FRAC_PI_4;
                    let fv = vec2(fa.cos(), fa.sin()) * s * (0.22 * intensity);
                    p.line_segment([eye - fv, eye + fv], Stroke::new(2.2, Color32::WHITE.gamma_multiply(0.85 * intensity)));
                }
            }
            p.add(Shape::mesh(laser_mesh));
        }
    }
}

fn draw_ellipse(p: &Painter, center: Pos2, rx: f32, ry: f32, rot: f32, color: Color32) {
    const N: usize = 28;
    let (s, c) = rot.sin_cos();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..=N {
        let a = i as f32 / N as f32 * TAU;
        let lx = a.cos() * rx;
        let ly = a.sin() * ry;
        mesh.colored_vertex(center + vec2(lx * c - ly * s, lx * s + ly * c), color);
    }
    for i in 1..=N as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(mesh));
}

fn stroke_ellipse(p: &Painter, center: Pos2, rx: f32, ry: f32, rot: f32, stroke: Stroke) {
    const N: usize = 32;
    let (s, c) = rot.sin_cos();
    let pts: Vec<Pos2> = (0..N)
        .map(|i| {
            let a = i as f32 / N as f32 * TAU;
            let lx = a.cos() * rx;
            let ly = a.sin() * ry;
            center + vec2(lx * c - ly * s, lx * s + ly * c)
        })
        .collect();
    p.add(Shape::closed_line(pts, stroke));
}

fn fill_tri(p: &Painter, pts: [Pos2; 3], color: Color32) {
    let mut mesh = Mesh::default();
    for pt in pts {
        mesh.colored_vertex(pt, color);
    }
    mesh.add_triangle(0, 1, 2);
    p.add(Shape::mesh(mesh));
}

fn fill_convex_poly(p: &Painter, pts: &[Pos2], color: Color32) {
    if pts.len() < 3 {
        return;
    }
    let mut mesh = Mesh::default();
    for &pt in pts {
        mesh.colored_vertex(pt, color);
    }
    for i in 1..(pts.len() as u32 - 1) {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(mesh));
}

/// Draws a smoothly tapered feline tail ribbon with charcoal-tabby rings and a dark tip.
fn draw_tapered_tail(
    p: &Painter,
    pts: &[Pos2],
    widths: &[f32],
    white: Color32,
    charcoal: Color32,
    stripe: Color32,
    aura: Color32,
) {
    if pts.len() < 2 {
        return;
    }
    let build_ribbon = |pad: f32, col_fn: &dyn Fn(usize) -> Color32| {
        let mut mesh = Mesh::default();
        for i in 0..pts.len() {
            let dir = if i == 0 {
                pts[1] - pts[0]
            } else if i + 1 == pts.len() {
                pts[i] - pts[i - 1]
            } else {
                pts[i + 1] - pts[i - 1]
            };
            let len = dir.length().max(1e-4);
            let perp = vec2(-dir.y / len, dir.x / len) * (widths[i] + pad);
            let col = col_fn(i);
            let idx = mesh.vertices.len() as u32;
            mesh.colored_vertex(pts[i] - perp, col);
            mesh.colored_vertex(pts[i] + perp, col);
            if i > 0 {
                mesh.add_triangle(idx - 2, idx - 1, idx + 1);
                mesh.add_triangle(idx - 2, idx + 1, idx);
            }
        }
        mesh
    };
    p.add(Shape::mesh(build_ribbon(widths[0] * 0.32, &|_| aura)));
    p.add(Shape::mesh(build_ribbon(0.0, &|i| {
        if i + 3 >= pts.len() {
            stripe
        } else if i % 4 == 2 {
            charcoal
        } else {
            white
        }
    })));
    if let (Some(&tip), Some(&tw)) = (pts.last(), widths.last()) {
        p.circle_filled(tip, tw, stripe);
    }
}
