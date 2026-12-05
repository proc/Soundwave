//! Authentic 1999 *The Matrix* digital rain visualizer.
//!
//! Modeled closely after Simon Whiteley's original Matrix code typeface and CRT rain:
//! - Procedurally drawn, **horizontally mirrored** half-width Katakana, Arabic numerals and
//!   punctuation (no system-font dependency, guaranteed crisp & mirrored on every OS).
//! - Discrete quantized row-stepping heads with blinding white-mint phosphor bloom.
//! - Exponential CRT phosphor persistence decay (`white-mint → neon green → emerald → forest`).
//! - Authentic in-place glyph mutation with brief phosphor flares.
//! - Two parallax depth layers (distant dim streams behind crisp foreground rain) + subtle CRT
//!   scanline shimmer.
//! - Audio-reactive: each column maps to an FFT frequency band, brightening & accelerating with
//!   the music while kicks trigger fresh blazing heads and a subtle construct pulse.

use super::*;

const COLS: usize = 56;
const GRID_ROWS: usize = 36;
const BG_COLS: usize = 34;

#[derive(Clone, Copy)]
struct Cell {
    glyph: u8,
    /// 0.0 = dark, 1.0 = freshly struck by head.
    energy: f32,
    /// Brief extra luminance burst when a glyph mutates in-place.
    flare: f32,
}

impl Default for Cell {
    fn default() -> Self {
        Self { glyph: 0, energy: 0.0, flare: 0.0 }
    }
}

struct Column {
    /// Current head row (can be negative during dark pause before entering top, or >= GRID_ROWS
    /// while trailing off the bottom).
    head: i32,
    /// Fractional step accumulator toward next quantized row drop.
    acc: f32,
    /// Base rows per second.
    speed: f32,
    /// Phosphor decay rate (controls trail length).
    decay: f32,
    /// Wait time (in rows) before re-entering from the top.
    gap: i32,
    /// Mapped FFT band index.
    band: usize,
    cells: [Cell; GRID_ROWS],
}

struct BgStream {
    x_norm: f32,
    y_norm: f32,
    speed: f32,
    len: usize,
    seed: u32,
    band: usize,
}

pub(super) struct Matrix {
    cols: Vec<Column>,
    bg: Vec<BgStream>,
    /// Subtle CRT construct scanline pulse triggered on kicks.
    pulse: f32,
    scan_y: f32,
}

impl Matrix {
    pub(super) fn new() -> Self {
        Self {
            cols: Vec::with_capacity(COLS),
            bg: Vec::with_capacity(BG_COLS),
            pulse: 0.0,
            scan_y: 0.0,
        }
    }

    pub(super) fn is_idle(&self) -> bool {
        self.pulse < 0.01
    }
}

