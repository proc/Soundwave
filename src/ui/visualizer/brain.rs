//! Brain: a slowly turning, translucent 3D wireframe brain listening to the music.
//!
//! Both hemispheres are glassy wire meshes with folded gyri; the cerebellum (its rings are the
//! folia), the brainstem and the deep structures (thalamus, basal ganglia, amygdala, hippocampus,
//! nucleus accumbens) float inside. Thousands of neurons fire through the volume.
//!
//! Each region is driven by the musical feature the neuroscience of music links it to:
//!
//! - **Ascending auditory pathway:** cochlea → cochlear nucleus → inferior colliculus → thalamus
//!   (MGN) → auditory cortex, with an impulse sent up it on every onset. The cochlea and the
//!   primary auditory cortex are both *tonotopic*: each place answers to one frequency (cochlear
//!   base and posterior cortex = high, apex and anterior cortex = low), so the spectrum is mapped
//!   onto them exactly.
//! - **Rhythm:** the basal ganglia and premotor cortex / SMA fire just *before* a predicted beat
//!   once the tempo is steady (beat prediction); the motor cortex fires on the beat (the urge to
//!   move); the cerebellum on every onset (fine timing).
//! - **Melody and voice:** Wernicke's area follows voice-range energy and its syllabic flutter;
//!   Broca's area tonal (harmonic) content; the parietal cortex pitch-contour movement; the
//!   temporal association cortex timbre richness.
//! - **Prediction, memory, emotion:** the prefrontal cortex lights on surprise (the spectrum
//!   departing from what it has been); the hippocampus on repetition (the spectrum matching one
//!   from 1–5 s ago); the amygdala on loudness surges and harsh transients; the nucleus
//!   accumbens on reward, peaking when a build-up drops ("chills").
//! - **Senses:** the somatosensory cortex feels the sub-bass; the visual cortex follows
//!   brightness (treble), standing in for musical imagery.
//!
//! Neurons are leaky integrate-and-fire cells driven by their region's activation. Their spikes
//! travel to neighbors along local links, and white-matter tracts (arcuate fasciculus,
//! cerebello-thalamo-cortical loop, mesolimbic pathway…) carry pulses between regions. The
//! language and auditory tracts run in the left hemisphere, where they are lateralized.
//!
//! Coordinates: x runs front (−) to back (+), y top (−) to bottom (+), z from the right
//! hemisphere (−) to the left (+). The 2D maps below are the lateral (side) projection.

use std::f32::consts::{FRAC_PI_2, PI};

use egui::{Align2, FontId};

use super::*;

const MAX_LOCAL_PULSES: usize = 900;
const MAX_TRACT_PULSES: usize = 260;

const PFC: usize = 0;
const PREMOTOR: usize = 1;
const MOTOR: usize = 2;
const SOMATO: usize = 3;
const PARIETAL: usize = 4;
const VISUAL: usize = 5;
const AUDITORY: usize = 6;
const WERNICKE: usize = 7;
const BROCA: usize = 8;
const TEMPORAL: usize = 9;
const CEREBELLUM: usize = 10;
const BRAINSTEM: usize = 11;
const THALAMUS: usize = 12;
const BASAL: usize = 13;
const AMYGDALA: usize = 14;
const HIPPO: usize = 15;
const ACCUMBENS: usize = 16;
const REGIONS: usize = 17;
/// Regions from here on lie deep inside.
const FIRST_DEEP: usize = THALAMUS;
/// Label id for the cochlea, which is not a brain region.
const COCHLEA_LABEL: usize = REGIONS;

struct RegionInfo {
    name: &'static str,
    role: &'static str,
    rgb: [u8; 3],
}

const INFO: [RegionInfo; REGIONS] = [
    RegionInfo { name: "Prefrontal cortex", role: "expectation · surprise", rgb: [129, 140, 248] },
    RegionInfo { name: "Premotor · SMA", role: "beat prediction · groove", rgb: [56, 189, 248] },
    RegionInfo { name: "Motor cortex", role: "urge to move", rgb: [34, 211, 238] },
    RegionInfo { name: "Somatosensory", role: "felt bass", rgb: [45, 212, 191] },
    RegionInfo { name: "Parietal cortex", role: "pitch contour", rgb: [163, 230, 53] },
    RegionInfo { name: "Visual cortex", role: "imagery · brightness", rgb: [250, 204, 21] },
    RegionInfo { name: "Auditory cortex", role: "pitch · tonotopic map", rgb: [251, 146, 60] },
    RegionInfo { name: "Wernicke's area", role: "voice · lyrics", rgb: [244, 114, 182] },
    RegionInfo { name: "Broca's area", role: "harmony · musical syntax", rgb: [232, 121, 249] },
    RegionInfo { name: "Temporal cortex", role: "timbre", rgb: [251, 113, 133] },
    RegionInfo { name: "Cerebellum", role: "rhythm timing", rgb: [52, 211, 153] },
    RegionInfo { name: "Brainstem", role: "onset detection", rgb: [148, 197, 255] },
    RegionInfo { name: "Thalamus (MGN)", role: "auditory relay", rgb: [226, 232, 240] },
    RegionInfo { name: "Basal ganglia", role: "beat", rgb: [96, 165, 250] },
    RegionInfo { name: "Amygdala", role: "arousal", rgb: [248, 113, 113] },
    RegionInfo { name: "Hippocampus", role: "repetition · memory", rgb: [192, 132, 252] },
    RegionInfo { name: "Nucleus accumbens", role: "reward · chills", rgb: [253, 224, 71] },
];

/// Deep structures (one per hemisphere): center (x, y), radii (x, y, z), rotation in the
/// sagittal plane, and distance from the midline; in region order from `FIRST_DEEP`.
const DEEP: [([f32; 2], [f32; 3], f32, f32); 5] = [
    ([0.05, -0.05], [0.10, 0.062, 0.07], -0.2, 0.09),  // thalamus
    ([-0.18, -0.02], [0.12, 0.072, 0.06], -0.35, 0.26), // basal ganglia (putamen)
    ([-0.29, 0.27], [0.045, 0.04, 0.04], 0.0, 0.26),   // amygdala
    ([0.07, 0.25], [0.15, 0.038, 0.05], -0.22, 0.28),  // hippocampus
    ([-0.34, 0.07], [0.045, 0.034, 0.035], 0.0, 0.12), // nucleus accumbens
];

/// Lateral silhouette of the cerebrum, clockwise from the orbitofrontal underside (smoothed with
/// Catmull-Rom). The notch near (-0.47, 0.19) is the stem of the Sylvian fissure.
const CEREBRUM: [[f32; 2]; 25] = [
    [-0.80, 0.24],
    [-0.93, 0.12],
    [-0.99, -0.08],
    [-0.93, -0.32],
    [-0.78, -0.52],
    [-0.56, -0.67],
    [-0.28, -0.75],
    [0.02, -0.77],
    [0.30, -0.72],
    [0.55, -0.60],
    [0.76, -0.42],
    [0.91, -0.20],
    [0.98, 0.02],
    [0.93, 0.18],
    [0.78, 0.26],
    [0.58, 0.30],
    [0.40, 0.36],
    [0.20, 0.43],
    [-0.05, 0.46],
    [-0.25, 0.43],
    [-0.40, 0.36],
    [-0.47, 0.26],
    [-0.47, 0.19],
    [-0.58, 0.22],
    [-0.68, 0.24],
];
/// Center the hemisphere dome is built around (lateral projection).
const DOME_C: [f32; 2] = [-0.02, -0.12];
/// Half the gap between the hemispheres, and a hemisphere's width.
const GAP: f32 = 0.025;
const HEMI_W: f32 = 0.62;

const CEREBELLUM_C: [f32; 2] = [0.63, 0.50];
const CEREBELLUM_R: [f32; 3] = [0.29, 0.185, 0.48];
const CEREBELLUM_ROT: f32 = 0.12;

/// Brainstem centerline (midbrain → pons → medulla) and radius along it.
const STEM: [([f32; 2], f32); 5] = [([0.29, 0.28], 0.10), ([0.27, 0.45], 0.13), ([0.25, 0.62], 0.11), ([0.27, 0.80], 0.08), ([0.28, 0.98], 0.07)];

