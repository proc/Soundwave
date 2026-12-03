<p align="center">
  <img src="assets/icon.svg" alt="Soundwave logo" width="160" height="160">
</p>

<h1 align="center">Soundwave</h1>

<p align="center">A fast, modern, native desktop audio player written in Rust.</p>

- **Formats:** MP3, AAC/M4A/M4B, MP4/M4V/MOV (audio track), WAV, FLAC, ALAC, Ogg Vorbis, AIFF, CAF, MKV/MKA/WebM (FLAC/Vorbis/PCM), MP1/MP2, ADPCM — decoded with pure-Rust [symphonia].
- **Gapless playback:** the next track is decoded and appended to the output buffer before the current one ends, so albums play without gaps.
- **High-quality output:** a 32-bit float pipeline. When the file and device sample rates differ, a sinc resampler converts between them, with delay compensation so samples stay aligned. Surround audio is downmixed to stereo using ITU coefficients.
- **10-band graphic equalizer** with preamp and presets (Bass Boost, Vocal, Rock, Electronic, …).
- **Visualizer:** a 4096-point FFT spectrum analyzer (72 log-spaced bands with falling peak caps and a reflection) feeding fourteen modes:
  - *Graphs:* Spectrum, Mirror (bass in the middle, bars growing both ways), Halo (a ring of bars that pulses on kicks), Spectrogram (scrolling heat map), Ridgeline (recent spectra stacked into receding ridges), Oscilloscope, Attractor (a slowly turning phase portrait of the waveform) and Spectrum + Scope.
  - *Scenes:* Nebula (particles streaming out of the center, bursting on kicks), Galaxy (a spiral of stars and dust, bass in the core and treble at the rim, spinning faster with the music), Hyperspace (a tunnel of rings rushing at you, each ring a snapshot of the spectrum), Fireworks (kicks launch rockets that burst into falling sparks), Aurora (curtains of light over a mountain ridge) and Synthwave (a striped sunset over a neon wireframe landscape made from the spectrum history).
- **Full screen:** press F (or F11, ⛶ in the transport bar, or double-click the visualizer). The album artwork, blurred, fills the screen behind large artwork and titles, and the visualizer runs along the bottom or fills the screen (Halo puts the artwork inside its ring). Controls appear when you move the mouse; click to play/pause, Esc or double-click to leave.
- **Visualize system audio (listen mode):** press I (or 🎧 in the transport bar, or View → Visualize System Audio) and the visualizers run on whatever the computer is playing, such as Spotify, a browser or a game, while Soundwave's own playback pauses. The song title and artwork are shown too, for Spotify and Apple Music on macOS, for any app that shows up in the Windows media controls (Spotify, browsers, Media Player…), and for any MPRIS player on Linux (Spotify, browsers, VLC…); Spotify is preferred when several are playing. Works in full screen. Requirements:
  - **macOS 14.6 or later.** The first time, macOS asks for permission to record system audio, and to let Soundwave ask Spotify what is playing.
  - **Windows:** WASAPI loopback on the default output.
  - **Linux:** PulseAudio or PipeWire (with `pipewire-pulse`); records the default output's monitor.
- **Waveform seek bar:** the whole track's waveform is drawn in the seek bar; click or drag to seek, and hover to see a timestamp.
- **Playlist:** sortable, searchable and virtualized, so it stays smooth with tens of thousands of tracks. Tags (title, artist, album, duration) are read in the background, multi-select works with ⌘/Ctrl and Shift, and the right-click menu has Play, Play Next, Show in Finder and Remove.
- **Album art** from embedded tags, or `cover.jpg` / `folder.png` next to the file.
- Shuffle, repeat all/one, and drag-and-drop of files *and folders* (folders are scanned recursively in natural order).
- Output device selection, click-free pause and volume fades, and a perceptual volume curve.
- Your **session is restored** on launch: playlist, position, volume, EQ and settings.
- **File associations:** **File → File Types…** shows which app opens each audio format, and makes Soundwave the default for the ones you pick.

## Build & run

You need a recent Rust toolchain (edition 2024, Rust 1.85 or newer).

```bash
cargo run --release
```

Files or folders passed on the command line are added and played:

```bash
cargo run --release -- ~/Music/Album "some song.m4a"
```

Only one Soundwave runs at a time. On Windows and Linux, launching it again (for example by double-clicking an audio file) hands the files to the window that is already open, which adds and plays them; launching it with no files brings that window to the front. On macOS, Finder already sends opened files to the running app.