/// 36 authentic Matrix glyphs (half-width Katakana + numerals + symbols), defined as normalized
/// stroke segments `[x0, y0, x1, y1]` in `[0, 1] x [0, 1]`. Drawn horizontally mirrored just like
/// the 1999 film.
const GLYPHS: &[&[[f32; 4]]] = &[
    // ア (a)
    &[[0.16, 0.16, 0.84, 0.16], [0.84, 0.16, 0.62, 0.44], [0.48, 0.34, 0.48, 0.62], [0.48, 0.62, 0.24, 0.90]],
    // イ (i)
    &[[0.78, 0.14, 0.20, 0.56], [0.54, 0.38, 0.54, 0.90]],
    // ウ (u)
    &[[0.50, 0.10, 0.50, 0.28], [0.20, 0.28, 0.80, 0.28], [0.20, 0.28, 0.20, 0.52], [0.80, 0.28, 0.74, 0.64], [0.74, 0.64, 0.34, 0.90]],
    // エ (e)
    &[[0.22, 0.22, 0.78, 0.22], [0.50, 0.22, 0.50, 0.84], [0.16, 0.84, 0.84, 0.84]],
    // オ (o)
    &[[0.18, 0.32, 0.84, 0.32], [0.62, 0.12, 0.62, 0.88], [0.62, 0.88, 0.46, 0.82], [0.62, 0.34, 0.20, 0.78]],
    // カ (ka)
    &[[0.18, 0.32, 0.80, 0.32], [0.80, 0.32, 0.72, 0.86], [0.72, 0.86, 0.56, 0.80], [0.46, 0.12, 0.42, 0.56], [0.42, 0.56, 0.20, 0.88]],
    // キ (ki)
    &[[0.20, 0.34, 0.78, 0.26], [0.16, 0.60, 0.84, 0.50], [0.44, 0.12, 0.58, 0.90]],
    // ク (ku)
    &[[0.42, 0.12, 0.20, 0.48], [0.36, 0.24, 0.78, 0.24], [0.78, 0.24, 0.60, 0.66], [0.60, 0.66, 0.28, 0.90]],
    // ケ (ke)
    &[[0.36, 0.12, 0.18, 0.50], [0.30, 0.34, 0.84, 0.34], [0.60, 0.34, 0.52, 0.66], [0.52, 0.66, 0.32, 0.90]],
    // コ (ko)
    &[[0.22, 0.22, 0.78, 0.22], [0.78, 0.22, 0.78, 0.82], [0.22, 0.82, 0.78, 0.82]],
    // サ (sa)
    &[[0.16, 0.36, 0.84, 0.36], [0.34, 0.16, 0.34, 0.58], [0.66, 0.14, 0.66, 0.64], [0.66, 0.64, 0.42, 0.90]],
    // シ (shi)
    &[[0.22, 0.22, 0.42, 0.30], [0.18, 0.44, 0.38, 0.52], [0.24, 0.84, 0.58, 0.68], [0.58, 0.68, 0.82, 0.30]],
    // ス (su)
    &[[0.20, 0.20, 0.78, 0.20], [0.78, 0.20, 0.50, 0.60], [0.50, 0.60, 0.18, 0.88], [0.54, 0.56, 0.82, 0.86]],
    // セ (se)
    &[[0.16, 0.42, 0.84, 0.30], [0.84, 0.30, 0.64, 0.56], [0.38, 0.14, 0.38, 0.82], [0.38, 0.82, 0.80, 0.82]],
    // タ (ta)
    &[[0.44, 0.12, 0.20, 0.48], [0.38, 0.22, 0.78, 0.22], [0.78, 0.22, 0.56, 0.64], [0.56, 0.64, 0.26, 0.90], [0.34, 0.42, 0.60, 0.56]],
    // チ (chi)
    &[[0.74, 0.14, 0.24, 0.24], [0.16, 0.48, 0.84, 0.48], [0.52, 0.22, 0.52, 0.64], [0.52, 0.64, 0.28, 0.90]],
    // ツ (tsu)
    &[[0.22, 0.18, 0.32, 0.42], [0.46, 0.14, 0.54, 0.40], [0.80, 0.20, 0.62, 0.66], [0.62, 0.66, 0.34, 0.90]],
    // テ (te)
    &[[0.24, 0.18, 0.76, 0.18], [0.16, 0.42, 0.84, 0.42], [0.54, 0.42, 0.48, 0.72], [0.48, 0.72, 0.30, 0.90]],
    // ト (to)
    &[[0.36, 0.12, 0.36, 0.90], [0.36, 0.42, 0.78, 0.58]],
    // ナ (na)
    &[[0.16, 0.36, 0.84, 0.36], [0.54, 0.12, 0.52, 0.62], [0.52, 0.62, 0.28, 0.90]],
    // ニ (ni)
    &[[0.26, 0.32, 0.74, 0.32], [0.16, 0.74, 0.84, 0.74]],
    // ネ (ne)
    &[[0.50, 0.10, 0.50, 0.24], [0.22, 0.26, 0.78, 0.26], [0.78, 0.26, 0.20, 0.68], [0.50, 0.48, 0.50, 0.90], [0.54, 0.54, 0.82, 0.74]],
    // ノ (no)
    &[[0.74, 0.16, 0.56, 0.60], [0.56, 0.60, 0.24, 0.90]],
    // ハ (ha)
    &[[0.36, 0.24, 0.18, 0.84], [0.64, 0.24, 0.82, 0.84]],
    // ヒ (hi)
    &[[0.30, 0.46, 0.78, 0.34], [0.30, 0.14, 0.30, 0.82], [0.30, 0.82, 0.80, 0.82]],
    // フ (fu)
    &[[0.18, 0.22, 0.80, 0.22], [0.80, 0.22, 0.62, 0.64], [0.62, 0.64, 0.28, 0.90]],
    // ミ (mi)
    &[[0.26, 0.18, 0.74, 0.28], [0.24, 0.46, 0.72, 0.56], [0.20, 0.74, 0.80, 0.88]],
    // モ (mo)
    &[[0.24, 0.24, 0.76, 0.24], [0.16, 0.52, 0.84, 0.52], [0.46, 0.24, 0.46, 0.82], [0.46, 0.82, 0.78, 0.82]],
    // ヤ (ya)
    &[[0.16, 0.42, 0.84, 0.26], [0.84, 0.26, 0.66, 0.54], [0.36, 0.14, 0.56, 0.90]],
    // ラ (ra)
    &[[0.26, 0.18, 0.74, 0.18], [0.18, 0.38, 0.80, 0.38], [0.80, 0.38, 0.64, 0.70], [0.64, 0.70, 0.32, 0.90]],
    // リ (ri)
    &[[0.30, 0.18, 0.30, 0.58], [0.70, 0.16, 0.70, 0.64], [0.70, 0.64, 0.44, 0.90]],
    // ロ (ro)
    &[[0.22, 0.22, 0.78, 0.22], [0.78, 0.22, 0.78, 0.82], [0.78, 0.82, 0.22, 0.82], [0.22, 0.82, 0.22, 0.22]],
    // Numeral 0 (with slash)
    &[[0.24, 0.16, 0.76, 0.16], [0.76, 0.16, 0.76, 0.84], [0.76, 0.84, 0.24, 0.84], [0.24, 0.84, 0.24, 0.16], [0.28, 0.78, 0.72, 0.22]],
    // Numeral 2
    &[[0.22, 0.20, 0.78, 0.20], [0.78, 0.20, 0.78, 0.50], [0.78, 0.50, 0.22, 0.50], [0.22, 0.50, 0.22, 0.84], [0.22, 0.84, 0.78, 0.84]],
    // Numeral 5
    &[[0.78, 0.18, 0.22, 0.18], [0.22, 0.18, 0.22, 0.48], [0.22, 0.48, 0.78, 0.48], [0.78, 0.48, 0.78, 0.84], [0.78, 0.84, 0.22, 0.84]],
    // Numeral 7 / Symbol +
    &[[0.20, 0.18, 0.80, 0.18], [0.80, 0.18, 0.42, 0.88]],
];

