//! Headless check of file type associations (src/assoc.rs).
//!
//!   cargo run --example assoc_check                 # show which app opens each type
//!   cargo run --example assoc_check -- --set mp3 m4a # make Soundwave the default for these
//!
//! `--set` accepts any extension, including made-up ones, which is handy for testing without
//! touching real associations. On macOS it only works when run from inside an `.app` bundle.

use soundwave::assoc::{self, FileType, TYPES};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("support: {:?}", assoc::support());

    let types: Vec<&FileType> = if let Some(rest) = args.strip_prefix(&["--set".to_string()]) {
        // Use the known entry when there is one, otherwise a made-up type for testing.
        let types: Vec<&FileType> = rest
            .iter()
            .map(|ext| {
                TYPES.iter().find(|t| t.ext == ext.as_str()).unwrap_or_else(|| {
                    let ext: &'static str = Box::leak(ext.clone().into_boxed_str());
                    let mime: &'static str = Box::leak(format!("application/x-{ext}").into_boxed_str());
                    Box::leak(Box::new(FileType { ext, name: "Test type", mimes: Box::leak(Box::new([mime])), video: false }))
                })
            })
            .collect();
        println!("set_default: {:?}", assoc::set_default(&types));
        types
    } else {
        TYPES.iter().collect()
    };

    for (t, h) in types.iter().zip(assoc::current(&types)) {
        println!("  .{:<6} {:?}", t.ext, h);
    }
}
