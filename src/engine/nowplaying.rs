//! What another player (Spotify first) is playing, for showing titles and artwork while
//! visualizing system audio.
//!
//! - **macOS:** asks Spotify, then Music, over AppleScript, but only if it is already running
//!   (so this never launches them). The first query makes macOS ask permission to control them.
//! - **Linux:** MPRIS through `playerctl`, if installed, preferring Spotify.
//! - **Windows:** not supported yet; the visualizers still work, just without titles.
//!
//! All lookups shell out to tools that ship with the OS (`osascript`, `curl`) or are common
//! (`playerctl`), so there are no extra dependencies, and they run off the UI thread.

use std::process::Command;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalTrack {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
}

/// The track another player is on, if one is playing or paused.
pub fn query() -> Option<ExternalTrack> {
    imp::query()
}

/// Downloads (or, for `file://` URLs, reads) artwork. `http(s)` uses the system `curl`.
pub fn fetch_art(url: &str) -> Option<Vec<u8>> {
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::read(percent_decode(path)).ok();
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let out = Command::new("curl").args(["-sfL", "--max-time", "8", "--max-filesize", "10000000", "--", url]).output().ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
/// Parses `player \n title \n artist \n album \n art-url` lines.
fn parse(text: &str) -> Option<ExternalTrack> {
    let mut lines = text.lines().map(str::trim);
    let player = lines.next()?.to_string();
    let title = lines.next()?.to_string();
    if player.is_empty() || title.is_empty() {
        return None;
    }
    let artist = lines.next().unwrap_or_default().to_string();
    let album = lines.next().unwrap_or_default().to_string();
    let art_url = lines.next().filter(|u| !u.is_empty() && *u != "missing value").map(str::to_string);
    Some(ExternalTrack { player, title, artist, album, art_url })
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    fn running(process: &str) -> bool {
        Command::new("pgrep").args(["-xq", process]).status().is_ok_and(|s| s.success())
    }

    pub fn query() -> Option<ExternalTrack> {
        // Checking first matters: `tell application` would launch the app.
        let script = if running("Spotify") {
            r#"tell application "Spotify"
                if player state is stopped then return ""
                set t to current track
                return "Spotify" & linefeed & (name of t) & linefeed & (artist of t) & linefeed & (album of t) & linefeed & (artwork url of t)
            end tell"#
        } else if running("Music") {
            r#"tell application "Music"
                if player state is stopped then return ""
                set t to current track
                return "Music" & linefeed & (name of t) & linefeed & (artist of t) & linefeed & (album of t)
            end tell"#
        } else {
            return None;
        };
        let out = Command::new("osascript").args(["-e", script]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        parse(&String::from_utf8_lossy(&out.stdout))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    pub fn query() -> Option<ExternalTrack> {
        let out = Command::new("playerctl")
            .args([
                "--player=spotify,%any",
                "metadata",
                "--format",
                "{{playerName}}\n{{title}}\n{{artist}}\n{{album}}\n{{mpris:artUrl}}",
            ])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let mut t = parse(&String::from_utf8_lossy(&out.stdout))?;
        if t.player == "spotify" {
            t.player = "Spotify".into();
        }
        Some(t)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod imp {
    use super::*;

    pub fn query() -> Option<ExternalTrack> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_player_output() {
        let t = parse("Spotify\nParanoid Android\nRadiohead\nOK Computer\nhttps://i.scdn.co/image/abc\n").unwrap();
        assert_eq!(t.title, "Paranoid Android");
        assert_eq!(t.art_url.as_deref(), Some("https://i.scdn.co/image/abc"));
        assert!(parse("").is_none());
        assert!(parse("Spotify\n\n").is_none());
        assert_eq!(parse("Music\nSong\nArtist\nAlbum\nmissing value").unwrap().art_url, None);
    }

    #[test]
    fn decodes_file_urls() {
        assert_eq!(percent_decode("/home/me/My%20Music/cover.jpg"), "/home/me/My Music/cover.jpg");
        assert_eq!(percent_decode("/a%2"), "/a%2");
    }
}