/// Draws a single horizontally-mirrored Matrix glyph inside `cell_rect`.
fn draw_glyph(p: &Painter, cell_rect: Rect, glyph_idx: u8, stroke: Stroke) {
    let segs = GLYPHS[(glyph_idx as usize) % GLYPHS.len()];
    let (x0, y0) = (cell_rect.left(), cell_rect.top());
    let (w, h) = (cell_rect.width(), cell_rect.height());
    for &[ax, ay, bx, by] in segs {
        // Horizontal mirror (1.0 - x) matching the authentic 1999 Matrix encoding!
        let pa = pos2(x0 + (1.0 - ax) * w, y0 + ay * h);
        let pb = pos2(x0 + (1.0 - bx) * w, y0 + by * h);
        p.line_segment([pa, pb], stroke);
    }
}

/// Authentic 1999 CRT phosphor decay color curve:
/// 1.0 → blinding white-mint, 0.75 → neon Matrix green, 0.35 → CRT emerald, 0.0 → pitch black.
fn phosphor_color(brightness: f32) -> Color32 {
    let b = brightness.clamp(0.0, 1.0);
    if b > 0.84 {
        let t = (b - 0.84) / 0.16;
        theme::lerp(Color32::from_rgb(72, 255, 132), Color32::from_rgb(232, 255, 240), t)
    } else if b > 0.40 {
        let t = (b - 0.40) / 0.44;
        theme::lerp(Color32::from_rgb(12, 168, 56), Color32::from_rgb(72, 255, 132), t)
    } else {
        let t = b / 0.40;
        Color32::from_rgb((4.0 * t) as u8, (168.0 * t * t.sqrt()) as u8, (56.0 * t * t) as u8)
    }
}

