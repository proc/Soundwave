//! The "scene" visualizations: full-frame animated worlds driven by the same analysis as the
//! graphs (band levels, band history, level and the kick pulse).
//!
//! - **Hyperspace:** a tunnel of rings rushing at the viewer; each ring is a snapshot of the
//!   spectrum bent around a circle, so the tunnel walls are the music's recent history.
//! - **Galaxy:** a three-armed spiral of stars, bass in the core and treble at the rim; each star
//!   brightens with its band and the whole disc spins faster with the music.
//! - **Fireworks:** kicks launch rockets that burst into falling, flickering sparks.
//! - **Aurora:** curtains of light swaying over a mountain ridge, their height following
//!   slowly-smoothed bands.
//! - **Synthwave:** a striped sunset over a neon wireframe landscape whose hills are the
//!   spectrum history scrolling toward you, with a flat road down the middle.

use super::*;

const STARS: usize = 1500;
const SKY_STARS: usize = 180;
const RINGS: usize = 44;
const RING_PTS: usize = 72;
const MAX_SPARKS: usize = 2600;
/// Fireworks gravity, in screen heights per second².
const GRAVITY: f32 = 0.9;

struct Ring {
    /// 1 = far end of the tunnel, 0 = at the viewer.
    depth: f32,
    shape: [f32; RING_PTS],
    spin: f32,
    hue: f32,
}

struct Star {
    r: f32,
    theta: f32,
    band: usize,
    size: f32,
    phase: f32,
}

/// Fireworks objects live in screen-height units: x from 0 to the aspect ratio, y up from the
/// bottom.
struct Rocket {
    pos: Vec2,
    vel: Vec2,
    hue: f32,
}

struct Spark {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max_life: f32,
    size: f32,
    color: Color32,
    drag: f32,
}

pub(super) struct Scenes {
    rings: Vec<Ring>,
    tunnel_speed: f32,
    stars: Vec<Star>,
    galaxy_spin: f32,
    pub(super) sky: Vec<(Vec2, f32)>,
    rockets: Vec<Rocket>,
    sparks: Vec<Spark>,
    /// Burst flashes: position, age, color.
    flashes: Vec<(Vec2, f32, Color32)>,
    launch_cool: f32,
    /// Width / height of the last fireworks area, so launches span the screen.
    aspect: f32,
    /// Heavily smoothed bands for the slow, flowing aurora.
    slow: [f32; BANDS],
}

