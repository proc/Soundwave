//! Drives the real audio engine (muted) against the default output device and checks
//! position tracking, seeking and gapless track chaining.
//!
//!     cargo run --release --example engine_smoke -- a.wav b.mp3

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use soundwave::engine::{Command, Engine, Event};
use soundwave::playlist::Playlist;

fn main() {
    let files: Vec<std::path::PathBuf> = std::env::args().skip(1).map(Into::into).collect();
    assert!(files.len() >= 2, "need two files");
    let playlist = Arc::new(Mutex::new(Playlist::default()));
    let ids: Vec<u64> = files.iter().map(|f| playlist.lock().add(f.clone())).collect();
    let engine = Engine::new(playlist.clone(), Box::new(|| {}), None, Default::default());
    if let Some(e) = &engine.error {
        println!("SKIP: no audio device ({e})");
        return;
    }
    engine.set_volume(0.0); // silent test
    let rate = engine.rate() as f64;
    println!("device: {} @ {} Hz", engine.device_name(), rate);

    let mut segments: Vec<(u64, u64, f64)> = Vec::new();
    let mut ended = None;
    let pump = |engine: &Engine, segments: &mut Vec<(u64, u64, f64)>, ended: &mut Option<u64>| {
        while let Ok(ev) = engine.events.try_recv() {
            match ev {
                Event::Segment { id, start_frame, start_secs, info, seq } => {
                    println!("  segment id={id} start_frame={start_frame} start_secs={start_secs:.3} seq={seq} info={info:?}");
                    segments.push((id, start_frame, start_secs));
                }
                Event::Ended { at_frame, .. } => {
                    println!("  ended at_frame={at_frame}");
                    *ended = Some(at_frame);
                }
                Event::Error { id, message } => println!("  error id={id}: {message}"),
            }
        }
    };
    let pos = |engine: &Engine, segs: &[(u64, u64, f64)]| {
        let c = engine.consumed();
        let s = segs.iter().rev().find(|s| s.1 <= c).copied().unwrap_or(segs[0]);
        (s.0, s.2 + c.saturating_sub(s.1) as f64 / rate)
    };

    // 1. Playback advances in real time.
    engine.send(Command::Play { id: ids[0], path: files[0].clone(), start: 0.0, seq: 1 });
    std::thread::sleep(Duration::from_millis(1000));
    pump(&engine, &mut segments, &mut ended);
    let (_, p) = pos(&engine, &segments);
    println!("after 1.0s: position {p:.3}s");
    assert!((0.8..1.2).contains(&p), "position should be ~1s, got {p}");

    // 2. Seek is immediate and accurate.
    segments.clear();
    let t = Instant::now();
    engine.send(Command::Seek { id: ids[0], secs: 3.5, seq: 2 });
    while segments.is_empty() {
        pump(&engine, &mut segments, &mut ended);
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("seek acknowledged in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    std::thread::sleep(Duration::from_millis(500));
    let (_, p) = pos(&engine, &segments);
    println!("0.5s after seek to 3.5: position {p:.3}s");
    assert!((3.85..4.15).contains(&p), "position should be ~4.0s, got {p}");

    // 3. Pause stops the clock.
    engine.set_paused(true);
    std::thread::sleep(Duration::from_millis(100));
    let c0 = engine.consumed();
    std::thread::sleep(Duration::from_millis(400));
    let c1 = engine.consumed();
    println!("paused: consumed advanced by {} frames", c1 - c0);
    assert_eq!(c0, c1, "consumed must not advance while paused");
    engine.set_paused(false);

    // 4. Gapless transition to the next track, then end of queue.
    let deadline = Instant::now() + Duration::from_secs(15);
    while ended.is_none() && Instant::now() < deadline {
        pump(&engine, &mut segments, &mut ended);
        std::thread::sleep(Duration::from_millis(20));
    }
    let first = segments.iter().find(|s| s.0 == ids[0]).unwrap();
    let second = segments.iter().find(|s| s.0 == ids[1]).expect("second track should be chained");
    let first_len = (second.1 - first.1) as f64 / rate + first.2;
    println!("track 1 played from {:.3}s, chained after {:.4}s of audio (gapless boundary at frame {})", first.2, first_len, second.1);
    let ended_at = ended.expect("queue should end");
    while engine.consumed() < ended_at {
        std::thread::sleep(Duration::from_millis(20));
    }
    let total2 = (ended_at - second.1) as f64 / rate;
    println!("track 2 length as played: {total2:.4}s");
    println!("PASS");
}