impl Visualizer {
    pub(super) fn seed_matrix(&mut self) {
        for c in 0..COLS {
            let mut cells = [Cell::default(); GRID_ROWS];
            for cell in &mut cells {
                cell.glyph = ((self.rand() * GLYPHS.len() as f32) as u8) % GLYPHS.len() as u8;
            }
            let head = (self.rand() * (GRID_ROWS as f32 + 16.0)) as i32 - 12;
            let speed = 5.5 + self.rand() * 11.5;
            let decay = 0.48 + self.rand() * 0.72;
            let gap = 4 + (self.rand() * 16.0) as i32;
            // Pre-populate a realistic phosphor trail behind the initial head so it looks alive on frame 1!
            for (r, cell) in cells.iter_mut().enumerate() {
                let dist = head - r as i32;
                if (0..18).contains(&dist) {
                    cell.energy = (1.0 - dist as f32 / 18.0).powf(1.4);
                }
            }
            let acc = self.rand();
            let band = (c * BANDS / COLS).min(BANDS - 1);
            self.matrix.cols.push(Column { head, acc, speed, decay, gap, band, cells });
        }

        for i in 0..BG_COLS {
            let x_norm = (i as f32 + 0.5) / BG_COLS as f32 + (self.rand() - 0.5) * 0.015;
            let y_norm = self.rand() * 1.4 - 0.2;
            let speed = 0.08 + self.rand() * 0.14;
            let len = 8 + (self.rand() * 10.0) as usize;
            let seed = (self.rand() * 10_000.0) as u32;
            let band = (i * BANDS / BG_COLS).min(BANDS - 1);
            self.matrix.bg.push(BgStream { x_norm, y_norm, speed, len, seed, band });
        }
    }

