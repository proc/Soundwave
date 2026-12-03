//! Tag reading (title / artist / album / duration / cover art) and a background scanner pool.

use std::path::{Path, PathBuf};

use crossbeam_channel::{Receiver, Sender, unbounded};
use symphonia::core::formats::TrackType;
use symphonia::core::meta::{MetadataRevision, StandardTag, StandardVisualKey};

use super::source::{is_supported, probe};

#[derive(Default, Clone, Debug)]
pub struct TagInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<String>,
    pub duration: Option<f64>,
    pub cover: Option<Vec<u8>>,
}

fn set(slot: &mut Option<String>, v: &str) {
    let v = v.trim();
    if slot.is_none() && !v.is_empty() {
        *slot = Some(v.to_string());
    }
}

fn merge(info: &mut TagInfo, rev: &MetadataRevision, want_cover: bool) {
    let tags = rev.media.tags.iter().chain(rev.per_track.iter().flat_map(|t| t.metadata.tags.iter()));
    for tag in tags {
        match &tag.std {
            Some(StandardTag::TrackTitle(s)) => set(&mut info.title, s),
            Some(StandardTag::Artist(s)) => set(&mut info.artist, s),
            Some(StandardTag::Album(s)) => set(&mut info.album, s),
            Some(StandardTag::AlbumArtist(s)) => set(&mut info.album_artist, s),
            Some(StandardTag::Genre(s)) => set(&mut info.genre, s),
            Some(StandardTag::RecordingDate(s)) | Some(StandardTag::ReleaseDate(s)) => {
                set(&mut info.year, s.get(..4).unwrap_or(s))
            }
            _ => {}
        }
    }
    if want_cover && info.cover.is_none() {
        let visuals: Vec<_> = rev
            .media
            .visuals
            .iter()
            .chain(rev.per_track.iter().flat_map(|t| t.metadata.visuals.iter()))
            .collect();
        let front = visuals
            .iter()
            .find(|v| v.usage == Some(StandardVisualKey::FrontCover))
            .or_else(|| visuals.first());
        if let Some(v) = front {
            info.cover = Some(v.data.to_vec());
        }
    }
}

/// Reads tags from a file. `want_cover` also extracts embedded artwork (or a folder image).
pub fn read_tags(path: &Path, want_cover: bool) -> Result<TagInfo, String> {
    let mut format = probe(path)?;
    let mut info = TagInfo::default();

    if let Some(track) = format.default_track(TrackType::Audio) {
        let rate = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .and_then(|a| a.sample_rate);
        info.duration = match (track.time_base, track.duration) {
            (Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64()),
            _ => None,
        }
        .or_else(|| Some(track.num_frames? as f64 / rate? as f64));
    }

    let mut md = format.metadata();
    loop {
        if let Some(rev) = md.current() {
            merge(&mut info, rev, want_cover);
        }
        if md.is_latest() {
            break;
        }
        md.pop();
    }
    if want_cover && info.cover.is_none() {
        info.cover = folder_cover(path);
    }
    Ok(info)
}

/// Looks for cover.jpg / folder.png etc. next to the file.
fn folder_cover(path: &Path) -> Option<Vec<u8>> {
    let dir = path.parent()?;
    let names = ["cover", "folder", "front", "album", "artwork"];
    let entries = std::fs::read_dir(dir).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            matches!(ext.as_str(), "jpg" | "jpeg" | "png") && names.contains(&stem.as_str())
        })
        .collect();
    candidates.sort();
    candidates.first().and_then(|p| std::fs::read(p).ok())
}

/// Recursively collects supported audio files from files and folders, in natural order.
pub fn collect_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if p.is_dir() {
            if depth > 32 {
                return;
            }
            let Ok(rd) = std::fs::read_dir(p) else { return };
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            entries.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
            for e in entries {
                let hidden = e.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
                if !hidden {
                    walk(&e, out, depth + 1);
                }
            }
        } else if is_supported(p) {
            out.push(p.to_path_buf());
        }
    }
    let mut out = Vec::new();
    for p in paths {
        walk(p, &mut out, 0);
    }
    out
}

/// Compares strings so that "Track 2" sorts before "Track 10".
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut nx = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    nx.push(c);
                    a.next();
                }
                let mut ny = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    ny.push(c);
                    b.next();
                }
                let o = nx.trim_start_matches('0').len().cmp(&ny.trim_start_matches('0').len())
                    .then_with(|| nx.trim_start_matches('0').cmp(ny.trim_start_matches('0')));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

pub enum ScanResult {
    Tags { id: u64, info: Result<TagInfo, String> },
    Files(Vec<PathBuf>),
}

enum Job {
    Tags(u64, PathBuf),
    Collect(Vec<PathBuf>),
}

/// A small worker pool for tag reading and folder walking.
pub struct Scanner {
    tx: Sender<Job>,
    pub results: Receiver<ScanResult>,
}

impl Scanner {
    pub fn new(repaint: impl Fn() + Send + Sync + Clone + 'static) -> Self {
        let (tx, rx) = unbounded::<Job>();
        let (rtx, rrx) = unbounded();
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
        for i in 0..workers {
            let rx = rx.clone();
            let rtx = rtx.clone();
            let repaint = repaint.clone();
            std::thread::Builder::new()
                .name(format!("soundwave-scan-{i}"))
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        let r = match job {
                            Job::Tags(id, p) => ScanResult::Tags { id, info: read_tags(&p, false) },
                            Job::Collect(paths) => ScanResult::Files(collect_files(&paths)),
                        };
                        if rtx.send(r).is_err() {
                            return;
                        }
                        // Batch repaints while a big scan is in flight.
                        if rx.is_empty() {
                            repaint();
                        }
                    }
                })
                .expect("spawn scanner");
        }
        Self { tx, results: rrx }
    }

    pub fn scan_tags(&self, id: u64, path: PathBuf) {
        let _ = self.tx.send(Job::Tags(id, path));
    }

    pub fn collect(&self, paths: Vec<PathBuf>) {
        let _ = self.tx.send(Job::Collect(paths));
    }
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;
    use std::cmp::Ordering::*;

    #[test]
    fn natural_order() {
        assert_eq!(natural_cmp("Track 2", "Track 10"), Less);
        assert_eq!(natural_cmp("a10", "a9"), Greater);
        assert_eq!(natural_cmp("abc", "ABC"), Equal);
    }
}