impl Scenes {
    pub(super) fn new() -> Self {
        Self {
            rings: Vec::with_capacity(RINGS + 2),
            tunnel_speed: 0.2,
            stars: Vec::with_capacity(STARS),
            galaxy_spin: 0.0,
            sky: Vec::with_capacity(SKY_STARS),
            rockets: Vec::new(),
            sparks: Vec::with_capacity(MAX_SPARKS),
            flashes: Vec::new(),
            launch_cool: 0.0,
            aspect: 16.0 / 9.0,
            slow: [0.0; BANDS],
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.rockets.is_empty() && self.sparks.is_empty() && self.flashes.is_empty()
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Bounces 0 → 1 → 0, for colors that cycle through the gradient without a seam.
fn tri(x: f32) -> f32 {
    (x.rem_euclid(1.0) * 2.0 - 1.0).abs()
}

impl Visualizer {
    /// Places the galaxy's stars and the night sky (called once).
    pub(super) fn seed_scenes(&mut self) {
        for i in 0..STARS {
            let halo = i % 7 == 0;
            let r = if halo { 0.15 + self.rand() * 0.9 } else { 0.03 + self.rand().powf(1.5) * 0.97 };
            let arm = (i % 3) as f32 * TAU / 3.0;
            let jitter = (self.rand() - 0.5) * (0.35 + r * 0.45);
            let theta = if halo { self.rand() * TAU } else { arm + r * 5.5 + jitter };
            let band = ((r.min(1.0) * (BANDS - 1) as f32) as usize).min(BANDS - 1);
            let size = 0.5 + self.rand() * 1.3;
            let phase = self.rand() * TAU;
            self.scenes.stars.push(Star { r, theta, band, size, phase });
        }
        for _ in 0..SKY_STARS {
            let p = vec2(self.rand(), self.rand());
            let phase = self.rand() * TAU;
            self.scenes.sky.push((p, phase));
        }
    }

    pub(super) fn step_scenes(&mut self, dt: f32, kicked: bool) {
        let k = (dt * 1.5).min(1.0);
        for b in 0..BANDS {
            self.scenes.slow[b] += (self.bands[b] - self.scenes.slow[b]) * k;
        }

        // Hyperspace: rings fly toward the viewer; new ones appear at the far end.
        let target = 0.22 + self.level * 2.0 + self.beat * 0.8;
        let sc = &mut self.scenes;
        sc.tunnel_speed += (target - sc.tunnel_speed) * (dt * 3.0).min(1.0);
        for r in &mut sc.rings {
            r.depth -= sc.tunnel_speed * dt;
        }
        sc.rings.retain(|r| r.depth > 0.0);
        let spacing = 1.0 / RINGS as f32;
        loop {
            let next = sc.rings.last().map_or(spacing, |r| r.depth + spacing);
            if next > 1.0 {
                break;
            }
            let mut shape = [0.0; RING_PTS];
            for (k, s) in shape.iter_mut().enumerate() {
                // Mirrored around the ring: treble at the top, bass at the bottom.
                let u = k as f32 / RING_PTS as f32;
                let m = if u < 0.5 { u * 2.0 } else { (1.0 - u) * 2.0 };
                *s = self.bands[((1.0 - m) * (BANDS - 1) as f32) as usize];
            }
            sc.rings.push(Ring { depth: next, shape, spin: self.time * 0.3, hue: self.time * 0.07 });
        }

        // Galaxy: rigid rotation (differential rotation would wind the arms up over time).
        sc.galaxy_spin += dt * (0.08 + self.level * 1.0 + self.beat * 0.6);

        // Fireworks: launch on kicks, and now and then anyway while music plays.
        sc.launch_cool -= dt;
        let periodic = self.level > 0.04 && sc.launch_cool < -1.1;
        if (kicked || periodic) && sc.launch_cool <= 0.0 && sc.rockets.len() < 6 {
            sc.launch_cool = 0.3;
            let x = self.scenes.aspect * (0.2 + 0.6 * self.rand());
            let vel = vec2((self.rand() - 0.5) * 0.2, 0.95 + 0.3 * self.rand());
            let hue = self.rand();
            self.scenes.rockets.push(Rocket { pos: vec2(x, 0.0), vel, hue });
        }
        let mut bursts = Vec::new();
        for r in &mut self.scenes.rockets {
            r.vel.y -= GRAVITY * dt;
            r.pos += r.vel * dt;
            if r.vel.y < 0.08 {
                bursts.push((r.pos, r.hue));
            }
        }
        self.scenes.rockets.retain(|r| r.vel.y >= 0.08);
        let trails: Vec<(Vec2, Vec2)> = self.scenes.rockets.iter().map(|r| (r.pos, r.vel)).collect();
        for (pos, vel) in trails {
            if self.scenes.sparks.len() < MAX_SPARKS {
                let jitter = vec2(self.rand() - 0.5, self.rand() - 0.5) * 0.05;
                self.scenes.sparks.push(Spark {
                    pos,
                    vel: -vel * 0.08 + jitter,
                    life: 0.5,
                    max_life: 0.5,
                    size: 1.3,
                    color: Color32::from_rgb(255, 214, 160),
                    drag: 3.0,
                });
            }
        }
        for (pos, hue) in bursts {
            self.explode(pos, hue);
        }
        for s in &mut self.scenes.sparks {
            s.vel.y -= GRAVITY * 0.3 * dt;
            s.vel *= (1.0 - s.drag * dt).max(0.0);
            s.pos += s.vel * dt;
            s.life -= dt;
        }
        self.scenes.sparks.retain(|s| s.life > 0.0);
        for f in &mut self.scenes.flashes {
            f.1 += dt;
        }
        self.scenes.flashes.retain(|f| f.1 < 0.35);
    }

    pub(super) fn explode(&mut self, pos: Vec2, hue: f32) {
        let n = (90.0 + self.level * 400.0).min(220.0) as usize;
        let base = theme::gradient(hue);
        let alt = theme::gradient((hue + 0.45).fract());
        let ring = self.rand() < 0.3; // some shells burst into a hollow ring
        let power = 0.35 + 0.15 * self.rand() + self.beat * 0.15;
        for i in 0..n {
            if self.scenes.sparks.len() >= MAX_SPARKS {
                break;
            }
            let a = self.rand() * TAU;
            let speed = if ring { power } else { power * self.rand().sqrt() };
            let life = 1.1 + self.rand() * 0.9;
            let color = if i % 5 == 0 { alt } else { theme::lerp(base, Color32::WHITE, self.rand() * 0.35) };
            let size = 1.2 + self.rand() * 1.4;
            self.scenes.sparks.push(Spark { pos, vel: vec2(a.cos(), a.sin()) * speed, life, max_life: life, size, color, drag: 1.1 });
        }
        self.scenes.flashes.push((pos, 0.0, base));
    }

    pub(super) fn draw_hyperspace(&self, p: &Painter, rect: Rect) {
        let c0 = rect.center();
        let m = rect.width().max(rect.height()) * 0.5;
        let mut prev: Option<Vec<Pos2>> = None;
        // Far to near, so near rings draw on top.
        for ring in self.scenes.rings.iter().rev() {
            let z = ring.depth;
            let fade = ((1.0 - z) * 1.4).min(1.0) * (z / 0.06).min(1.0);
            if fade < 0.01 {
                prev = None;
                continue;
            }
            let persp = 0.09 / (z + 0.03);
            // The far end of the tunnel drifts, so it seems to curve.
            let bend = vec2((self.time * 0.45 + z * 2.6).sin(), (self.time * 0.31 + z * 2.1).cos() * 0.6) * m * 0.35 * z * z;
            let c = c0 + bend;
            let pts: Vec<Pos2> = ring
                .shape
                .iter()
                .enumerate()
                .map(|(k, v)| {
                    let a = k as f32 / RING_PTS as f32 * TAU + ring.spin - FRAC_PI_2;
                    c + vec2(a.cos(), a.sin()) * m * persp * (1.0 + v * 0.55)
                })
                .collect();
            let col = theme::gradient(tri(ring.hue));
            let w = 0.8 + (1.0 - z) * 2.2;
            p.add(Shape::closed_line(pts.clone(), Stroke::new(w * 3.5, col.gamma_multiply(0.07 * fade))));
            p.add(Shape::closed_line(pts.clone(), Stroke::new(w, col.gamma_multiply(fade))));
            if let Some(prev) = &prev {
                for k in (0..RING_PTS).step_by(6) {
                    p.line_segment([prev[k], pts[k]], Stroke::new(w * 0.6, col.gamma_multiply(0.35 * fade)));
                }
            }
            prev = Some(pts);
        }
    }

    pub(super) fn draw_galaxy(&self, p: &Painter, rect: Rect) {
        let c = rect.center();
        let rx = (rect.width() * 0.46).min(rect.height() * 1.05);
        let ry = rx * 0.42;
        let (ts, tc) = (-0.3f32).sin_cos();
        let bass = self.bands[..8].iter().sum::<f32>() / 8.0;
        for i in 0..12 {
            let f = i as f32 / 12.0;
            let col = theme::lerp(theme::ACCENT3, theme::ACCENT2, f).gamma_multiply((0.05 + bass * 0.07) * (1.0 - f));
            p.circle_filled(c, rx * (0.02 + f * 0.18) * (1.0 + self.beat * 0.4), col);
        }
        let spin = self.scenes.galaxy_spin;
        // Stars are sized for a ~400 px disc and grow with it.
        let scale = (rx / 400.0).clamp(0.8, 2.6);
        let place = |st: &Star| {
            let (s, co) = (st.theta + spin).sin_cos();
            let (lx, ly) = (co * st.r * rx, s * st.r * ry);
            c + vec2(lx * tc - ly * ts, lx * ts + ly * tc)
        };
        // Dust: big faint clouds along the arms, drawn first so stars sit on top.
        for st in self.scenes.stars.iter().step_by(9) {
            let e = self.bands[st.band];
            let col = theme::gradient((st.r * 1.1).min(1.0)).gamma_multiply(0.035 + e * 0.05);
            p.circle_filled(place(st), (10.0 + st.size * 10.0) * scale * (1.0 - st.r * 0.4), col);
        }
        for st in &self.scenes.stars {
            let pos = place(st);
            let e = self.bands[st.band];
            let twinkle = 0.8 + 0.2 * (self.time * 3.0 + st.phase).sin();
            let a = ((0.32 + e * e * 1.2) * twinkle).min(1.0);
            let col = theme::lerp(theme::gradient(st.r.min(1.0)), Color32::WHITE, e * 0.45).gamma_multiply(a);
            p.circle_filled(pos, st.size * (0.7 + e * 1.3) * scale, col);
        }
        p.circle_filled(c, rx * 0.007 * (1.0 + bass), Color32::WHITE.gamma_multiply(0.85));
    }

    pub(super) fn draw_fireworks(&mut self, p: &Painter, rect: Rect) {
        let h = rect.height().max(1.0);
        self.scenes.aspect = (rect.width() / h).max(0.2);
        let to = |v: Vec2| pos2(rect.left() + v.x * h, rect.bottom() - v.y * h);
        for (pos, age, col) in &self.scenes.flashes {
            let a = 1.0 - age / 0.35;
            p.circle_filled(to(*pos), h * 0.12 * (0.5 + age * 2.0), col.gamma_multiply(0.12 * a));
        }
        for s in &self.scenes.sparks {
            let f = (s.life / s.max_life).clamp(0.0, 1.0);
            // Embers flicker as they die.
            let flicker = if f < 0.3 { 0.5 + 0.5 * (s.life * 40.0 + s.size * 7.0).sin() } else { 1.0 };
            let col = s.color.gamma_multiply(f.sqrt() * flicker);
            let head = to(s.pos);
            p.line_segment([to(s.pos - s.vel * 0.07), head], Stroke::new(s.size * f.max(0.3), col.gamma_multiply(0.55)));
            p.circle_filled(head, s.size * 0.7 * f.max(0.4), col);
        }
        for r in &self.scenes.rockets {
            p.circle_filled(to(r.pos), 2.2, Color32::from_rgb(255, 230, 190));
        }
    }

    pub(super) fn draw_aurora(&self, p: &Painter, rect: Rect) {
        let (w, h) = (rect.width(), rect.height());
        let t = self.time;
        for (pos, phase) in &self.scenes.sky {
            let a = 0.25 + 0.25 * (t * 1.7 + phase).sin();
            p.circle_filled(pos2(rect.left() + pos.x * w, rect.top() + pos.y * h * 0.8), 0.9, Color32::WHITE.gamma_multiply(a));
        }
        const N: usize = 140;
        let layers = [Color32::from_rgb(52, 211, 153), theme::ACCENT, theme::ACCENT2, theme::ACCENT3];
        for (li, col) in layers.into_iter().enumerate() {
            let lf = li as f32;
            let mut mesh = Mesh::default();
            let mut edge = Vec::with_capacity(N + 1);
            for i in 0..=N {
                let u = i as f32 / N as f32;
                let base = rect.top()
                    + h * (0.5 + lf * 0.07)
                    + h * 0.09 * (u * 2.7 + t * 0.21 * (1.0 + lf * 0.3) + lf * 1.7).sin()
                    + h * 0.035 * (u * 7.9 - t * 0.47 + lf * 2.3).sin();
                let b = (((u * 0.8 + lf * 0.07) * (BANDS - 1) as f32) as usize).min(BANDS - 1);
                let e = self.scenes.slow[b];
                // Vertical rays drifting along the curtain.
                let ray = 0.55 + 0.45 * ((u * 47.0 + t * (0.5 + lf * 0.15)).sin() * (u * 19.0 - t * 0.33 + lf).sin());
                let height = h * (0.1 + e * 0.5) * (0.7 + 0.3 * ray);
                let a = (0.18 + e * 0.6) * ray * (1.0 - lf * 0.12);
                let x = rect.left() + u * w;
                let idx = mesh.vertices.len() as u32;
                mesh.colored_vertex(pos2(x, base + h * 0.015), Color32::TRANSPARENT);
                mesh.colored_vertex(pos2(x, base), col.gamma_multiply(a));
                // Real aurorae fade to violet at the top.
                mesh.colored_vertex(pos2(x, base - height * 0.4), theme::lerp(col, theme::ACCENT2, 0.4).gamma_multiply(a * 0.45));
                mesh.colored_vertex(pos2(x, base - height), Color32::TRANSPARENT);
                if i > 0 {
                    for s in 0..3 {
                        let (pa, qa) = (idx - 4 + s, idx + s);
                        mesh.add_triangle(pa, qa, pa + 1);
                        mesh.add_triangle(qa, qa + 1, pa + 1);
                    }
                }
                edge.push(pos2(x, base));
            }
            p.add(Shape::mesh(mesh));
            p.add(Shape::line(edge, Stroke::new(1.2, col.gamma_multiply(0.3))));
        }
        // Mountain silhouette.
        let mut mesh = Mesh::default();
        let ground = Color32::from_rgba_unmultiplied(6, 6, 14, 248);
        let ridge = |u: f32| {
            rect.bottom() - h * (0.1 + 0.06 * (u * 5.1 + 1.0).sin() + 0.035 * (u * 13.7).sin() + 0.02 * (u * 31.0 + 2.0).sin())
        };
        const M: usize = 90;
        for i in 0..M {
            let (u0, u1) = (i as f32 / M as f32, (i + 1) as f32 / M as f32);
            let (x0, x1) = (rect.left() + u0 * w, rect.left() + u1 * w);
            quad(&mut mesh, [pos2(x0, ridge(u0)), pos2(x1, ridge(u1)), pos2(x1, rect.bottom()), pos2(x0, rect.bottom())], [ground; 4]);
        }
        p.add(Shape::mesh(mesh));
    }

    pub(super) fn draw_synthwave(&self, p: &Painter, rect: Rect) {
        let (w, h) = (rect.width(), rect.height());
        let cx = rect.center().x;
        let hz = rect.top() + h * 0.5;
        let mut mesh = Mesh::default();
        gradient_rect(
            &mut mesh,
            Rect::from_min_max(rect.min, pos2(rect.right(), hz)),
            Color32::from_rgba_unmultiplied(14, 6, 34, 235),
            Color32::from_rgba_unmultiplied(92, 22, 92, 235),
        );
        p.add(Shape::mesh(mesh));
        for (pos, phase) in self.scenes.sky.iter().take(90) {
            let a = 0.2 + 0.2 * (self.time * 1.3 + phase).sin();
            p.circle_filled(pos2(rect.left() + pos.x * w, rect.top() + pos.y * (hz - rect.top()) * 0.7), 0.8, Color32::WHITE.gamma_multiply(a));
        }

        // Striped sun sinking into the horizon; the stripes scroll down.
        let r = h * 0.21 * (1.0 + self.beat * 0.04);
        let sc = pos2(cx, hz - r * 0.55);
        for i in 0..8 {
            let f = i as f32 / 8.0;
            p.circle_filled(sc, r * (1.05 + f * 0.6), theme::ACCENT3.gamma_multiply(0.035 * (1.0 - f)));
        }
        let mut sun = Mesh::default();
        const SLICES: usize = 72;
        for i in 0..SLICES {
            let y0 = sc.y - r + i as f32 * 2.0 * r / SLICES as f32;
            if y0 >= hz {
                break;
            }
            let y1 = (y0 + 2.0 * r / SLICES as f32).min(hz);
            let v = (i as f32 + 0.5) / SLICES as f32;
            if v > 0.45 {
                let s = ((v - 0.45) * 12.0 - self.time * 0.7).rem_euclid(1.0);
                if s < (v - 0.45) * 1.2 {
                    continue;
                }
            }
            // Trapezoid slices follow the circle's edge exactly.
            let half = |y: f32| (r * r - (y - sc.y).powi(2)).max(0.0).sqrt();
            let (h0, h1) = (half(y0), half(y1));
            let col = theme::lerp(Color32::from_rgb(254, 226, 120), theme::ACCENT3, v);
            quad(&mut sun, [pos2(cx - h0, y0), pos2(cx + h0, y0), pos2(cx + h1, y1), pos2(cx - h1, y1)], [col; 4]);
        }
        p.add(Shape::mesh(sun));

        // Ground and the scrolling wireframe landscape.
        let ground = Color32::from_rgba_unmultiplied(8, 3, 20, 250);
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), hz), rect.max), 0, ground);
        const DEPTH: usize = 36;
        const U: usize = 49;
        const STEP: usize = 2; // history rows between ridges
        let k = (self.row_count % STEP as u64) as usize;
        let frac = (k as f32 + self.row_acc * ROW_RATE) / STEP as f32;
        let latest = self.rows_head + ROWS - 1;
        let proj = |u: f32, z: f32, lift: f32| {
            let pz = 0.07 / (z + 0.07);
            pos2(cx + u * w * 1.2 * pz, hz + (rect.bottom() - hz) * pz - lift * h * 0.3 * pz)
        };
        let mut prev: Option<Vec<Pos2>> = None;
        for j in 0..DEPTH {
            // j = 0 is the newest row, at the horizon; rows move toward the viewer.
            let z = 1.0 - (j as f32 + frac) / DEPTH as f32;
            let frame = &self.rows[(latest + ROWS * 4 - k - STEP * j) % ROWS];
            let pts: Vec<Pos2> = (0..U)
                .map(|i| {
                    let u = i as f32 / (U - 1) as f32 * 2.0 - 1.0;
                    let a = u.abs();
                    let b = ((a * (BANDS - 1) as f32) as usize).min(BANDS - 1);
                    proj(u, z, frame[b] * smoothstep(0.1, 0.5, a) * (1.0 + 0.4 * a))
                })
                .collect();
            let fade = (1.0 - z).powf(0.8);
            if let Some(prev) = &prev {
                let mut strip = Mesh::default();
                for i in 0..U - 1 {
                    quad(&mut strip, [prev[i], prev[i + 1], pts[i + 1], pts[i]], [ground; 4]);
                }
                p.add(Shape::mesh(strip));
                let far_fade = (1.0 - (z + 1.0 / DEPTH as f32)).max(0.0).powf(0.8);
                p.add(Shape::line(prev.clone(), Stroke::new(1.0 + far_fade, theme::ACCENT3.gamma_multiply(0.25 + 0.75 * far_fade))));
                for i in (0..U).step_by(4) {
                    p.line_segment([prev[i], pts[i]], Stroke::new(0.8 + fade, theme::ACCENT.gamma_multiply(0.15 + 0.6 * fade)));
                }
            }
            prev = Some(pts);
        }
        if let Some(last) = prev {
            p.add(Shape::line(last, Stroke::new(2.0, theme::ACCENT3)));
        }
        p.line_segment([pos2(rect.left(), hz), pos2(rect.right(), hz)], Stroke::new(1.5, theme::ACCENT3.gamma_multiply(0.9)));
        p.line_segment([pos2(rect.left(), hz), pos2(rect.right(), hz)], Stroke::new(8.0, theme::ACCENT3.gamma_multiply(0.12)));
    }
}