    pub(super) fn step_matrix(&mut self, dt: f32, kicked: bool) {
        let mids = self.bands[18..48].iter().sum::<f32>() / 30.0;
        let speed_boost = 0.85 + self.level * 1.45 + self.beat * 0.75;

        if kicked {
            self.matrix.pulse = 1.0;
            self.matrix.scan_y = 0.0;
        } else {
            self.matrix.pulse = (self.matrix.pulse - dt * 2.6).max(0.0);
        }
        self.matrix.scan_y = (self.matrix.scan_y + dt * 1.4).min(1.2);

        // Background parallax streams.
        for bg in &mut self.matrix.bg {
            let e = self.bands[bg.band];
            bg.y_norm += bg.speed * (0.8 + e * 1.2 + self.beat * 0.4) * dt;
            if bg.y_norm > 1.45 {
                bg.y_norm = -0.35;
            }
        }

        // Foreground quantized cell-grid rain.
        let glyph_count = GLYPHS.len() as u8;
        let mut_rate = (0.65 + mids * 3.8 + self.beat * 2.2) * dt;
        let n_cols = self.matrix.cols.len();
        for ci in 0..n_cols {
            let band = self.matrix.cols[ci].band;
            let e = self.bands[band];
            let col_speed = self.matrix.cols[ci].speed * (speed_boost + e * 0.85);
            let decay = self.matrix.cols[ci].decay * (0.95 - e * 0.35).max(0.32);

            // Decay phosphor persistence & flare in all cells.
            for r in 0..GRID_ROWS {
                let cell = &mut self.matrix.cols[ci].cells[r];
                if cell.energy > 0.0 {
                    cell.energy = (cell.energy - decay * dt).max(0.0);
                }
                if cell.flare > 0.0 {
                    cell.flare = (cell.flare - dt * 4.5).max(0.0);
                }
            }

            // Authentic in-place glyph mutation (random cells mutate with a crisp phosphor flare!).
            let mutate_trials = if e > 0.35 { 3 } else { 1 };
            for _ in 0..mutate_trials {
                if self.rand() < mut_rate {
                    let r = ((self.rand() * GRID_ROWS as f32) as usize).min(GRID_ROWS - 1);
                    if self.matrix.cols[ci].cells[r].energy > 0.14 {
                        let g = ((self.rand() * glyph_count as f32) as u8) % glyph_count;
                        let cell = &mut self.matrix.cols[ci].cells[r];
                        cell.glyph = g;
                        cell.flare = 0.65;
                    }
                }
            }

            // Advance discrete quantized head step.
            self.matrix.cols[ci].acc += col_speed * dt;
            while self.matrix.cols[ci].acc >= 1.0 {
                self.matrix.cols[ci].acc -= 1.0;
                self.matrix.cols[ci].head += 1;
                let h = self.matrix.cols[ci].head;
                if h >= 0 && (h as usize) < GRID_ROWS {
                    let g = ((self.rand() * glyph_count as f32) as u8) % glyph_count;
                    let cell = &mut self.matrix.cols[ci].cells[h as usize];
                    cell.glyph = g;
                    cell.energy = 1.0;
                    cell.flare = 0.0;
                }
                let limit = GRID_ROWS as i32 + self.matrix.cols[ci].gap;
                if h > limit {
                    let new_gap = 3 + (self.rand() * 14.0) as i32;
                    let new_speed = 5.5 + self.rand() * 11.5;
                    let new_decay = 0.45 + self.rand() * 0.70;
                    let col = &mut self.matrix.cols[ci];
                    col.head = -1;
                    col.gap = new_gap;
                    col.speed = new_speed;
                    col.decay = new_decay;
                }
            }

            // On heavy kicks, re-ignite idle/waiting columns that have strong bass/band energy!
            if kicked && e > 0.42 && self.matrix.cols[ci].head > GRID_ROWS as i32 && self.rand() < 0.35 {
                self.matrix.cols[ci].head = 0;
                let g = ((self.rand() * glyph_count as f32) as u8) % glyph_count;
                let cell = &mut self.matrix.cols[ci].cells[0];
                cell.glyph = g;
                cell.energy = 1.0;
            }
        }
    }

