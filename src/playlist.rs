//! The play queue. Shared between the UI and the decoder thread (which asks it for the next
//! track when one ends, so transitions are gapless even when the window is hidden).

use std::path::{Path, PathBuf};

use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    #[serde(skip)]
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
    #[serde(default)]
    pub scanned: bool,
    #[serde(skip)]
    pub failed: bool,
}

impl Track {
    fn new(id: u64, path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Self {
            id,
            path,
            title,
            artist: String::new(),
            album: String::new(),
            duration: None,
            scanned: false,
            failed: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Title,
    Artist,
    Album,
    Duration,
    Path,
}

#[derive(Default)]
pub struct Playlist {
    pub tracks: Vec<Track>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    /// Bumped on every structural change so views can cache derived data.
    pub version: u64,
    next_id: u64,
    shuffle_order: Vec<u64>,
}

impl Playlist {
    pub fn add(&mut self, path: PathBuf) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.tracks.push(Track::new(id, path));
        self.touch();
        id
    }

    pub fn add_track(&mut self, mut t: Track) -> u64 {
        self.next_id += 1;
        t.id = self.next_id;
        let id = t.id;
        self.tracks.push(t);
        self.touch();
        id
    }

    pub fn contains_path(&self, p: &Path) -> bool {
        self.tracks.iter().any(|t| t.path == p)
    }

    pub fn remove(&mut self, ids: &[u64]) {
        self.tracks.retain(|t| !ids.contains(&t.id));
        self.touch();
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
        self.touch();
    }

    pub fn get(&self, id: u64) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }

    pub fn set_shuffle(&mut self, on: bool, current: Option<u64>) {
        self.shuffle = on;
        if on {
            self.reshuffle(current);
        }
    }

    /// Generates a new random order, keeping `current` at the front.
    pub fn reshuffle(&mut self, current: Option<u64>) {
        let mut ids: Vec<u64> = self.tracks.iter().map(|t| t.id).collect();
        ids.shuffle(&mut rand::rng());
        if let Some(c) = current
            && let Some(p) = ids.iter().position(|&i| i == c) {
                ids.swap(0, p);
            }
        self.shuffle_order = ids;
    }

    fn order(&mut self) -> Vec<u64> {
        if self.shuffle {
            if self.shuffle_order.len() != self.tracks.len()
                || !self.shuffle_order.iter().all(|id| self.get(*id).is_some())
            {
                self.reshuffle(None);
            }
            self.shuffle_order.clone()
        } else {
            self.tracks.iter().map(|t| t.id).collect()
        }
    }

    pub fn first(&mut self) -> Option<u64> {
        self.order().first().copied()
    }

    /// The track that follows `id`. `auto` is true when a track finished on its own.
    pub fn next_after(&mut self, id: u64, auto: bool) -> Option<u64> {
        if auto && self.repeat == RepeatMode::One && self.get(id).is_some() {
            return Some(id);
        }
        let order = self.order();
        let pos = order.iter().position(|&i| i == id)?;
        if pos + 1 < order.len() {
            Some(order[pos + 1])
        } else if self.repeat != RepeatMode::Off || !auto {
            if self.shuffle && auto {
                self.reshuffle(None);
                return self.order().first().copied();
            }
            order.first().copied().filter(|_| self.repeat != RepeatMode::Off)
        } else {
            None
        }
    }

    pub fn prev_before(&mut self, id: u64) -> Option<u64> {
        let order = self.order();
        let pos = order.iter().position(|&i| i == id)?;
        if pos > 0 {
            Some(order[pos - 1])
        } else if self.repeat == RepeatMode::All {
            order.last().copied()
        } else {
            Some(id)
        }
    }

    pub fn sort(&mut self, key: SortKey, ascending: bool) {
        let cmp_str = |a: &str, b: &str| a.to_lowercase().cmp(&b.to_lowercase());
        self.tracks.sort_by(|a, b| {
            let o = match key {
                SortKey::Title => cmp_str(&a.title, &b.title),
                SortKey::Artist => cmp_str(&a.artist, &b.artist)
                    .then_with(|| cmp_str(&a.album, &b.album))
                    .then_with(|| a.path.cmp(&b.path)),
                SortKey::Album => {
                    cmp_str(&a.album, &b.album).then_with(|| a.path.cmp(&b.path))
                }
                SortKey::Duration => a
                    .duration
                    .unwrap_or(0.0)
                    .partial_cmp(&b.duration.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Path => a.path.cmp(&b.path),
            };
            if ascending { o } else { o.reverse() }
        });
        self.touch();
    }

    /// Moves the given tracks so they start at `to` (an index in the pre-move list).
    pub fn move_tracks(&mut self, ids: &[u64], to: usize) {
        let before = self.tracks[..to.min(self.tracks.len())]
            .iter()
            .filter(|t| ids.contains(&t.id))
            .count();
        let (moving, mut rest): (Vec<Track>, Vec<Track>) =
            self.tracks.drain(..).partition(|t| ids.contains(&t.id));
        let at = (to - before).min(rest.len());
        rest.splice(at..at, moving);
        self.tracks = rest;
        self.touch();
    }

    fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    pub fn mark_changed(&mut self) {
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(n: usize) -> (Playlist, Vec<u64>) {
        let mut p = Playlist::default();
        let ids = (0..n).map(|i| p.add(format!("/t{i}.mp3").into())).collect();
        (p, ids)
    }

    #[test]
    fn sequential_and_repeat() {
        let (mut p, ids) = pl(3);
        assert_eq!(p.next_after(ids[0], true), Some(ids[1]));
        assert_eq!(p.next_after(ids[2], true), None);
        p.repeat = RepeatMode::All;
        assert_eq!(p.next_after(ids[2], true), Some(ids[0]));
        p.repeat = RepeatMode::One;
        assert_eq!(p.next_after(ids[1], true), Some(ids[1]));
        assert_eq!(p.next_after(ids[1], false), Some(ids[2]));
    }

    #[test]
    fn shuffle_visits_all() {
        let (mut p, ids) = pl(20);
        p.set_shuffle(true, Some(ids[5]));
        let mut seen = vec![ids[5]];
        let mut cur = ids[5];
        while let Some(n) = p.next_after(cur, true) {
            seen.push(n);
            cur = n;
        }
        seen.sort();
        assert_eq!(seen, ids);
    }

    #[test]
    fn move_tracks_reorders() {
        let (mut p, ids) = pl(5);
        p.move_tracks(&[ids[0], ids[1]], 4);
        let now: Vec<u64> = p.tracks.iter().map(|t| t.id).collect();
        assert_eq!(now, vec![ids[2], ids[3], ids[0], ids[1], ids[4]]);
    }
}
