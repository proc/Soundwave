<p align="center">
  <img src="assets/icon.svg" alt="Soundwave logo" width="160" height="160">
</p>

<h1 align="center">Soundwave</h1>

<p align="center">A fast, modern, native desktop audio player written in Rust.</p>

## Features

- **Formats:** MP3, AAC/M4A/M4B, MP4/M4V/MOV (audio track), WAV, FLAC, ALAC, Ogg Vorbis, AIFF, CAF, MKV/MKA/WebM (FLAC/Vorbis/PCM), MP1/MP2, ADPCM — decoded with pure-Rust [symphonia].
- **Gapless playback** — the next track is decoded and appended to the output buffer before the current one ends, so albums play without gaps.
- **High-quality output** — a 32-bit float pipeline; a sinc resampler (with delay compensation) when file and device sample rates differ; ITU downmixing to stereo.
- **10-band graphic equalizer** with preamp and presets (Bass Boost, Vocal, Rock, Electronic, …).
- **Visualizer** — a 4096-point FFT spectrum analyzer (72 log-spaced bands, falling peak caps, reflection) feeding fourteen modes:
  - *Graphs:* Spectrum, Mirror, Halo, Spectrogram, Ridgeline, Oscilloscope, Attractor, Spectrum + Scope.
  - *Scenes:* Nebula, Galaxy, Hyperspace, Fireworks, Aurora, Synthwave.
