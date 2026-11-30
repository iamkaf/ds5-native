//! Authored waveform assets.

use std::sync::Arc;

use super::{Frame, RenderContext, Source, Status};

/// An authored stereo haptic waveform at a known sample rate.
///
/// Clips are immutable and cheap to clone (the samples are shared), so load them once and play
/// them as often as needed. Playback resamples to the transport's rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    frames: Arc<[Frame]>,
    rate: u32,
}

/// A WAV file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipError(&'static str);

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid WAV: {}", self.0)
    }
}

impl std::error::Error for ClipError {}

impl Clip {
    /// Wraps stereo frames sampled at `rate` Hz.
    pub fn from_frames(frames: impl Into<Arc<[Frame]>>, rate: u32) -> Clip {
        Clip { frames: frames.into(), rate: rate.max(1) }
    }

    /// Wraps mono samples, played on both grips.
    pub fn from_mono(samples: &[f32], rate: u32) -> Clip {
        Clip::from_frames(samples.iter().map(|&s| [s, s]).collect::<Vec<_>>(), rate)
    }

    /// Decodes a RIFF/WAVE file: PCM 8, 16, 24 or 32-bit, or 32-bit float.
    ///
    /// Mono files play on both grips and stereo files map left/right to the grips. Four-channel
    /// files use channels 3 and 4, the actuator channels of the DualSense's USB audio layout,
    /// so a file authored for a wired controller plays unchanged.
    pub fn from_wav(bytes: &[u8]) -> Result<Clip, ClipError> {
        let err = ClipError;
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(err("not a RIFF/WAVE file"));
        }
        let mut pos = 12;
        let mut fmt = None;
        let mut data = None;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let end = (pos + 8).checked_add(len).ok_or(err("truncated chunk"))?;
            let body = bytes.get(pos + 8..end).ok_or(err("truncated chunk"))?;
            match id {
                b"fmt " => fmt = Some(body),
                b"data" => data = Some(body),
                _ => {}
            }
            pos = end + (len & 1);
        }
        let fmt = fmt.ok_or(err("missing fmt chunk"))?;
        let data = data.ok_or(err("missing data chunk"))?;
        if fmt.len() < 16 {
            return Err(err("short fmt chunk"));
        }
        let mut format = u16::from_le_bytes([fmt[0], fmt[1]]);
        let channels = u16::from_le_bytes([fmt[2], fmt[3]]) as usize;
        let rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
        let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
        if format == 0xFFFE && fmt.len() >= 26 {
            // WAVE_FORMAT_EXTENSIBLE: the sub-format GUID starts with the real format tag.
            format = u16::from_le_bytes([fmt[24], fmt[25]]);
        }
        if channels == 0 || rate == 0 {
            return Err(err("zero channels or rate"));
        }
        if !matches!((format, bits), (1, 8) | (1, 16) | (1, 24) | (1, 32) | (3, 32)) {
            return Err(err("unsupported sample format"));
        }
        let bytes_per = (bits as usize).div_ceil(8);
        let sample = |b: &[u8]| -> Option<f32> {
            Some(match (format, bits) {
                (1, 8) => (b[0] as f32 - 128.0) / 128.0,
                (1, 16) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
                (1, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                (1, 32) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
                (3, 32) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                _ => return None,
            })
        };
        let stride = bytes_per * channels;
        let (lc, rc) = match channels {
            1 => (0, 0),
            4 => (2, 3),
            _ => (0, 1),
        };
        let mut frames = Vec::with_capacity(data.len() / stride.max(1));
        for f in data.chunks_exact(stride) {
            let l = sample(&f[lc * bytes_per..]).ok_or(err("unsupported sample format"))?;
            let r = sample(&f[rc * bytes_per..]).ok_or(err("unsupported sample format"))?;
            frames.push([l, r]);
        }
        Ok(Clip::from_frames(frames, rate))
    }

    /// Sample rate in Hz.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The frames.
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// Length in seconds.
    pub fn duration(&self) -> f32 {
        self.frames.len() as f32 / self.rate as f32
    }

    /// A source that plays the clip once.
    pub fn play(&self) -> ClipPlayer {
        ClipPlayer { clip: self.clone(), pos: 0.0, speed: 1.0, looping: false }
    }

    /// A source that loops the clip until stopped.
    pub fn looped(&self) -> ClipPlayer {
        ClipPlayer { looping: true, ..self.play() }
    }
}

