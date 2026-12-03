//! Opening media files and pulling decoded PCM out of them.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};

/// File extensions the player will pick up when scanning folders or filtering dialogs.
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "mp2", "mp1", "m4a", "m4b", "mp4", "m4v", "mov", "aac", "alac", "wav", "wave", "aif",
    "aiff", "aifc", "flac", "ogg", "oga", "mka", "mkv", "webm", "caf",
];

pub fn is_supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Opens a file and probes its container format.
pub fn probe(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let file = File::open(path).map_err(|e| format!("cannot open file: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("unsupported format: {e}"))
}

/// A decodable audio stream: the demuxer plus the decoder for its default audio track.
pub struct Source {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    /// Discard decoded audio before this timestamp (set after an accurate seek).
    skip_until: Option<Timestamp>,
    pub sample_rate: u32,
    pub channels: usize,
    pub duration: Option<f64>,
    pub codec: String,
}

/// One packet's worth of decoded, interleaved f32 audio.
pub struct Chunk {
    pub rate: u32,
    pub channels: usize,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, String> {
        let format = probe(path)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| "no audio track found".to_string())?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| "missing audio codec parameters".to_string())?
            .clone();
        let track_id = track.id;
        let time_base = track.time_base;
        let sample_rate = params.sample_rate.unwrap_or(44_100);
        let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(2).max(1);

        let duration = match (time_base, track.duration) {
            (Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64()),
            _ => None,
        }
        .or_else(|| track.num_frames.map(|n| n as f64 / sample_rate as f64));

        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| format!("unsupported codec: {e}"))?;
        let codec = decoder.codec_info().short_name.to_uppercase();

        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            skip_until: None,
            sample_rate,
            channels,
            duration,
            codec,
        })
    }

    /// Seeks to `secs`. Subsequent decoding resumes exactly at that point.
    pub fn seek(&mut self, secs: f64) -> Result<(), String> {
        let time = Time::try_from_secs_f64(secs.max(0.0)).unwrap_or_default();
        let seeked = self
            .format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|e| format!("seek failed: {e}"))?;
        self.decoder.reset();
        self.skip_until = Some(seeked.required_ts);
        Ok(())
    }

    /// Decodes the next packet into `out` (interleaved f32). Returns `Ok(None)` at end of stream.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<Option<Chunk>, String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(None),
                Err(SymError::ResetRequired) => return Ok(None),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None);
                }
                Err(e) => return Err(format!("read error: {e}")),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let pts = packet.pts;
            let buf = match self.decoder.decode(&packet) {
                Ok(b) => b,
                // Corrupt packets are skipped rather than ending playback.
                Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => continue,
                Err(e) => return Err(format!("decode error: {e}")),
            };
            if buf.frames() == 0 {
                continue;
            }
            let rate = buf.spec().rate();
            let channels = buf.spec().channels().count().max(1);
            buf.copy_to_vec_interleaved(out);

            // Trim audio preceding the target of an accurate seek.
            if let Some(target) = self.skip_until {
                let frames = out.len() / channels;
                let behind = target.get() - pts.get();
                if behind <= 0 {
                    self.skip_until = None;
                } else {
                    let secs = match self.time_base {
                        Some(tb) => {
                            behind as f64 * tb.numer.get() as f64 / tb.denom.get() as f64
                        }
                        None => behind as f64 / rate as f64,
                    };
                    let skip = (secs * rate as f64).round() as usize;
                    if skip >= frames {
                        out.clear();
                        continue;
                    }
                    out.drain(..skip * channels);
                    self.skip_until = None;
                }
            }
            return Ok(Some(Chunk { rate, channels }));
        }
    }
}