- **Full screen** (F or F11): blurred artwork fills the screen behind large titles; the visualizer runs along the bottom or fills the screen. Click to play/pause, Esc or double-click to leave.
- **Listen mode** (I): the visualizers run on whatever the computer is playing — Spotify, a browser, a game — while Soundwave's own playback pauses. The title and artwork are shown too. See [System audio](#system-audio).
- **Waveform seek bar:** the whole track's waveform is drawn in the seek bar; click, drag or hover to seek.
- **Playlist:** sortable, searchable and virtualized — smooth with tens of thousands of tracks. Tags read in the background, multi-select (⌘/Ctrl, Shift), right-click menu with Play, Play Next, Show in Finder and Remove.
- **Album art** from embedded tags, or `cover.jpg` / `folder.png` next to the file.
- Shuffle, repeat all/one, and drag-and-drop of files *and folders* (scanned recursively in natural order).
- Output device selection, click-free pause and volume fades, a perceptual volume curve, and **session restore** on launch (playlist, position, volume, EQ, settings).
- **File → File Types…** shows which app opens each format and makes Soundwave the default for the ones you pick. See [File associations](#file-associations).

## Build & run

You need a recent Rust toolchain (edition 2024, Rust 1.85 or newer).

```bash
cargo run --release
```

Files or folders passed on the command line are added and played:

```bash
cargo run --release -- ~/Music/Album "some song.m4a"
```

On Linux, install the ALSA development headers first (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora).

Only one Soundwave runs at a time: launching it again hands the files to the window that is already open (and brings it to the front if there are none). On macOS, Finder already does this.

## Keyboard shortcuts

| Key | Action |
|---|---|
| Space | Play / pause |
| ← / → | Seek ±5 s (Shift: ±30 s) |
| ⌘← / ⌘→ or P / N | Previous / next track |
| ↑ / ↓ | Volume |
| M | Mute |
| S / R | Shuffle / cycle repeat mode |
| V / Shift+V | Next / previous visualizer mode |
| F or F11 | Full screen (Esc to leave) |
| I | Visualize system audio (Spotify, browser…) |
| L | Scroll to playing track |
| Enter / Delete | Play / remove selected |
| ⌘A, ⌘F | Select all, search |
| ⌘O, ⌘⇧O | Add files, add folder |
| ⌘E | Equalizer |
| ⌘P | Show / hide playlist |

(Use Ctrl instead of ⌘ on Windows and Linux.)

## System audio

Press I (or 🎧 in the transport bar, or View → Visualize System Audio) and the visualizers run on the system's output while Soundwave's own playback pauses. Title and artwork come from Spotify and Apple Music on macOS, the Windows media controls, and MPRIS on Linux (Spotify is preferred when several players are active). Works in full screen.

- **macOS 14.6 or later.** First launch asks for permission to record system audio, and to let Soundwave ask Spotify what is playing.
- **Windows:** WASAPI loopback on the default output.
- **Linux:** PulseAudio or PipeWire (with `pipewire-pulse`); records the default output's monitor.

## Architecture

```
┌──────────── UI thread (egui) ────────────┐     commands      ┌──── decoder thread ────┐
│ playlist view · transport · visualizer   │ ────────────────▶ │ symphonia decode       │
│ position = f(frames consumed, segments)  │ ◀──────────────── │ → channel map          │
└───────────────▲──────────────────────────┘  segment events   │ → sinc resample        │
                │ viz tap (SPSC ring)                          │ → 10-band EQ           │
┌───────────────┴──────────────────────────┐   PCM (SPSC ring) │                        │
│ cpal real-time callback                  │ ◀──────────────── └────────────────────────┘
│ volume/pause ramps · flush handshake     │
└──────────────────────────────────────────┘
```

- **The real-time callback never locks or allocates.** It pulls samples from a lock-free `rtrb` ring buffer (about 350 ms) and applies volume and pause as smooth gain ramps.
- **Seeking flushes without glitches.** The decoder bumps an atomic epoch; the callback discards what is buffered and acknowledges, so the new position is audible within a few milliseconds.
- **The playhead is sample-accurate.** The decoder reports *segments* ("track X at time T starts at output frame F"); the UI turns the callback's consumed-frame counter into a position, so the time display and track changes match what you hear, gapless transitions included.
- **The decoder reads the shared `Playlist` directly** to pick the next track, so gapless advance and shuffle/repeat keep working with the window minimized.
- Tag scanning, folder walking, waveform generation and artwork decoding run on background threads.

## Packaging for distribution

| Platform | Output | How |
|---|---|---|
| macOS (Apple Silicon + Intel) | `dist/Soundwave-<ver>-macos-universal.dmg` | `./packaging/macos/package.sh` |
| Windows x64 | `Soundwave-<ver>-windows-x64.zip` (icon embedded in the `.exe`) | CI, or `cargo build --release` on Windows |
| Linux x86_64 | `.deb` and `.tar.gz` (with a `.desktop` entry and icon) | CI, or `cargo deb` on Linux |

Each package comes with a `.sha256` checksum.

**Automated releases:** `.github/workflows/release.yml` builds all three platforms. To publish a GitHub Release with the packages attached, either push a tag matching the version in `Cargo.toml` (`git tag v0.6.0 && git push origin v0.6.0`), or run **Actions → Release → Run workflow** with **Publish a GitHub Release** ticked (it tags the commit for you). Without the box ticked it is a test build: packages are kept as artifacts and nothing is published. The run stops if that version was already released, so bump `version` in `Cargo.toml` first.

**macOS signing:** without credentials the app is only *ad-hoc* signed — it runs on the Mac that built it, but other Macs need right-click → Open to get past Gatekeeper. To ship a signed and notarized DMG:

```bash
xcrun notarytool store-credentials soundwave-notary   # one time
SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
NOTARY_PROFILE=soundwave-notary \
BUNDLE_ID=com.yourdomain.soundwave \
./packaging/macos/package.sh
```

In CI, set the secrets listed at the top of the workflow file. Use a reverse-DNS name for a domain you control; the default `dev.soundwave.player` is a placeholder. The macOS app registers as an *alternate* handler for audio files: it appears in Finder's **Open With** menu, never takes over as the default player, and files opened that way (or dropped on the Dock icon) start playing immediately.

## File associations

**File → File Types…** lists every format Soundwave can open and the app that currently opens it. Tick the ones you want and press **Make Soundwave the Default**. Audio formats are ticked by default; video containers (MP4, MOV, MKV…) are not, since Soundwave plays only their audio.

- **macOS:** takes effect immediately, but only from a normal install — macOS ignores apps run straight from the DMG or a quarantined download (the window tells you to move the app).
- **Windows:** apps can't make themselves the default on Windows 8 and later; Soundwave registers as a handler for the current user (no admin needed) and opens Settings → Default apps to confirm.
- **Linux:** uses `xdg-mime` (from `xdg-utils`); running from the tarball first installs a `.desktop` entry and icon in `~/.local/share`.

## Icon

`soundwave-logo.svg` is the source artwork. `assets/icon.svg` is the logo cropped to the icon square, and `assets/icon.png` (512×512) is rendered from it and embedded as the window, Dock and taskbar icon (also shown in Help → About). After changing the logo, regenerate the PNG:

```bash
rsvg-convert -w 512 -h 512 assets/icon.svg -o assets/icon.png
```

## Development

```bash
cargo test                                         # unit tests (DSP, playlist logic, sorting)
cargo run --release --example decode_check -- *.mp3 *.m4a   # decode files headlessly
cargo run --release --example assoc_check                   # which app opens each file type
cargo run --release --example single_instance -- /tmp/si &   # Windows/Linux: single-instance listener…
cargo run --release --example single_instance -- /tmp/si a.mp3  # …and a second launch forwarding to it
```

`decode_check` runs files through the full pipeline (decode → channel map → resample to 48 kHz → EQ) with no audio device, printing codec, duration, peak level and tags.

**Not supported:** Opus, WMA, APE and HE-AAC (SBR/PS) are not decoded by symphonia yet. Files that fail to open are marked red in the playlist and skipped.

## License

Soundwave is released under the [MIT License](LICENSE).

[symphonia]: https://github.com/pdeljanov/Symphonia
