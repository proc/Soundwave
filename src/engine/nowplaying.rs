//! What another player (Spotify first) is playing, for showing titles and artwork while
//! visualizing system audio.
//!
//! - **macOS:** asks Spotify, then Music, over AppleScript, but only if it is already running
//!   (so this never launches them). The first query makes macOS ask permission to control them.
//! - **Linux:** asks MPRIS players (Spotify, browsers, VLC, Rhythmbox…) over D-Bus directly,
//!   preferring Spotify.
//! - **Windows:** the system media controls (the "now playing" in the volume flyout), which
//!   Spotify, browsers and most players publish to, preferring Spotify.
//!
//! macOS shells out to `osascript`, and web artwork is downloaded with the system `curl`. All of
//! this runs off the UI thread.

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
    #[cfg(windows)]
    if let Some(key) = url.strip_prefix(imp::THUMBNAIL) {
        return imp::thumbnail(key);
    }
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

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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
    use std::collections::HashMap;
    use std::sync::Mutex;
    use zbus::blocking::{Connection, Proxy, fdo::DBusProxy};
    use zbus::zvariant::{OwnedValue, Value};

    const PREFIX: &str = "org.mpris.MediaPlayer2.";
    const PATH: &str = "/org/mpris/MediaPlayer2";

    /// The session bus connection, reused between polls and reopened after an error.
    static BUS: Mutex<Option<Connection>> = Mutex::new(None);

    pub fn query() -> Option<ExternalTrack> {
        let mut bus = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if bus.is_none() {
            *bus = Connection::session().ok();
        }
        let result = players(bus.as_ref()?);
        if result.is_err() {
            *bus = None;
        }
        result.ok()?
    }

    fn players(conn: &Connection) -> zbus::Result<Option<ExternalTrack>> {
        let mut names: Vec<String> =
            DBusProxy::new(conn)?.list_names()?.into_iter().map(|n| n.to_string()).filter(|n| n.starts_with(PREFIX)).collect();
        // Spotify first; otherwise in a stable order.
        names.sort_by_key(|n| (!n[PREFIX.len()..].to_lowercase().starts_with("spotify"), n.clone()));
        let mut paused = None;
        for name in names {
            // One player that misbehaves shouldn't hide the others.
            let Ok(Some((playing, track))) = player(conn, &name) else { continue };
            if playing {
                return Ok(Some(track));
            }
            paused.get_or_insert(track);
        }
        Ok(paused)
    }

    /// A player's track, and whether it is playing (rather than paused).
    fn player(conn: &Connection, name: &str) -> zbus::Result<Option<(bool, ExternalTrack)>> {
        let p = Proxy::new(conn, name, PATH, "org.mpris.MediaPlayer2.Player")?;
        let playing = match p.get_property::<String>("PlaybackStatus")?.as_str() {
            "Playing" => true,
            "Paused" => false,
            _ => return Ok(None),
        };
        let meta: HashMap<String, OwnedValue> = p.get_property("Metadata")?;
        let title = text(meta.get("xesam:title"));
        if title.is_empty() {
            return Ok(None);
        }
        let identity = Proxy::new(conn, name, PATH, "org.mpris.MediaPlayer2")?.get_property::<String>("Identity").unwrap_or_default();
        let player = if identity.is_empty() { player_name(name) } else { identity };
        let art_url = Some(text(meta.get("mpris:artUrl"))).filter(|u| !u.is_empty());
        Ok(Some((
            playing,
            ExternalTrack { player, title, artist: text(meta.get("xesam:artist")), album: text(meta.get("xesam:album")), art_url },
        )))
    }

    /// A metadata string, or a list of them (artists) joined with commas.
    fn text(v: Option<&OwnedValue>) -> String {
        match v.map(|v| &**v) {
            Some(Value::Str(s)) => s.to_string(),
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| if let Value::Str(s) = x { Some(s.to_string()) } else { None })
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        }
    }

    /// "org.mpris.MediaPlayer2.spotify" → "Spotify"; "…firefox.instance_1_23" → "Firefox".
    fn player_name(bus_name: &str) -> String {
        let short = bus_name.trim_start_matches(PREFIX).split('.').next().unwrap_or_default();
        let mut c = short.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
    }

    #[cfg(test)]
    #[test]
    fn names_players() {
        assert_eq!(player_name("org.mpris.MediaPlayer2.spotify"), "Spotify");
        assert_eq!(player_name("org.mpris.MediaPlayer2.firefox.instance_1_23"), "Firefox");
        assert_eq!(text(Some(&OwnedValue::from(zbus::zvariant::Str::from("Song")))), "Song");
        assert_eq!(text(None), "");
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::DataReader;

    /// Windows hands out artwork as a stream, not a URL. `art_url` gets this prefix plus the
    /// session's app id and the track, so a new track still counts as new artwork, and
    /// `fetch_art` reads the thumbnail of that app's session.
    pub const THUMBNAIL: &str = "gsmtc:";

    fn sessions() -> windows::core::Result<Vec<Session>> {
        let manager = Manager::RequestAsync()?.join()?;
        let all = manager.GetSessions()?;
        let mut out: Vec<Session> = (0..all.Size()?).filter_map(|i| all.GetAt(i).ok()).collect();
        // Spotify first, then the session Windows considers current, then the rest.
        let current = manager.GetCurrentSession().ok().and_then(|s| s.SourceAppUserModelId().ok());
        out.sort_by_key(|s| {
            let id = s.SourceAppUserModelId().map(|h| h.to_string_lossy().to_lowercase()).unwrap_or_default();
            (!id.contains("spotify"), current.as_ref().map(|c| c.to_string_lossy().to_lowercase()) != Some(id))
        });
        Ok(out)
    }

    /// A readable name for an app user model id ("Spotify.exe", "SpotifyAB.SpotifyMusic_…!Spotify",
    /// "MSEdge", "308046B0AF4A39CB" for Firefox…).
    fn player_name(aumid: &str) -> String {
        let l = aumid.to_lowercase();
        let known = [
            ("spotify", "Spotify"),
            ("chrome", "Chrome"),
            ("msedge", "Edge"),
            ("firefox", "Firefox"),
            ("308046b0af4a39cb", "Firefox"),
            ("brave", "Brave"),
            ("opera", "Opera"),
            ("zunemusic", "Media Player"),
            ("vlc", "VLC"),
            ("itunes", "iTunes"),
            ("applemusic", "Apple Music"),
            ("tidal", "TIDAL"),
            ("deezer", "Deezer"),
        ];
        if let Some((_, name)) = known.iter().find(|(k, _)| l.contains(k)) {
            return name.to_string();
        }
        // "Vendor.App_hash!App" → "App"; "app.exe" → "app".
        let tail = aumid.rsplit(['!', '\\']).next().unwrap_or(aumid);
        tail.trim_end_matches(".exe").to_string()
    }

    fn track(s: &Session) -> windows::core::Result<Option<ExternalTrack>> {
        let status = s.GetPlaybackInfo()?.PlaybackStatus()?;
        if status == Status::Closed || status == Status::Stopped {
            return Ok(None);
        }
        let p = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = p.Title()?.to_string_lossy();
        if title.is_empty() {
            return Ok(None);
        }
        let aumid = s.SourceAppUserModelId()?.to_string_lossy();
        let (artist, album) = (p.Artist()?.to_string_lossy(), p.AlbumTitle()?.to_string_lossy());
        let art_url = p.Thumbnail().is_ok().then(|| format!("{THUMBNAIL}{aumid}\n{title}\n{artist}\n{album}"));
        Ok(Some(ExternalTrack { player: player_name(&aumid), title, artist, album, art_url }))
    }

    pub fn query() -> Option<ExternalTrack> {
        let sessions = sessions().ok()?;
        // Prefer one that is playing; fall back to a paused one.
        let tracks: Vec<(bool, ExternalTrack)> = sessions
            .iter()
            .filter_map(|s| {
                let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing);
                track(s).ok().flatten().map(|t| (playing, t))
            })
            .collect();
        let i = tracks.iter().position(|(playing, _)| *playing).unwrap_or(0);
        tracks.into_iter().nth(i).map(|(_, t)| t)
    }

    /// The current thumbnail of the session whose app id starts `key` (see `THUMBNAIL`).
    pub fn thumbnail(key: &str) -> Option<Vec<u8>> {
        let aumid = key.split('\n').next()?;
        let session = sessions().ok()?.into_iter().find(|s| s.SourceAppUserModelId().is_ok_and(|id| id == aumid))?;
        let read = || -> windows::core::Result<Vec<u8>> {
            let stream = session.TryGetMediaPropertiesAsync()?.join()?.Thumbnail()?.OpenReadAsync()?.join()?;
            let size = stream.Size()?.min(10_000_000) as u32;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            let got = reader.LoadAsync(size)?.join()?;
            let mut bytes = vec![0; got as usize];
            reader.ReadBytes(&mut bytes)?;
            Ok(bytes)
        };
        read().ok().filter(|b| !b.is_empty())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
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