On Linux, install the ALSA development headers first (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora).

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
- **Seeking flushes without glitches.** The decoder bumps an atomic epoch. The callback discards whatever is buffered and acknowledges, so after a seek you hear the new position within a few milliseconds.
- **The playhead is sample-accurate.** The decoder reports *segments* ("track X at time T starts at output frame F"). The UI turns the callback's consumed-frame counter into a position, so the time display and track changes match what you hear, gapless transitions included.
- **The decoder reads the shared `Playlist` directly** to pick the next track. Gapless advance and shuffle/repeat therefore keep working even when the window is minimized.
- Tag scanning, folder walking, waveform generation and artwork decoding run on background threads.

## Packaging for distribution

| Platform | Output | How |
|---|---|---|
| macOS (Apple Silicon + Intel) | `dist/Soundwave-<ver>-macos-universal.dmg` | `./packaging/macos/package.sh` |
| Windows x64 | `Soundwave-<ver>-windows-x64.zip` (icon embedded in the `.exe`) | CI, or `cargo build --release` on Windows |
| Linux x86_64 | `.deb` and `.tar.gz` (with a `.desktop` entry and icon) | CI, or `cargo deb` on Linux |

Each package comes with a `.sha256` checksum.

**Automated releases:** `.github/workflows/release.yml` builds all three platforms. There are two ways to publish a GitHub Release with the packages attached:

- Push a tag that matches the version in `Cargo.toml`, such as `git tag v0.1.0 && git push origin v0.1.0`.
- Or go to **Actions → Release → Run workflow** and tick **Publish a GitHub Release**. This tags the commit as `v<version>` for you.

If you run it without ticking the box, it is a test build: the packages are kept as workflow artifacts and nothing is published. Either way, the run stops if that version has already been released, so bump `version` in `Cargo.toml` before each new release.

**macOS signing:** without credentials the app is only *ad-hoc* signed. It runs fine on the Mac that built it, but on other Macs Gatekeeper blocks the first launch until the user right-clicks the app and chooses Open. To ship a properly signed and notarized DMG, use an Apple Developer ID:

```bash
xcrun notarytool store-credentials soundwave-notary   # one time
SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
NOTARY_PROFILE=soundwave-notary \
BUNDLE_ID=com.yourdomain.soundwave \
./packaging/macos/package.sh
```

In CI, set the secrets listed at the top of the workflow file. Set `BUNDLE_ID` to a reverse-DNS name for a domain you control before you publish. The default, `dev.soundwave.player`, is only a placeholder.

The macOS app registers as an *alternate* handler for audio files. It appears in Finder's **Open With** menu but never takes over as the default player, and files opened that way (or dropped on the Dock icon) start playing immediately.

## File associations

**File → File Types…** lists every format Soundwave can open and the app that currently opens it. Tick the ones you want and press **Make Soundwave the Default**. Audio formats are ticked by default. Video containers (MP4, MOV, MKV…) are not, since Soundwave plays only their audio.

- **macOS:** the change takes effect immediately. It only works when Soundwave runs from the Applications folder (or another normal folder). macOS ignores apps opened straight from the DMG or from a quarantined download, and the window tells you to move the app.
- **Windows:** apps can't make themselves the default on Windows 8 and later. Soundwave registers itself as a handler for your user account (no admin rights needed), then opens Settings → Default apps, where you confirm the choice.
- **Linux:** uses `xdg-mime` (from `xdg-utils`). If you run Soundwave from the tarball, it first installs a `.desktop` entry and icon in `~/.local/share`.

## Icon

`soundwave-logo.svg` is the source artwork. `assets/icon.svg` is that logo cropped to the icon square with transparent corners, and `assets/icon.png` (512×512) is rendered from it and embedded in the binary as the window, Dock and taskbar icon (it is also shown in Help → About). After changing the logo, regenerate the PNG:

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

`decode_check` runs files through the full pipeline (decode → channel map → resample to 48 kHz → EQ) with no audio device, and prints codec, duration, peak level and tags. It is handy for checking format support.

### Not supported

Opus, WMA, APE and HE-AAC (SBR/PS) are not decoded by symphonia yet. Files that fail to open are marked in red in the playlist and skipped.

## License

Soundwave is released under the [MIT License](LICENSE).

[symphonia]: https://github.com/pdeljanov/Symphonia