/// Major sulci, traced over both hemispheres.
const SULCI: [&[[f32; 2]]; 11] = [
    // Sylvian (lateral) fissure
    &[[-0.47, 0.19], [-0.30, 0.14], [0.0, 0.07], [0.25, 0.01], [0.40, -0.10], [0.46, -0.20]],
    // Central sulcus
    &[[0.06, -0.77], [0.03, -0.60], [-0.02, -0.45], [-0.04, -0.30], [-0.10, -0.15], [-0.11, -0.02], [-0.15, 0.09]],
    // Precentral
    &[[-0.08, -0.74], [-0.12, -0.55], [-0.17, -0.38], [-0.20, -0.20]],
    // Postcentral
    &[[0.20, -0.72], [0.16, -0.52], [0.12, -0.34], [0.06, -0.15]],
    // Superior temporal
    &[[-0.36, 0.28], [-0.10, 0.22], [0.15, 0.16], [0.36, 0.08], [0.50, -0.02]],
    // Inferior temporal
    &[[-0.28, 0.40], [0.0, 0.35], [0.30, 0.28], [0.55, 0.20]],
    // Superior frontal
    &[[-0.22, -0.58], [-0.45, -0.52], [-0.68, -0.42]],
    // Inferior frontal
    &[[-0.26, -0.18], [-0.48, -0.14], [-0.72, -0.06]],
    // Intraparietal
    &[[0.16, -0.38], [0.36, -0.40], [0.55, -0.32], [0.70, -0.22]],
    // Parieto-occipital
    &[[0.70, -0.60], [0.68, -0.40]],
    // Lunate
    &[[0.80, -0.25], [0.78, 0.05], [0.82, 0.20]],
];

/// The left cochlea, beside the brainstem at the level of the ear.
const COCHLEA: [f32; 3] = [-0.02, 0.72, 0.55];
const COCHLEA_R: f32 = 0.075;

struct Tract {
    pts: [[f32; 2]; 4],
    /// Depth (z) at the start and end.
    z: [f32; 2],
    /// Region whose color the pulse starts with, and the one it arrives in.
    src: usize,
    dst: usize,
    /// Region whose activation sets the pulse rate (`usize::MAX`: onset-driven).
    drive: usize,
    /// Fraction of the tract traveled per second.
    speed: f32,
}

const ONSET: usize = usize::MAX;
/// Tracts 0–3 are the ascending auditory pathway, chained one into the next.
const AUDITORY_PATH: usize = 4;
const TRACTS: [Tract; 14] = [
    // Auditory nerve → cochlear nucleus
    Tract { pts: [[-0.02, 0.72], [0.05, 0.67], [0.11, 0.63], [0.17, 0.62]], z: [0.55, 0.10], src: BRAINSTEM, dst: BRAINSTEM, drive: ONSET, speed: 3.4 },
    // Lateral lemniscus → inferior colliculus
    Tract { pts: [[0.17, 0.62], [0.21, 0.52], [0.24, 0.44], [0.27, 0.36]], z: [0.10, 0.07], src: BRAINSTEM, dst: BRAINSTEM, drive: ONSET, speed: 3.4 },
    // → medial geniculate nucleus of the thalamus
    Tract { pts: [[0.27, 0.36], [0.22, 0.18], [0.12, 0.02], [0.05, -0.04]], z: [0.07, 0.10], src: BRAINSTEM, dst: THALAMUS, drive: ONSET, speed: 2.8 },
    // Acoustic radiation → primary auditory cortex
    Tract { pts: [[0.05, -0.04], [0.0, 0.03], [-0.04, 0.08], [-0.08, 0.14]], z: [0.10, 0.50], src: THALAMUS, dst: AUDITORY, drive: ONSET, speed: 3.2 },
    // Arcuate fasciculus: Wernicke → Broca
    Tract { pts: [[0.24, 0.10], [0.42, -0.30], [-0.18, -0.32], [-0.47, 0.08]], z: [0.45, 0.42], src: WERNICKE, dst: BROCA, drive: WERNICKE, speed: 0.9 },
    // Dorsal auditory–motor stream
    Tract { pts: [[-0.10, 0.12], [-0.02, -0.15], [-0.15, -0.40], [-0.32, -0.52]], z: [0.45, 0.40], src: AUDITORY, dst: PREMOTOR, drive: PREMOTOR, speed: 1.3 },
    // Cerebellum → thalamus
    Tract { pts: [[0.62, 0.44], [0.45, 0.24], [0.20, 0.02], [0.06, -0.05]], z: [0.25, 0.09], src: CEREBELLUM, dst: THALAMUS, drive: CEREBELLUM, speed: 1.4 },
    // Thalamus → motor cortex
    Tract { pts: [[0.04, -0.06], [0.02, -0.30], [-0.04, -0.50], [-0.07, -0.66]], z: [0.09, 0.45], src: THALAMUS, dst: MOTOR, drive: MOTOR, speed: 1.6 },
    // Basal ganglia → SMA (on the medial wall)
    Tract { pts: [[-0.18, -0.02], [-0.26, -0.25], [-0.22, -0.50], [-0.25, -0.70]], z: [0.26, 0.08], src: BASAL, dst: PREMOTOR, drive: BASAL, speed: 1.5 },
    // Mesolimbic reward pathway: nucleus accumbens → prefrontal
    Tract { pts: [[-0.34, 0.07], [-0.50, 0.02], [-0.62, -0.12], [-0.74, -0.24]], z: [0.12, 0.35], src: ACCUMBENS, dst: PFC, drive: ACCUMBENS, speed: 1.1 },
    // Uncinate fasciculus: amygdala → orbitofrontal
    Tract { pts: [[-0.29, 0.27], [-0.42, 0.33], [-0.62, 0.26], [-0.78, 0.12]], z: [0.26, 0.30], src: AMYGDALA, dst: PFC, drive: AMYGDALA, speed: 1.2 },
    // Hippocampus → prefrontal (memory)
    Tract { pts: [[0.10, 0.24], [0.32, -0.05], [-0.05, -0.30], [-0.56, -0.38]], z: [0.28, 0.30], src: HIPPO, dst: PFC, drive: HIPPO, speed: 0.8 },
    // Dorsal visual stream: occipital → parietal
    Tract { pts: [[0.86, -0.08], [0.78, -0.38], [0.58, -0.52], [0.38, -0.46]], z: [0.30, 0.40], src: VISUAL, dst: PARIETAL, drive: VISUAL, speed: 1.1 },
    // Ventral auditory stream: auditory cortex → anterior temporal → inferior frontal
    Tract { pts: [[-0.10, 0.16], [-0.25, 0.26], [-0.40, 0.22], [-0.50, 0.12]], z: [0.45, 0.45], src: TEMPORAL, dst: BROCA, drive: TEMPORAL, speed: 1.2 },
];

/// Depth value meaning "on the left hemisphere's surface".
const SURF: f32 = -1.0;

/// Labels: region (or `COCHLEA_LABEL`), side (-1 left, 1 right), label y, anchor (x, y, z).
const LABELS: [(usize, f32, f32, [f32; 3]); 18] = [
    (MOTOR, -1.0, -0.86, [-0.06, -0.62, SURF]),
    (PREMOTOR, -1.0, -0.64, [-0.28, -0.52, SURF]),
    (PFC, -1.0, -0.42, [-0.66, -0.30, SURF]),
    (BASAL, -1.0, -0.20, [-0.18, -0.02, 0.26]),
    (BROCA, -1.0, 0.02, [-0.50, 0.12, SURF]),
    (ACCUMBENS, -1.0, 0.24, [-0.34, 0.07, 0.12]),
    (AMYGDALA, -1.0, 0.46, [-0.29, 0.27, 0.26]),
    (COCHLEA_LABEL, -1.0, 0.68, COCHLEA),
    (BRAINSTEM, -1.0, 0.90, [0.26, 0.84, 0.08]),
    (SOMATO, 1.0, -0.86, [0.10, -0.60, SURF]),
    (PARIETAL, 1.0, -0.64, [0.42, -0.50, SURF]),
    (VISUAL, 1.0, -0.42, [0.84, -0.10, SURF]),
    (THALAMUS, 1.0, -0.20, [0.05, -0.05, 0.09]),
    (WERNICKE, 1.0, 0.02, [0.30, 0.06, SURF]),
    (AUDITORY, 1.0, 0.24, [0.02, 0.14, SURF]),
    (HIPPO, 1.0, 0.46, [0.07, 0.25, 0.28]),
    (CEREBELLUM, 1.0, 0.68, [0.72, 0.54, 0.35]),
    (TEMPORAL, 1.0, 0.90, [0.02, 0.37, SURF]),
];

/// Point the brain turns about, and the camera distance (perspective).
const PIVOT: [f32; 3] = [0.0, 0.08, 0.0];
const CAM: f32 = 4.0;

/// Hemisphere mesh resolution: around the silhouette, and from the midline to the lateral pole.
const NA: usize = 128;
const NB: usize = 18;

