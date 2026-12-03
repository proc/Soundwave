//! Decodes files through the full playback pipeline (decode → channel map → resample → EQ)
//! without an audio device, and reports what came out. Useful for verifying format support:
//!
//!     cargo run --release --example decode_check -- song.mp3 movie.mp4 …

use std::time::Instant;

use soundwave::engine::dsp::{EqSettings, Equalizer, Resampler, map_channels};
use soundwave::engine::meta::read_tags;
use soundwave::engine::source::Source;

fn main() {
    let out_rate = 48_000;
    let out_ch = 2;
    let mut failures = 0;
    for path in std::env::args().skip(1) {
        let path = std::path::PathBuf::from(path);
        let t0 = Instant::now();
        let mut src = match Source::open(&path) {
            Ok(s) => s,
            Err(e) => {
                println!("FAIL {}: {e}", path.display());
                failures += 1;
                continue;
            }
        };
        let mut resampler = (src.sample_rate != out_rate)
            .then(|| Resampler::new(src.sample_rate, out_rate, out_ch).unwrap());
        let mut eq = Equalizer::new(
            &EqSettings { enabled: true, preamp_db: -3.0, gains_db: [3.0; 10] },
            out_rate,
            out_ch,
        );
        let (mut buf, mut mapped, mut out) = (Vec::new(), Vec::new(), Vec::new());
        let (mut in_frames, mut out_frames, mut peak) = (0u64, 0u64, 0f32);
        loop {
            match src.next_chunk(&mut buf) {
                Ok(Some(c)) => {
                    in_frames += (buf.len() / c.channels) as u64;
                    mapped.clear();
                    map_channels(&buf, c.channels, out_ch, &mut mapped);
                    out.clear();
                    match resampler.as_mut() {
                        Some(r) => r.process(&mapped, &mut out),
                        None => out.extend_from_slice(&mapped),
                    }
                }
                Ok(None) => {
                    out.clear();
                    if let Some(r) = resampler.as_mut() {
                        r.finish(&mut out);
                    }
                    eq.process(&mut out);
                    out_frames += (out.len() / out_ch) as u64;
                    break;
                }
                Err(e) => {
                    println!("  decode error: {e}");
                    break;
                }
            }
            eq.process(&mut out);
            peak = out.iter().fold(peak, |m, s| m.max(s.abs()));
            out_frames += (out.len() / out_ch) as u64;
        }
        let tags = read_tags(&path, true).unwrap_or_default();
        let secs = in_frames as f64 / src.sample_rate as f64;
        println!(
            "OK   {} [{} {} Hz {}ch] dur={:.3}s decoded={:.3}s out={:.3}s@48k peak={:.3} title={:?} artist={:?} cover={} ({:.0} ms)",
            path.file_name().unwrap().to_string_lossy(),
            src.codec,
            src.sample_rate,
            src.channels,
            src.duration.unwrap_or(f64::NAN),
            secs,
            out_frames as f64 / out_rate as f64,
            peak,
            tags.title,
            tags.artist,
            tags.cover.map(|c| c.len()).unwrap_or(0),
            t0.elapsed().as_secs_f64() * 1000.0,
        );
    }
    std::process::exit(failures);
}