    pub(super) fn draw_matrix(&self, p: &Painter, rect: Rect) {
        let (w, h) = (rect.width(), rect.height());

        // 1. Pitch-black CRT phosphor void with a faint emerald depth vignette.
        p.rect_filled(rect, 0, Color32::from_rgb(1, 5, 2));
        let bg_glow = (0.04 + self.level * 0.07 + self.matrix.pulse * 0.05).clamp(0.0, 0.2);
        p.circle_filled(rect.center(), w.max(h) * 0.62, Color32::from_rgb(8, 90, 32).gamma_multiply(bg_glow));

        // Compute authentic aspect-preserved cell geometry so glyphs never stretch or squash.
        let cell_w = w / COLS as f32;
        let cell_h = (cell_w * 1.28).max(11.0);
        let visible_rows = ((h / cell_h).ceil() as usize + 1).min(GRID_ROWS);

        // 2. Distant parallax rain layer (smaller, dimmer streams for 3D depth of field).
        let bg_cw = (cell_w * 0.68).max(6.0);
        let bg_ch = bg_cw * 1.28;
        for bg in &self.matrix.bg {
            let e = self.bands[bg.band];
            let x = rect.left() + bg.x_norm * w;
            let head_y = rect.top() + bg.y_norm * h;
            for k in 0..bg.len {
                let y = head_y - k as f32 * bg_ch;
                if y + bg_ch < rect.top() || y > rect.bottom() {
                    continue;
                }
                let fade = (1.0 - k as f32 / bg.len as f32).powf(1.5);
                let lum = (fade * (0.24 + e * 0.25)).clamp(0.0, 0.55);
                if lum < 0.04 {
                    continue;
                }
                let g = ((bg.seed.wrapping_add(k as u32 * 7).wrapping_add((self.time * 2.0) as u32)) % GLYPHS.len() as u32) as u8;
                let r = Rect::from_min_size(pos2(x, y), vec2(bg_cw, bg_ch));
                draw_glyph(p, r, g, Stroke::new(1.0, phosphor_color(lum).gamma_multiply(0.55)));
            }
        }

        // 3. Foreground authentic quantized Matrix rain!
        let stroke_base = (cell_w * 0.088).clamp(1.15, 2.4);
        let bloom_stroke = stroke_base * 3.1;
        for (ci, col) in self.matrix.cols.iter().enumerate() {
            let x = rect.left() + ci as f32 * cell_w;
            let band_e = self.bands[col.band];
            for r in 0..visible_rows {
                let cell = col.cells[r];
                if cell.energy < 0.025 {
                    continue;
                }
                let y = rect.top() + r as f32 * cell_h;
                let is_head = col.head == r as i32;
                let cell_rect = Rect::from_min_size(pos2(x + cell_w * 0.08, y + cell_h * 0.06), vec2(cell_w * 0.84, cell_h * 0.88));

                // Boost brightness subtly with column's FFT band energy & mutation flare.
                let lum = (cell.energy * (0.78 + band_e * 0.36) + cell.flare * 0.45).clamp(0.0, 1.0);
                let core_col = if is_head {
                    Color32::from_rgb(232, 255, 242)
                } else {
                    phosphor_color(lum)
                };

                // CRT phosphor bloom on bright/fresh glyphs and blazing heads.
                if is_head {
                    let halo_r = cell_w * (0.95 + self.beat * 0.35);
                    p.circle_filled(
                        cell_rect.center(),
                        halo_r,
                        Color32::from_rgb(76, 255, 138).gamma_multiply((0.22 + band_e * 0.16 + self.beat * 0.14).clamp(0.0, 0.55)),
                    );
                    draw_glyph(p, cell_rect, cell.glyph, Stroke::new(bloom_stroke, Color32::from_rgb(64, 255, 128).gamma_multiply(0.32)));
                    draw_glyph(p, cell_rect, cell.glyph, Stroke::new(stroke_base * 1.25, core_col));
                } else {
                    if lum > 0.45 {
                        draw_glyph(p, cell_rect, cell.glyph, Stroke::new(bloom_stroke, core_col.gamma_multiply(0.14 * lum)));
                    }
                    draw_glyph(p, cell_rect, cell.glyph, Stroke::new(stroke_base, core_col));
                }
            }
        }

        // 4. Subtle kick-triggered CRT construct scan-wave & horizontal scanlines.
        if self.matrix.pulse > 0.02 && self.matrix.scan_y <= 1.05 {
            let sy = rect.top() + self.matrix.scan_y * h;
            let a = (self.matrix.pulse * 0.22).clamp(0.0, 0.3);
            p.line_segment([pos2(rect.left(), sy), pos2(rect.right(), sy)], Stroke::new(10.0, Color32::from_rgb(64, 255, 128).gamma_multiply(a * 0.35)));
            p.line_segment([pos2(rect.left(), sy), pos2(rect.right(), sy)], Stroke::new(1.5, Color32::from_rgb(190, 255, 210).gamma_multiply(a)));
        }

        // Faint CRT scanlines across the viewport.
        let scan_step = 4.0f32;
        let mut sy = rect.top();
        let scan_col = Color32::from_rgba_unmultiplied(0, 0, 0, 38);
        while sy < rect.bottom() {
            p.line_segment([pos2(rect.left(), sy), pos2(rect.right(), sy)], Stroke::new(1.0, scan_col));
            sy += scan_step;
        }
    }
}