type V3 = [f32; 3];

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len3(a: V3) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn norm3(a: V3) -> V3 {
    let l = len3(a).max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn mirror(p: V3) -> V3 {
    [p[0], p[1], -p[2]]
}

/// A vertex of one of the wire meshes.
struct SurfV {
    pos: V3,
    normal: V3,
    region: u8,
    band: u8,
}

struct Neuron {
    pos: V3,
    region: u8,
    /// Characteristic frequency band (auditory cortex only).
    band: u8,
    v: f32,
    flash: f32,
    refr: f32,
    gain: f32,
    size: f32,
    links: [u16; 3],
    nlinks: u8,
}

struct LocalPulse {
    from: u16,
    to: u16,
    t: f32,
}

struct TractPulse {
    tract: u8,
    t: f32,
    /// Frequency band carried up the auditory pathway, or `u8::MAX`.
    band: u8,
}

/// Rotation and perspective of one frame.
struct Cam {
    c: Pos2,
    s: f32,
    yaw: (f32, f32),
    pitch: (f32, f32),
}

struct Proj {
    pos: Pos2,
    /// 0 at the back of the brain, 1 at the front.
    front: f32,
    /// Perspective scale.
    k: f32,
}

impl Cam {
    fn rotate(&self, p: V3) -> V3 {
        let (sy, cy) = self.yaw;
        let (sp, cp) = self.pitch;
        let x1 = p[0] * cy + p[2] * sy;
        let z1 = -p[0] * sy + p[2] * cy;
        let y2 = p[1] * cp - z1 * sp;
        let z2 = p[1] * sp + z1 * cp;
        [x1, y2, z2]
    }

    fn proj(&self, p: V3) -> Proj {
        let r = self.rotate(sub3(p, PIVOT));
        let k = CAM / (CAM - r[2]);
        Proj { pos: self.c + vec2(r[0], r[1]) * self.s * k, front: ((r[2] + 0.75) / 1.5).clamp(0.0, 1.0), k }
    }

    /// How much a surface with this normal faces the viewer (0 edge-on … 1 facing).
    fn facing(&self, n: V3) -> f32 {
        self.rotate(n)[2].abs()
    }
}

pub(super) struct Brain {
    rng: u64,
    time: f32,
    spin: f32,
    neurons: Vec<Neuron>,
    by_region: Vec<Vec<u16>>,
    pulses: Vec<LocalPulse>,
    tract_pulses: Vec<TractPulse>,
    tract_acc: [f32; TRACTS.len()],
    act: [f32; REGIONS],

    // Feature tracking.
    prev: [f32; BANDS],
    slow_spec: [f32; BANDS],
    flux_avg: f32,
    flux_n: f32,
    onset_cool: f32,
    vocal_avg: f32,
    vocal_prev: f32,
    syllable: f32,
    vc_prev: f32,
    vc_vel: f32,
    tonality: f32,
    nov_avg: f32,
    rep: f32,
    last_kick: f32,
    ibi: f32,
    regularity: f32,
    e_fast: f32,
    e_slow: f32,
    chill: f32,
    chill_cool: f32,

    // Geometry.
    cerebrum: Vec<Vec2>,
    /// Silhouette radius from `DOME_C`, by angle (`NA` samples).
    radius: Vec<f32>,
    /// Left hemisphere mesh, (NB + 1) rings of NA vertices; the right one is its mirror.
    hemi: Vec<SurfV>,
    /// Cerebellum: latitude rings (the folia) of `CBL_U` vertices.
    cbl: Vec<SurfV>,
    /// Brainstem tube: rings of `STEM_U` vertices.
    stem: Vec<SurfV>,
    sulci: Vec<Vec<V3>>,
}

const CBL_U: usize = 56;
const CBL_V: usize = 22;
const STEM_U: usize = 20;

fn v2(p: [f32; 2]) -> Vec2 {
    vec2(p[0], p[1])
}

fn rcol(r: usize) -> Color32 {
    let [r, g, b] = INFO[r].rgb;
    Color32::from_rgb(r, g, b)
}

/// Tonotopic palette: low frequencies red, through the rainbow to violet highs.
fn tono_color(t: f32) -> Color32 {
    const STOPS: [[u8; 3]; 7] = [
        [255, 70, 90],
        [255, 150, 60],
        [250, 220, 90],
        [80, 230, 140],
        [40, 200, 240],
        [90, 120, 255],
        [190, 100, 255],
    ];
    let f = t.clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let i = (f as usize).min(STOPS.len() - 2);
    let k = f - i as f32;
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    Color32::from_rgb(m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]))
}

fn band_color(b: usize) -> Color32 {
    tono_color(b as f32 / (BANDS - 1) as f32)
}

/// Index of the band containing `hz`.
fn band_of(hz: f32) -> usize {
    let per_band = (MAX_HZ / MIN_HZ).ln() / BANDS as f32;
    (((hz / MIN_HZ).ln() / per_band).max(0.0) as usize).min(BANDS - 1)
}

fn avg(b: &[f32]) -> f32 {
    b.iter().sum::<f32>() / b.len().max(1) as f32
}