/// Plays a [`Clip`], resampling linearly.
#[derive(Clone, Debug)]
pub struct ClipPlayer {
    clip: Clip,
    pos: f64,
    speed: f32,
    looping: bool,
}

impl ClipPlayer {
    /// Playback speed: `2.0` plays twice as fast and an octave higher.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed.max(0.0);
        self
    }
}

impl Source for ClipPlayer {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let frames = &self.clip.frames;
        let len = frames.len();
        if len == 0 {
            out.fill([0.0; 2]);
            return Status::Finished(0);
        }
        let step = self.clip.rate as f64 / ctx.rate as f64 * self.speed as f64;
        for (i, o) in out.iter_mut().enumerate() {
            if self.pos >= len as f64 {
                if self.looping {
                    self.pos %= len as f64;
                } else {
                    out[i..].fill([0.0; 2]);
                    return Status::Finished(i);
                }
            }
            let idx = self.pos as usize;
            let frac = (self.pos - idx as f64) as f32;
            let a = frames[idx];
            let b = if idx + 1 < len {
                frames[idx + 1]
            } else if self.looping {
                frames[0]
            } else {
                [0.0; 2]
            };
            *o = [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac];
            self.pos += step;
        }
        Status::Playing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::haptics::render_offline;

    fn wav(format: u16, channels: u16, bits: u16, rate: u32, data: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&format.to_le_bytes());
        v.extend_from_slice(&channels.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        let block = channels * bits / 8;
        v.extend_from_slice(&(rate * block as u32).to_le_bytes());
        v.extend_from_slice(&block.to_le_bytes());
        v.extend_from_slice(&bits.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(data);
        v
    }

    #[test]
    fn decodes_16_bit_stereo() {
        let data: Vec<u8> =
            [16384i16, -16384, 0, 32767].iter().flat_map(|s| s.to_le_bytes()).collect();
        let c = Clip::from_wav(&wav(1, 2, 16, 3000, &data)).unwrap();
        assert_eq!(c.rate(), 3000);
        assert_eq!(c.frames().len(), 2);
        assert_eq!(c.frames()[0], [0.5, -0.5]);
    }

    #[test]
    fn decodes_four_channel_actuators_and_float() {
        let data: Vec<u8> = [0.1f32, 0.2, 0.3, 0.4].iter().flat_map(|s| s.to_le_bytes()).collect();
        let c = Clip::from_wav(&wav(3, 4, 32, 48000, &data)).unwrap();
        assert_eq!(c.frames(), &[[0.3, 0.4]]);
        let mono = Clip::from_wav(&wav(1, 1, 8, 8000, &[255, 0])).unwrap();
        assert!((mono.frames()[0][0] - 0.9921875).abs() < 1e-6);
        assert_eq!(mono.frames()[1], [-1.0, -1.0]);
    }

    #[test]
    fn rejects_bad_files() {
        assert!(Clip::from_wav(b"nope").is_err());
        assert!(Clip::from_wav(&wav(2, 1, 16, 8000, &[0, 0])).is_err());
        assert!(Clip::from_wav(&wav(1, 1, 0, 8000, &[0, 0])).is_err());
    }

    #[test]
    fn resamples_and_loops() {
        let clip = Clip::from_mono(&[0.0, 1.0], 1000);
        let out = render_offline(clip.play(), 2000, 1.0);
        assert_eq!(out.len(), 4);
        assert!((out[1][0] - 0.5).abs() < 1e-6);
        let out = render_offline(clip.looped(), 1000, 0.01);
        assert_eq!(out.len(), 10);
        assert_eq!(out[3], [1.0, 1.0]);
        assert!((clip.duration() - 0.002).abs() < 1e-6);
    }
}
