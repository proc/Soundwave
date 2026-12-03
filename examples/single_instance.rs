//! Headless check of single-instance forwarding (Windows/Linux), without opening a window.
//!
//! ```sh
//! cargo run --example single_instance -- /tmp/si-test &          # prints "primary", waits
//! cargo run --example single_instance -- /tmp/si-test a.mp3 b.flac  # prints "forwarded"
//! ```
//!
//! The first process prints each message it receives (`received: [...]`) and exits after
//! `--count N` messages (default 1) or 30 seconds. Launches that arrive between two polls are
//! merged into one batch, as the app handles them in one frame.

#[cfg(not(target_os = "macos"))]
fn main() {
    use soundwave::single_instance::{Claim, claim_in};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut count = 1;
    if let Some(i) = args.iter().position(|a| a == "--count") {
        count = args.get(i + 1).and_then(|n| n.parse().ok()).expect("--count N");
        args.drain(i..i + 2);
    }
    let dir = PathBuf::from(args.first().expect("usage: single_instance <dir> [--count N] [paths...]"));
    let paths: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();

    match claim_in(&dir, &paths) {
        Claim::Forwarded => println!("forwarded"),
        Claim::Primary => {
            println!("primary");
            let start = Instant::now();
            let mut seen = 0;
            while seen < count && start.elapsed() < Duration::from_secs(30) {
                if let Some(got) = soundwave::single_instance::take() {
                    println!("received: {got:?}");
                    seen += 1;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if seen < count {
                eprintln!("timed out after {seen} message(s)");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    eprintln!("single-instance forwarding isn't used on macOS (Apple Events reach the running app)");
}