/// How strongly a tonotopic neuron tuned to band `b` is driven (a little tuning width).
fn tuned(bands: &[f32; BANDS], b: usize) -> f32 {
    let lo = b.saturating_sub(1);
    let hi = (b + 1).min(BANDS - 1);
    let v = bands[b] * 0.5 + (bands[lo] + bands[hi]) * 0.25;
    ((v - 0.28) / 0.55).clamp(0.0, 1.0)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

fn value_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

fn fbm(x: f32, y: f32) -> f32 {
    value_noise(x, y) * 0.55 + value_noise(x * 2.03 + 7.1, y * 2.03 - 3.3) * 0.3 + value_noise(x * 4.1 - 2.7, y * 4.1 + 9.2) * 0.15
}

fn catmull(pts: &[[f32; 2]], sub: usize, closed: bool) -> Vec<Vec2> {
    let n = pts.len();
    let get = |i: isize| -> Vec2 {
        if closed {
            v2(pts[i.rem_euclid(n as isize) as usize])
        } else {
            v2(pts[i.clamp(0, n as isize - 1) as usize])
        }
    };
    let segs = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(segs * sub + 1);
    for i in 0..segs as isize {
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        for k in 0..sub {
            let t = k as f32 / sub as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                (p1 * 2.0 + (p2 - p0) * t + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2 + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
                    * 0.5,
            );
        }
    }
    if !closed {
        out.push(v2(pts[n - 1]));
    }
    out
}

fn bezier(p: &[[f32; 2]; 4], t: f32) -> Vec2 {
    let u = 1.0 - t;
    v2(p[0]) * (u * u * u) + v2(p[1]) * (3.0 * u * u * t) + v2(p[2]) * (3.0 * u * t * t) + v2(p[3]) * (t * t * t)
}

fn sylvian_y(x: f32) -> f32 {
    const P: [[f32; 2]; 5] = [[-0.50, 0.20], [-0.30, 0.14], [0.0, 0.07], [0.25, 0.01], [0.40, -0.10]];
    if x <= P[0][0] {
        return P[0][1];
    }
    for w in P.windows(2) {
        if x <= w[1][0] {
            let t = (x - w[0][0]) / (w[1][0] - w[0][0]);
            return w[0][1] + (w[1][1] - w[0][1]) * t;
        }
    }
    // Past the end of the fissure: the parietal / temporal boundary runs gently back down.
    -0.10 + (x - 0.40) * 0.35
}

/// Central sulcus x at height `y`.
fn central_x(y: f32) -> f32 {
    0.06 - (y + 0.77) / 0.87 * 0.22
}

/// Parieto-occipital boundary x at height `y`.
fn occipital_x(y: f32) -> f32 {
    0.70 - (y + 0.60) * 0.10
}

/// Lobe / area of a point on the lateral surface of the cerebrum.
fn cortical_region(x: f32, y: f32) -> usize {
    if x > occipital_x(y) {
        return VISUAL;
    }
    let syl = sylvian_y(x);
    if y > syl && x > -0.49 {
        let d = y - syl;
        return if d < 0.13 && x > 0.12 {
            WERNICKE
        } else if d < 0.14 && x > -0.34 {
            AUDITORY
        } else {
            TEMPORAL
        };
    }
    let xc = central_x(y);
    if x < xc {
        if x > xc - 0.13 {
            MOTOR
        } else if x > -0.66 && x < -0.30 && y > sylvian_y(x) - 0.19 {
            BROCA
        } else if x > xc - 0.31 {
            PREMOTOR
        } else {
            PFC
        }
    } else if x < xc + 0.13 {
        SOMATO
    } else {
        PARIETAL
    }
}

/// `cortical_region` with noise-warped borders, so areas meet along organic lines.
fn organic_region(x: f32, y: f32) -> usize {
    let wx = (fbm(x * 5.0 + 11.0, y * 5.0) - 0.5) * 0.09;
    let wy = (fbm(x * 5.0, y * 5.0 - 7.0) - 0.5) * 0.09;
    cortical_region(x + wx, y + wy)
}

/// Position along the auditory strip's tonotopic axis: anterior = low, posterior = high.
fn tono_coord(x: f32) -> f32 {
    ((x + 0.34) / 0.46).clamp(0.0, 1.0)
}

fn tono_band(x: f32) -> u8 {
    (tono_coord(x) * (BANDS - 1) as f32).round() as u8
}

/// Gyri: contour lines of domain-warped noise make meandering folds (0 in a sulcus, 1 on a crown).
fn fold(x: f32, y: f32, z: f32) -> f32 {
    let wx = fbm(x * 2.2 + 3.1, y * 2.2 + z) * 1.4;
    let wy = fbm(x * 2.2 - 1.7 + z, y * 2.2 + 4.4) * 1.4;
    let n = fbm(x * 3.0 + wx, y * 3.0 + wy + z * 2.0) * 9.0;
    smoothstep(0.0, 0.5, (n * PI).sin().abs())
}

impl Brain {
    pub(super) fn new() -> Self {
        let cerebrum = catmull(&CEREBRUM, 8, true);
        let mut b = Self {
            rng: 0x2545_F491_4F6C_DD1D,
            time: 0.0,
            spin: 0.0,
            neurons: Vec::new(),
            by_region: vec![Vec::new(); REGIONS],
            pulses: Vec::with_capacity(MAX_LOCAL_PULSES),
            tract_pulses: Vec::with_capacity(MAX_TRACT_PULSES),
            tract_acc: [0.0; TRACTS.len()],
            act: [0.0; REGIONS],
            prev: [0.0; BANDS],
            slow_spec: [0.0; BANDS],
            flux_avg: 0.0,
            flux_n: 0.0,
            onset_cool: 0.0,
            vocal_avg: 0.0,
            vocal_prev: 0.0,
            syllable: 0.0,
            vc_prev: 0.5,
            vc_vel: 0.0,
            tonality: 0.0,
            nov_avg: 0.05,
            rep: 0.0,
            last_kick: -10.0,
            ibi: 0.5,
            regularity: 0.0,
            e_fast: 0.0,
            e_slow: 0.0,
            chill: 0.0,
            chill_cool: 0.0,
            radius: Vec::new(),
            cerebrum,
            hemi: Vec::new(),
            cbl: Vec::new(),
            stem: Vec::new(),
            sulci: Vec::new(),
        };
        b.build_meshes();
        b.place_neurons();
        b
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub(super) fn is_idle(&self) -> bool {
        self.pulses.is_empty()
            && self.tract_pulses.is_empty()
            && self.act.iter().all(|a| *a < 0.01)
            && self.neurons.iter().all(|n| n.flash < 0.01)
    }

    /// Silhouette radius from `DOME_C` at angle `a`.
    fn radius_at(&self, a: f32) -> f32 {
        let f = a.rem_euclid(TAU) / TAU * NA as f32;
        let i = f as usize % NA;
        let t = f.fract();
        self.radius[i] * (1.0 - t) + self.radius[(i + 1) % NA] * t
    }

    /// Height (z) of the left hemisphere's surface above a lateral-projection point, if inside.
    fn height(&self, x: f32, y: f32) -> Option<f32> {
        let d = vec2(x, y) - v2(DOME_C);
        let rho = d.length() / self.radius_at(d.y.atan2(d.x));
        if rho >= 1.0 {
            return None;
        }
        // Inverse of the dome mapping in `build_meshes`.
        let cb = rho.powf(1.0 / 0.6);
        let sb = (1.0 - cb * cb).max(0.0).sqrt();
        Some(GAP + HEMI_W * sb.powf(0.8))
    }

    /// Lifts an anchor onto the left hemisphere's surface when its z is `SURF`.
    fn lift(&self, p: [f32; 3]) -> V3 {
        if p[2] == SURF { [p[0], p[1], self.height(p[0], p[1]).unwrap_or(GAP)] } else { p }
    }

    fn build_meshes(&mut self) {
        // Silhouette radius by angle: farthest crossing of a ray from the dome center.
        let c = v2(DOME_C);
        self.radius = (0..NA)
            .map(|i| {
                let a = i as f32 / NA as f32 * TAU;
                let dir = vec2(a.cos(), a.sin());
                let mut best = 0.1f32;
                for k in 0..self.cerebrum.len() {
                    let (p, q) = (self.cerebrum[k] - c, self.cerebrum[(k + 1) % self.cerebrum.len()] - c);
                    let e = q - p;
                    let den = dir.x * e.y - dir.y * e.x;
                    if den.abs() < 1e-9 {
                        continue;
                    }
                    let t = (p.x * e.y - p.y * e.x) / den;
                    let u = (p.x * dir.y - p.y * dir.x) / den;
                    if t > 0.0 && (0.0..=1.0).contains(&u) {
                        best = best.max(t);
                    }
                }
                best
            })
            .collect();

        // Hemisphere: a dome over the lateral silhouette (β = 0 at the midline rim, π/2 at the
        // lateral pole), wrinkled along the normal by the gyral folds.
        for j in 0..=NB {
            let beta = j as f32 / NB as f32 * FRAC_PI_2;
            let (cb, sb) = (beta.cos().max(0.0), beta.sin());
            for i in 0..NA {
                let a = i as f32 / NA as f32 * TAU;
                let r = self.radius[i];
                let rr = r * cb.powf(0.6);
                let (x, y) = (c.x + a.cos() * rr, c.y + a.sin() * rr);
                let z = GAP + HEMI_W * sb.powf(0.8);
                let n = norm3([(x - c.x) / (r * r), (y - c.y) / (r * r), (z - GAP) / (HEMI_W * HEMI_W) + 0.4 * (1.0 - sb)]);
                let bump = if j == 0 { 0.0 } else { (fold(x, y, z) - 0.6) * 0.05 };
                let pos = [x + n[0] * bump, y + n[1] * bump, z + n[2] * bump];
                self.hemi.push(SurfV { pos, normal: n, region: organic_region(x, y) as u8, band: tono_band(x) });
            }
        }

        // Cerebellum: an ellipsoid whose latitude rings read as folia.
        let (sr, cr) = CEREBELLUM_ROT.sin_cos();
        for j in 0..CBL_V {
            let phi = -FRAC_PI_2 + (j as f32 + 0.5) / CBL_V as f32 * PI;
            for i in 0..CBL_U {
                let u = i as f32 / CBL_U as f32 * TAU;
                let (lx, ly, lz) = (phi.cos() * u.cos(), phi.sin(), phi.cos() * u.sin());
                let (px, py) = (lx * CEREBELLUM_R[0], ly * CEREBELLUM_R[1]);
                let pos = [CEREBELLUM_C[0] + px * cr - py * sr, CEREBELLUM_C[1] + px * sr + py * cr, lz * CEREBELLUM_R[2]];
                let n = norm3([lx / CEREBELLUM_R[0], ly / CEREBELLUM_R[1], lz / CEREBELLUM_R[2]]);
                self.cbl.push(SurfV { pos, normal: n, region: CEREBELLUM as u8, band: 0 });
            }
        }

        // Brainstem: a tube along its centerline.
        for k in 0..=16 {
            let t = k as f32 / 16.0 * (STEM.len() - 1) as f32;
            let i = (t as usize).min(STEM.len() - 2);
            let f = t - i as f32;
            let (a, b) = (STEM[i], STEM[i + 1]);
            let cx = a.0[0] + (b.0[0] - a.0[0]) * f;
            let cy = a.0[1] + (b.0[1] - a.0[1]) * f;
            let r = a.1 + (b.1 - a.1) * f;
            for u in 0..STEM_U {
                let ang = u as f32 / STEM_U as f32 * TAU;
                let n = [ang.cos(), 0.0, ang.sin()];
                self.stem.push(SurfV { pos: [cx + n[0] * r, cy, n[2] * r * 0.9], normal: n, region: BRAINSTEM as u8, band: 0 });
            }
        }

        // Major sulci traced over both hemispheres.
        for line in SULCI {
            let pts: Vec<V3> = catmull(line, 5, false)
                .into_iter()
                .filter_map(|p| self.height(p.x, p.y).map(|z| [p.x, p.y, z + 0.004]))
                .collect();
            self.sulci.push(pts.iter().copied().map(mirror).collect());
            self.sulci.push(pts);
        }
    }

    /// Adds a neuron unless one in the same group (from `start`) is closer than `min_d`.
    fn try_neuron(&mut self, start: usize, pos: V3, region: usize, band: u8, min_d: f32) -> bool {
        if self.neurons[start..].iter().any(|n| len3(sub3(n.pos, pos)) < min_d) {
            return false;
        }
        let (gain, size, v) = (0.6 + self.rand() * 0.8, 0.7 + self.rand() * 0.6, self.rand());
        self.neurons.push(Neuron { pos, region: region as u8, band, v, flash: 0.0, refr: 0.0, gain, size, links: [0; 3], nlinks: 0 });
        true
    }

    fn place_neurons(&mut self) {
        let mut groups: Vec<(usize, usize)> = Vec::new();

        // Cortex of each hemisphere: points just under the surface, denser on the auditory strip.
        for side in [1.0f32, -1.0] {
            let start = self.neurons.len();
            let (mut placed, mut tries) = (0, 0);
            while placed < 720 && tries < 40_000 {
                tries += 1;
                let p = vec2(-1.0 + self.rand() * 2.0, -0.8 + self.rand() * 1.3);
                let Some(h) = self.height(p.x, p.y) else { continue };
                let region = organic_region(p.x, p.y);
                let z = GAP + (h - GAP) * (0.84 + self.rand() * 0.14);
                let min_d = if region == AUDITORY { 0.022 } else { 0.042 };
                if self.try_neuron(start, [p.x, p.y, z * side], region, tono_band(p.x), min_d) {
                    placed += 1;
                }
            }
            groups.push((start, self.neurons.len()));
        }

        // Cerebellum shell and brainstem core.
        let start = self.neurons.len();
        let (sr, cr) = CEREBELLUM_ROT.sin_cos();
        for _ in 0..1500 {
            if self.neurons.len() - start >= 150 {
                break;
            }
            let (u, ph, d) = (self.rand() * TAU, (self.rand() * 2.0 - 1.0).asin(), 0.8 + self.rand() * 0.18);
            let (lx, ly, lz) = (ph.cos() * u.cos() * d, ph.sin() * d, ph.cos() * u.sin() * d);
            let (px, py) = (lx * CEREBELLUM_R[0], ly * CEREBELLUM_R[1]);
            let pos = [CEREBELLUM_C[0] + px * cr - py * sr, CEREBELLUM_C[1] + px * sr + py * cr, lz * CEREBELLUM_R[2]];
            self.try_neuron(start, pos, CEREBELLUM, 0, 0.045);
        }
        groups.push((start, self.neurons.len()));
        let start = self.neurons.len();
        for _ in 0..600 {
            if self.neurons.len() - start >= 55 {
                break;
            }
            let k = self.rand() * (STEM.len() - 1) as f32;
            let i = (k as usize).min(STEM.len() - 2);
            let f = k - i as f32;
            let (a, b) = (STEM[i], STEM[i + 1]);
            let r = (a.1 + (b.1 - a.1) * f) * self.rand().sqrt() * 0.85;
            let ang = self.rand() * TAU;
            let pos = [a.0[0] + (b.0[0] - a.0[0]) * f + ang.cos() * r, a.0[1] + (b.0[1] - a.0[1]) * f, ang.sin() * r * 0.9];
            self.try_neuron(start, pos, BRAINSTEM, 0, 0.035);
        }
        groups.push((start, self.neurons.len()));

        // Deep structures, one of each per hemisphere.
        for (k, &(dc, dr, rot, zoff)) in DEEP.iter().enumerate() {
            for side in [1.0f32, -1.0] {
                let start = self.neurons.len();
                let (s, co) = rot.sin_cos();
                for _ in 0..400 {
                    if self.neurons.len() - start >= 22 {
                        break;
                    }
                    let (u, ph, d) = (self.rand() * TAU, (self.rand() * 2.0 - 1.0).asin(), self.rand().cbrt());
                    let (x, y, z) = (ph.cos() * u.cos() * dr[0] * d, ph.sin() * dr[1] * d, ph.cos() * u.sin() * dr[2] * d);
                    let pos = [dc[0] + x * co - y * s, dc[1] + x * s + y * co, (zoff + z) * side];
                    self.try_neuron(start, pos, FIRST_DEEP + k, 0, 0.014);
                }
                groups.push((start, self.neurons.len()));
            }
        }

        // Local links: nearest neighbors within each group.
        for (start, end) in groups {
            for i in start..end {
                let p = self.neurons[i].pos;
                let max_d = if (self.neurons[i].region as usize) < FIRST_DEEP { 0.11 } else { 0.06 };
                let mut best: Vec<(f32, usize)> = (start..end)
                    .filter(|&j| j != i)
                    .map(|j| (len3(sub3(self.neurons[j].pos, p)), j))
                    .filter(|(d, _)| *d < max_d)
                    .collect();
                best.sort_by(|a, b| a.0.total_cmp(&b.0));
                let n = &mut self.neurons[i];
                for (k, &(_, j)) in best.iter().take(3).enumerate() {
                    n.links[k] = j as u16;
                    n.nlinks = k as u8 + 1;
                }
            }
        }
        for (i, n) in self.neurons.iter().enumerate() {
            self.by_region[n.region as usize].push(i as u16);
        }
    }

    pub(super) fn step(
        &mut self,
        dt: f32,
        kicked: bool,
        bands: &[f32; BANDS],
        rows: &[[f32; BANDS]],
        rows_head: usize,
        level: f32,
        beat: f32,
    ) {
        let dt = dt.clamp(1e-4, 0.1);
        self.time += dt;
        // The brain turns faster when the music is loud.
        self.spin += dt * (0.09 + level * 0.35);
        let t = self.time;
        let gate = (level * 7.0).clamp(0.0, 1.0);

        // ---- Musical features ----
        let sub = avg(&bands[band_of(28.0)..=band_of(70.0)]);
        let bass = avg(&bands[..=band_of(160.0)]);
        let (vb0, vb1) = (band_of(300.0), band_of(3400.0));
        let vocal = avg(&bands[vb0..=vb1]);
        let highs = avg(&bands[band_of(5000.0)..]);

        // Spectral flux (onset strength), normalized against its recent average.
        let flux: f32 = bands.iter().zip(&self.prev).map(|(b, p)| (b - p).max(0.0)).sum::<f32>() / dt / BANDS as f32;
        self.flux_avg += (flux - self.flux_avg) * (dt * 1.5).min(1.0);
        let flux_n = ((flux - self.flux_avg * 0.8) / (self.flux_avg * 1.5 + 0.05)).clamp(0.0, 1.0);
        self.flux_n = flux_n;
        // The band that just jumped most: what an onset sends up the auditory pathway.
        let (onset_band, _) = bands
            .iter()
            .zip(&self.prev)
            .map(|(b, p)| b - p)
            .enumerate()
            .fold((0, f32::MIN), |acc, (i, d)| if d > acc.1 { (i, d) } else { acc });
        self.prev = *bands;

        // Voice: energy in the speech/singing range standing out, and its syllabic flutter.
        self.vocal_avg += (vocal - self.vocal_avg) * (dt * 1.2).min(1.0);
        let prominence = ((vocal - self.vocal_avg * 0.8) * 3.5).clamp(0.0, 1.0);
        let flutter = ((vocal - self.vocal_prev).abs() / dt * 0.6).clamp(0.0, 1.0);
        self.vocal_prev = vocal;
        self.syllable += (flutter - self.syllable) * (dt * 8.0).min(1.0);

        // Pitch contour: movement of the spectral centroid within the voice range.
        let (mut wsum, mut sum) = (0.0, 0.0);
        for b in vb0..=vb1 {
            wsum += b as f32 * bands[b];
            sum += bands[b];
        }
        if sum > 0.5 {
            let vc = (wsum / sum - vb0 as f32) / (vb1 - vb0) as f32;
            let vel = ((vc - self.vc_prev).abs() / dt * 1.2).clamp(0.0, 1.0);
            self.vc_vel += (vel - self.vc_vel) * (dt * 6.0).min(1.0);
            self.vc_prev = vc;
        } else {
            self.vc_vel *= (1.0 - dt * 4.0).max(0.0);
        }

        // Tonality: harmonic peaks standing above their neighbors in the voice range.
        let peaks: f32 = (vb0 + 1..vb1)
            .map(|b| (bands[b] - 0.5 * (bands[b - 1] + bands[b + 1])).max(0.0))
            .sum::<f32>()
            / (vb1 - vb0 - 1) as f32;
        let tonal = (peaks * 14.0).clamp(0.0, 1.0) * smoothstep(0.2, 0.5, vocal);
        self.tonality += (tonal - self.tonality) * (dt * 5.0).min(1.0);

        // Timbre richness: how much of the spectrum is lit at once.
        let richness = (bands.iter().filter(|&&b| b > 0.45).count() as f32 / BANDS as f32 * 1.6).min(1.0);

        // Surprise: the spectrum departing from its slow running average.
        let mut nov = 0.0;
        for b in 0..BANDS {
            self.slow_spec[b] += (bands[b] - self.slow_spec[b]) * (dt * 0.35).min(1.0);
            nov += (bands[b] - self.slow_spec[b]).powi(2);
        }
        let nov = (nov / BANDS as f32).sqrt();
        self.nov_avg += (nov - self.nov_avg) * (dt * 0.2).min(1.0);
        let novelty = ((nov - self.nov_avg) / (self.nov_avg + 0.02) * 1.2).clamp(0.0, 1.0);

        // Repetition: best match between the current spectrum and one 1–4.6 s ago.
        let mean = avg(bands);
        let cur: Vec<f32> = bands.iter().map(|b| b - mean).collect();
        let cur_n = cur.iter().map(|x| x * x).sum::<f32>().sqrt();
        let mut best = 0.0f32;
        if cur_n > 0.3 && rows.len() > 60 {
            for lag in (50..rows.len() - 8).step_by(2) {
                let row = &rows[(rows_head + rows.len() * 2 - 1 - lag) % rows.len()];
                let m = avg(row);
                let (mut dot, mut nn) = (0.0, 0.0);
                for (c, r) in cur.iter().zip(row) {
                    dot += c * (r - m);
                    nn += (r - m) * (r - m);
                }
                if nn > 0.09 {
                    best = best.max(dot / (cur_n * nn.sqrt()));
                }
            }
        }
        let rep = ((best - 0.80) / 0.17).clamp(0.0, 1.0) * gate;
        self.rep += (rep - self.rep) * (dt * 2.0).min(1.0);

        // Beat prediction: inter-beat interval and how steady it is.
        if kicked {
            let ibi = t - self.last_kick;
            if (0.25..1.5).contains(&ibi) {
                let err = (ibi - self.ibi).abs() / self.ibi;
                self.regularity += ((1.0 - err * 4.0).clamp(0.0, 1.0) - self.regularity) * 0.3;
                self.ibi += (ibi - self.ibi) * 0.25;
            } else {
                self.regularity *= 0.7;
            }
            self.last_kick = t;
        }
        if t - self.last_kick > 2.5 {
            self.regularity *= (1.0 - dt).max(0.0);
        }
        let predicted = self.last_kick + self.ibi;
        let antic = (-((t - (predicted - 0.07)) / 0.05).powi(2)).exp() * self.regularity * gate;

        // Reward: energy surging above its slow average, peaking when a build-up drops.
        self.e_fast += (level - self.e_fast) * (dt * 3.5).min(1.0);
        self.e_slow += (level - self.e_slow) * (dt * 0.16).min(1.0);
        let surge = ((self.e_fast - self.e_slow * 1.1) / (self.e_slow + 0.03)).clamp(0.0, 1.5) / 1.5;
        self.chill_cool -= dt;
        self.chill = (self.chill - dt * 0.5).max(0.0);
        if kicked && self.e_fast > self.e_slow * 1.5 && self.chill_cool <= 0.0 {
            self.chill = 1.0;
            self.chill_cool = 4.0;
        }

        let mut target = [0.0f32; REGIONS];
        target[PFC] = 0.18 * gate + 0.8 * novelty;
        target[PREMOTOR] = (antic * 0.9 + self.regularity * 0.25 * gate + beat * 0.3).min(1.0);
        target[MOTOR] = (beat * (0.4 + 0.6 * self.regularity) + bass * 0.35 * gate).min(1.0);
        target[SOMATO] = ((sub - 0.3) / 0.5).clamp(0.0, 1.0) * gate;
        target[PARIETAL] = self.vc_vel * gate;
        target[VISUAL] = ((highs * 0.9 + 0.1) * gate * 1.2 - 0.1).clamp(0.0, 1.0);
        target[AUDITORY] = gate * 0.75 + flux_n * 0.25;
        target[WERNICKE] = (prominence * 0.55 + self.syllable * 0.6) * gate;
        target[BROCA] = self.tonality * gate;
        target[TEMPORAL] = richness * 0.75 * gate;
        target[CEREBELLUM] = (flux_n * 0.75 + beat * 0.35).min(1.0);
        target[BRAINSTEM] = flux_n;
        target[THALAMUS] = gate * 0.35 + flux_n * 0.6;
        target[BASAL] = (beat * 0.6 + antic * 0.7).min(1.0) * gate.max(beat);
        target[AMYGDALA] = (surge * 0.6 + flux_n * highs * 0.8 + self.chill * 0.4).min(1.0);
        target[HIPPO] = self.rep;
        target[ACCUMBENS] = (surge * 0.5 + self.chill * 0.8 + self.regularity * 0.12 * gate).min(1.0);
        for (a, &tg) in self.act.iter_mut().zip(&target) {
            let k = if tg > *a { 18.0 } else { 3.5 };
            *a += (tg - *a) * (dt * k).min(1.0);
        }

        // ---- Neurons: leaky integrate-and-fire ----
        if kicked {
            // A synchronized volley through the rhythm network.
            for r in [MOTOR, BASAL, CEREBELLUM, PREMOTOR, BRAINSTEM] {
                for k in 0..self.by_region[r].len() {
                    let i = self.by_region[r][k] as usize;
                    self.neurons[i].v += 0.45 * self.neurons[i].gain;
                }
            }
        }
        let mut fired: Vec<u16> = Vec::new();
        for i in 0..self.neurons.len() {
            let jitter = self.rand();
            let n = &mut self.neurons[i];
            n.flash = (n.flash - dt * 5.0).max(0.0);
            n.refr -= dt;
            let drive = if n.region as usize == AUDITORY { tuned(bands, n.band as usize) } else { self.act[n.region as usize] };
            n.v += dt * drive * (2.5 + 10.0 * drive) * n.gain * (0.6 + jitter * 0.8);
            n.v -= n.v * dt * 0.6;
            if n.v >= 1.0 && n.refr <= 0.0 {
                n.v = 0.0;
                n.refr = 0.06;
                n.flash = 1.0;
                fired.push(i as u16);
            } else if n.refr > 0.0 {
                n.v = n.v.min(0.95);
            }
        }
        for &i in &fired {
            let n = &self.neurons[i as usize];
            let (links, nl) = (n.links, n.nlinks);
            for &to in &links[..nl as usize] {
                if self.pulses.len() < MAX_LOCAL_PULSES && self.rand() < 0.55 {
                    self.pulses.push(LocalPulse { from: i, to, t: 0.0 });
                }
            }
        }
        let mut k = 0;
        while k < self.pulses.len() {
            self.pulses[k].t += dt / 0.09;
            if self.pulses[k].t >= 1.0 {
                let n = &mut self.neurons[self.pulses[k].to as usize];
                if n.refr <= 0.0 {
                    n.v += 0.16;
                }
                self.pulses.swap_remove(k);
            } else {
                k += 1;
            }
        }

        // ---- White-matter tracts ----
        self.onset_cool -= dt;
        if flux_n > 0.5 && self.onset_cool <= 0.0 && gate > 0.05 {
            self.onset_cool = 0.06;
            self.spawn_tract(0, onset_band as u8);
        }
        // A trickle of sound keeps flowing up the pathway, picked by loudness per band.
        self.tract_acc[0] += gate * 5.0 * dt;
        while self.tract_acc[0] >= 1.0 {
            self.tract_acc[0] -= 1.0;
            for _ in 0..6 {
                let b = ((self.rand() * BANDS as f32) as usize).min(BANDS - 1);
                if bands[b] > self.rand() * 0.8 + 0.2 {
                    self.spawn_tract(0, b as u8);
                    break;
                }
            }
        }
        for tr in AUDITORY_PATH..TRACTS.len() {
            let a = self.act[TRACTS[tr].drive];
            self.tract_acc[tr] += a * a * 6.0 * dt;
            if self.tract_acc[tr] >= 1.0 {
                self.tract_acc[tr] -= 1.0;
                self.spawn_tract(tr, u8::MAX);
            }
        }
        let mut k = 0;
        while k < self.tract_pulses.len() {
            let tp = &mut self.tract_pulses[k];
            tp.t += dt * TRACTS[tp.tract as usize].speed;
            if tp.t < 1.0 {
                k += 1;
                continue;
            }
            let (tract, band) = (tp.tract as usize, tp.band);
            self.tract_pulses.swap_remove(k);
            if tract + 1 < AUDITORY_PATH {
                self.spawn_tract(tract + 1, band);
            } else if tract + 1 == AUDITORY_PATH {
                // Arrives at the auditory cortex: excite the cells tuned to its frequency.
                for idx in 0..self.by_region[AUDITORY].len() {
                    let n = &mut self.neurons[self.by_region[AUDITORY][idx] as usize];
                    if (n.band as i32 - band as i32).abs() <= 4 {
                        n.v += 0.5;
                    }
                }
            } else {
                let dst = TRACTS[tract].dst;
                for _ in 0..3 {
                    let len = self.by_region[dst].len();
                    if len == 0 {
                        break;
                    }
                    let pick = ((self.rand() * len as f32) as usize).min(len - 1);
                    let i = self.by_region[dst][pick] as usize;
                    self.neurons[i].v += 0.6;
                }
            }
        }
    }

    fn spawn_tract(&mut self, tract: usize, band: u8) {
        if self.tract_pulses.len() < MAX_TRACT_PULSES {
            self.tract_pulses.push(TractPulse { tract: tract as u8, t: 0.0, band });
        }
    }


    fn neuron_color(n: &Neuron) -> Color32 {
        if n.region as usize == AUDITORY { band_color(n.band as usize) } else { rcol(n.region as usize) }
    }

    /// A point along a tract, kept inside the left hemisphere.
    fn tract_point(&self, tr: &Tract, t: f32) -> V3 {
        let xy = bezier(&tr.pts, t);
        let mut z = tr.z[0] + (tr.z[1] - tr.z[0]) * t;
        if let Some(h) = self.height(xy.x, xy.y) {
            z = z.min(h * 0.92);
        }
        [xy.x, xy.y, z]
    }

    /// Glassy translucent surface: faint fill brightening toward the silhouette (Fresnel), and a
    /// wireframe of every `ring_step`-th ring and `meridian_step`-th meridian, all additive.
    #[allow(clippy::too_many_arguments)]
    fn draw_surface(
        &self,
        fill: &mut Mesh,
        wire: &mut Mesh,
        cam: &Cam,
        verts: &[SurfV],
        rows: usize,
        cols: usize,
        ring_step: usize,
        meridian_step: usize,
        flip: bool,
        bands: &[f32; BANDS],
        wire_w: f32,
    ) {
        const TISSUE: Color32 = Color32::from_rgb(70, 82, 130);
        let shade: Vec<(Proj, Color32, f32, f32)> = verts
            .iter()
            .map(|v| {
                let (pos, n) = if flip { (mirror(v.pos), mirror(v.normal)) } else { (v.pos, v.normal) };
                let r = v.region as usize;
                let (col, a) = if r == AUDITORY { (band_color(v.band as usize), tuned(bands, v.band as usize)) } else { (rcol(r), self.act[r]) };
                let rim = 1.0 - cam.facing(n);
                (cam.proj(pos), theme::lerp(TISSUE, col, 0.35 + 0.65 * a), a, rim)
            })
            .collect();

        let at = |j: usize, i: usize| j * cols + (i % cols);
        // Fill.
        let base = fill.vertices.len() as u32;
        for (pr, col, a, rim) in &shade {
            let k = (0.025 + 0.16 * rim * rim + 0.10 * a) * (0.55 + 0.45 * pr.front);
            fill.colored_vertex(pr.pos, col.gamma_multiply(k).additive());
        }
        for j in 0..rows - 1 {
            for i in 0..cols {
                let (a, b, c, d) = (at(j, i), at(j, i + 1), at(j + 1, i + 1), at(j + 1, i));
                fill.add_triangle(base + a as u32, base + b as u32, base + c as u32);
                fill.add_triangle(base + a as u32, base + c as u32, base + d as u32);
            }
        }
        // Wires.
        let line = |wire: &mut Mesh, u: usize, v: usize, strength: f32| {
            let (pa, ca, aa, ra) = &shade[u];
            let (pb, cb, ab, rb) = &shade[v];
            let a = (aa + ab) * 0.5;
            let front = (pa.front + pb.front) * 0.5;
            let rim = (ra + rb) * 0.5;
            let k = strength * (0.16 + 0.75 * a) * (0.3 + 0.7 * front) * (0.6 + 0.6 * rim);
            let col = theme::lerp(*ca, *cb, 0.5);
            segment(wire, pa.pos, pb.pos, wire_w * (pa.k + pb.k) * 0.5 * (1.0 + a * 0.6), col.gamma_multiply(k.min(1.0)).additive());
        };
        for j in (0..rows).step_by(ring_step) {
            for i in 0..cols {
                line(wire, at(j, i), at(j, i + 1), 1.0);
            }
        }
        for i in (0..cols).step_by(meridian_step) {
            for j in 0..rows - 1 {
                line(wire, at(j, i), at(j + 1, i), 0.75);
            }
        }
    }

    pub(super) fn draw(&mut self, p: &Painter, rect: Rect, bands: &[f32; BANDS], beat: f32, level: f32) {
        let labels = rect.height() >= 320.0 && rect.width() >= 620.0;
        let room = if labels { 1.0 } else { 0.0 };
        let s0 = (rect.width() * 0.94 / (2.15 + room)).min(rect.height() * 0.94 / 1.95);
        let c = rect.center();
        // Turns gently back and forth around the left-lateral view, tipped to look from above.
        let yaw = -0.2 + self.spin.sin() * 0.95;
        let pitch = 0.22 + (self.spin * 0.63).sin() * 0.10;
        let cam = Cam { c, s: s0 * (1.0 + beat * 0.015), yaw: yaw.sin_cos(), pitch: pitch.sin_cos() };
        let gate = (level * 7.0).clamp(0.0, 1.0);

        // 1. Backdrop: darken, then a soft glow in the blended color of what is active.
        p.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(160));
        let (mut rgb, mut wsum) = ([0.0f32; 3], 0.0);
        for r in 0..REGIONS {
            let w = self.act[r] * self.act[r];
            for k in 0..3 {
                rgb[k] += INFO[r].rgb[k] as f32 * w;
            }
            wsum += w;
        }
        let mut bg = Mesh::default();
        let center = cam.proj(PIVOT).pos;
        if wsum > 1e-3 {
            let col = Color32::from_rgb((rgb[0] / wsum) as u8, (rgb[1] / wsum) as u8, (rgb[2] / wsum) as u8);
            glow(&mut bg, center, s0 * 1.3, col.gamma_multiply(0.07 + 0.16 * gate + beat * 0.05).additive(), 32);
        }
        glow(&mut bg, center, s0 * 1.1, Color32::from_rgb(40, 34, 100).gamma_multiply(0.35).additive(), 32);
        p.add(Shape::mesh(bg));

        // 2. Glass shells: both hemispheres, cerebellum, brainstem.
        let w = (s0 * 0.0016).max(0.6);
        let mut fill = Mesh::default();
        let mut wire = Mesh::default();
        for flip in [true, false] {
            self.draw_surface(&mut fill, &mut wire, &cam, &self.hemi, NB, NA, 1, 4, flip, bands, w);
        }
        self.draw_surface(&mut fill, &mut wire, &cam, &self.cbl, CBL_V, CBL_U, 1, 7, false, bands, w * 0.8);
        self.draw_surface(&mut fill, &mut wire, &cam, &self.stem, self.stem.len() / STEM_U, STEM_U, 2, 2, false, bands, w * 0.8);
        p.add(Shape::mesh(fill));
        p.add(Shape::mesh(wire));

        // Major sulci, a little brighter than the mesh.
        let mut lines = Mesh::default();
        for line in &self.sulci {
            for seg in line.windows(2) {
                let (a, b) = (cam.proj(seg[0]), cam.proj(seg[1]));
                let k = 0.10 + 0.22 * (a.front + b.front) * 0.5;
                segment(&mut lines, a.pos, b.pos, w * 1.6 * a.k, Color32::from_rgb(190, 200, 255).gamma_multiply(k).additive());
            }
        }

        // 3. Deep structures: small wire ellipsoids with a glowing core, one per hemisphere.
        let mut glows = Mesh::default();
        for (k, &(dc, dr, rot, zoff)) in DEEP.iter().enumerate() {
            let r = FIRST_DEEP + k;
            let a = self.act[r];
            let col = rcol(r);
            let (sn, cs) = rot.sin_cos();
            for side in [1.0f32, -1.0] {
                let local = |x: f32, y: f32, z: f32| -> V3 { [dc[0] + x * cs - y * sn, dc[1] + x * sn + y * cs, (zoff + z) * side] };
                for ring in 0..3 {
                    let pts: Vec<Proj> = (0..=28)
                        .map(|i| {
                            let (u0, u1) = ((i as f32 / 28.0 * TAU).cos(), (i as f32 / 28.0 * TAU).sin());
                            cam.proj(match ring {
                                0 => local(u0 * dr[0], u1 * dr[1], 0.0),
                                1 => local(u0 * dr[0], 0.0, u1 * dr[2]),
                                _ => local(0.0, u0 * dr[1], u1 * dr[2]),
                            })
                        })
                        .collect();
                    for seg in pts.windows(2) {
                        let kk = (0.22 + 0.7 * a) * (0.4 + 0.6 * seg[0].front);
                        segment(&mut lines, seg[0].pos, seg[1].pos, w * 1.2 * seg[0].k, col.gamma_multiply(kk).additive());
                    }
                }
                let pc = cam.proj(local(0.0, 0.0, 0.0));
                let rad = dr[0].max(dr[1]) * s0 * 1.8 * pc.k;
                glow(&mut glows, pc.pos, rad, col.gamma_multiply((0.06 + 0.45 * a) * (0.5 + 0.5 * pc.front)).additive(), 16);
            }
        }

        // 4. White-matter tracts.
        for tr in &TRACTS {
            let a = self.act[tr.src].max(self.act[tr.dst]) * 0.5 + 0.1;
            let pts: Vec<Proj> = (0..=24).map(|i| cam.proj(self.tract_point(tr, i as f32 / 24.0))).collect();
            let col = theme::lerp(rcol(tr.src), rcol(tr.dst), 0.5);
            for seg in pts.windows(2) {
                let f = 0.4 + 0.6 * seg[0].front;
                segment(&mut lines, seg[0].pos, seg[1].pos, s0 * 0.010 * seg[0].k, col.gamma_multiply(0.035 * a * f).additive());
                segment(&mut lines, seg[0].pos, seg[1].pos, w * 1.3 * seg[0].k, col.gamma_multiply((0.12 + 0.3 * a) * f).additive());
            }
        }

        // 5. Neurons: links, glows for the ones firing, cell bodies.
        let proj: Vec<Proj> = self.neurons.iter().map(|n| cam.proj(n.pos)).collect();
        let lw = (s0 * 0.0011).max(0.5);
        for (i, n) in self.neurons.iter().enumerate() {
            for &j in &n.links[..n.nlinks as usize] {
                if (j as usize) < i {
                    continue;
                }
                let m = &self.neurons[j as usize];
                let (pa, pb) = (&proj[i], &proj[j as usize]);
                let f = n.flash.max(m.flash);
                let col = theme::lerp(Self::neuron_color(n), Self::neuron_color(m), 0.5);
                let k = (0.06 + 0.6 * f) * (0.3 + 0.7 * (pa.front + pb.front) * 0.5);
                segment(&mut lines, pa.pos, pb.pos, lw * (1.0 + f) * pa.k, col.gamma_multiply(k).additive());
            }
        }
        p.add(Shape::mesh(lines));

        let mut cells = Mesh::default();
        let r0 = (s0 * 0.0042).max(1.0);
        for (n, pr) in self.neurons.iter().zip(&proj) {
            let col = Self::neuron_color(n);
            let depth = 0.3 + 0.7 * pr.front;
            let r = r0 * n.size * pr.k;
            if n.flash > 0.05 {
                glow(&mut glows, pr.pos, r * (3.0 + 5.0 * n.flash), col.gamma_multiply(0.55 * n.flash * depth).additive(), 12);
            }
            let charge = n.v.clamp(0.0, 1.0);
            let body = theme::lerp(col, Color32::WHITE, n.flash * 0.7).gamma_multiply((0.28 + 0.22 * charge + 0.5 * n.flash) * depth);
            disc(&mut cells, pr.pos, r * (1.0 + n.flash * 0.6), body.additive(), 6);
        }

        // 6. Action potentials racing along local links, and comets along the tracts.
        for pl in &self.pulses {
            let (a, b) = (&proj[pl.from as usize], &proj[pl.to as usize]);
            let pos = a.pos + (b.pos - a.pos) * pl.t;
            let col = theme::lerp(Self::neuron_color(&self.neurons[pl.from as usize]), Color32::WHITE, 0.5);
            disc(&mut cells, pos, r0 * 0.55 * a.k, col.gamma_multiply(0.9 * (0.3 + 0.7 * a.front)).additive(), 5);
        }
        for tp in &self.tract_pulses {
            let tr = &TRACTS[tp.tract as usize];
            let col = if tp.band != u8::MAX { band_color(tp.band as usize) } else { theme::lerp(rcol(tr.src), rcol(tr.dst), tp.t) };
            for k in 0..7 {
                let tt = tp.t - k as f32 * 0.025 * (1.0 / tr.speed).min(1.0);
                if tt < 0.0 {
                    break;
                }
                let fade = 1.0 - k as f32 / 7.0;
                let pr = cam.proj(self.tract_point(tr, tt));
                let depth = 0.4 + 0.6 * pr.front;
                if k == 0 {
                    glow(&mut glows, pr.pos, r0 * 5.0 * pr.k, col.gamma_multiply(0.6 * depth).additive(), 10);
                    disc(&mut cells, pr.pos, r0 * 1.1 * pr.k, theme::lerp(col, Color32::WHITE, 0.6).gamma_multiply(depth).additive(), 6);
                } else {
                    disc(&mut cells, pr.pos, r0 * (0.9 * fade + 0.2) * pr.k, col.gamma_multiply(0.7 * fade * depth).additive(), 5);
                }
            }
        }
        p.add(Shape::mesh(glows));
        p.add(Shape::mesh(cells));

        // 7. The cochlea: a tonotopic spiral, high frequencies at the base, lows at the apex.
        self.draw_cochlea(p, &cam, s0, bands);

        // 8. Labels.
        if labels {
            self.draw_labels(p, &cam, s0, gate);
        }
    }

    fn draw_cochlea(&self, p: &Painter, cam: &Cam, s: f32, bands: &[f32; BANDS]) {
        const N: usize = 90;
        const TURNS: f32 = 2.6;
        let pt = |u: f32| -> V3 {
            // u = 0 at the base (outer end, highs), 1 at the apex (center, lows).
            let a = u * TURNS * TAU + 0.6;
            let r = COCHLEA_R * (1.0 - 0.82 * u);
            [COCHLEA[0] + a.cos() * r, COCHLEA[1] + a.sin() * r, COCHLEA[2] + u * 0.03]
        };
        let mut m = Mesh::default();
        for i in 0..N {
            let (u0, u1) = (i as f32 / N as f32, (i + 1) as f32 / N as f32);
            let band = ((1.0 - (u0 + u1) * 0.5) * (BANDS - 1) as f32).round() as usize;
            let a = tuned(bands, band);
            let col = band_color(band);
            let (p0, p1) = (cam.proj(pt(u0)), cam.proj(pt(u1)));
            let w = s * 0.009 * (1.0 - 0.6 * u0) * p0.k;
            let depth = 0.4 + 0.6 * p0.front;
            segment(&mut m, p0.pos, p1.pos, w, theme::lerp(Color32::from_rgb(60, 66, 110), col, 0.25 + 0.75 * a).gamma_multiply((0.45 + 0.55 * a) * depth).additive());
            if a > 0.1 {
                glow(&mut m, p0.pos, w * 2.6, col.gamma_multiply(0.35 * a * depth).additive(), 8);
            }
        }
        p.add(Shape::mesh(m));
    }

    fn draw_labels(&self, p: &Painter, cam: &Cam, s: f32, gate: f32) {
        let size = (s * 0.034).clamp(10.0, 15.0);
        let name_font = FontId::proportional(size);
        let role_font = FontId::proportional(size * 0.82);
        let c = cam.c;
        for &(r, side, ly, anchor) in &LABELS {
            let (name, role, col, a) = if r == COCHLEA_LABEL {
                ("Cochlea", "frequency → place", Color32::from_rgb(255, 196, 120), gate * 0.8)
            } else {
                (INFO[r].name, INFO[r].role, rcol(r), self.act[r])
            };
            let a = a.clamp(0.0, 1.0);
            let an = cam.proj(self.lift(anchor));
            let depth = 0.35 + 0.65 * an.front;
            let elbow = c + vec2(side * 1.07, ly - PIVOT[1]) * s;
            let text_pos = c + vec2(side * 1.10, ly - PIVOT[1]) * s;
            p.line_segment([an.pos, elbow], Stroke::new(1.0, col.gamma_multiply((0.10 + 0.45 * a) * depth)));
            p.circle_filled(an.pos, 2.0 + a * 2.0, col.gamma_multiply((0.5 + 0.5 * a) * depth));
            let align = if side < 0.0 { Align2::RIGHT_BOTTOM } else { Align2::LEFT_BOTTOM };
            let name_col = theme::lerp(theme::TEXT_DIM, theme::lerp(col, Color32::WHITE, 0.35), 0.25 + 0.75 * a);
            p.text(text_pos + vec2(0.0, 1.0), align, name, name_font.clone(), name_col.gamma_multiply(0.55 + 0.45 * a));
            let role_align = if side < 0.0 { Align2::RIGHT_TOP } else { Align2::LEFT_TOP };
            p.text(text_pos + vec2(0.0, 3.0), role_align, role, role_font.clone(), theme::TEXT_FAINT.gamma_multiply(0.7 + 0.3 * a));
            // Activity meter under the text.
            let len = s * 0.16;
            let y = text_pos.y + 3.0 + size * 0.82 + 5.0;
            let x0 = text_pos.x;
            p.line_segment([pos2(x0, y), pos2(x0 + side * len, y)], Stroke::new(2.0, Color32::from_white_alpha(14)));
            if a > 0.01 {
                p.line_segment([pos2(x0, y), pos2(x0 + side * len * a, y)], Stroke::new(2.0, col.gamma_multiply(0.5 + 0.5 * a)));
            }
        }
    }
}

/// Soft radial glow: `col` at the center fading to nothing at radius `r`.
fn glow(mesh: &mut Mesh, c: Pos2, r: f32, col: Color32, n: u32) {
    let i0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, col);
    for k in 0..n {
        let a = k as f32 / n as f32 * TAU;
        mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * r, Color32::TRANSPARENT);
    }
    for k in 0..n {
        mesh.add_triangle(i0, i0 + 1 + k, i0 + 1 + (k + 1) % n);
    }
}

fn disc(mesh: &mut Mesh, c: Pos2, r: f32, col: Color32, n: u32) {
    let i0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, col);
    for k in 0..n {
        let a = k as f32 / n as f32 * TAU;
        mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * r, col);
    }
    for k in 0..n {
        mesh.add_triangle(i0, i0 + 1 + k, i0 + 1 + (k + 1) % n);
    }
}

fn segment(mesh: &mut Mesh, a: Pos2, b: Pos2, w: f32, col: Color32) {
    let d = b - a;
    let len = d.length();
    if len < 1e-3 {
        return;
    }
    let n = vec2(-d.y, d.x) / len * (w * 0.5);
    quad(mesh, [a + n, b + n, b - n, a - n], [col; 4]);
}
