//! The USB audio interface's playback stream, and 3 kHz haptics played into it.
//!
//! Over USB the controller is also a sound card: 48 kHz, four channels of signed 16-bit PCM,
//! eight bytes a frame. Channels 1-2 feed the speaker and the headphone jack, 3-4 the left and
//! right grips' actuators.
//!
//! A host that has haptics as Bluetooth carries them, 3 kHz stereo frames (a game's waveform,
//! or a [`Mixer`](crate::haptics::Mixer) rendered at
//! [`HAPTICS_RATE`]), plays them over USB through
//! [`Upsampler`], at whatever rate the device was opened at, with the session's haptics mode
//! set to [`External`](crate::session::SessionHaptics::External) so that it sends no rumble
//! for them.

use super::bt_audio::HAPTICS_RATE;

/// The device's own rate, in frames per second.
pub const RATE: u32 = 48_000;
/// Channels in a frame.
pub const CHANNELS: usize = 4;
/// The left actuator's channel, counted from 0; the right actuator's is the next.
pub const HAPTICS_CHANNEL: usize = 2;
/// Bytes in a frame.
pub const FRAME_SIZE: usize = CHANNELS * 2;

/// 3 kHz haptics frames as frames of an audio device's rate, by straight lines between them.
///
/// Each input frame is reached one input frame late (a third of a millisecond), so a stream
/// fed block by block is continuous across blocks. The arithmetic is whole numbers only, and
/// the same as the freestanding C layer's `ds5p_upsample`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upsampler {
    rate: u32,
    phase: u32,
    last: [i16; 2],
}

impl Upsampler {
    /// The highest device rate it takes.
    pub const MAX_RATE: u32 = 131_071;

    /// An upsampler to a device of `rate` frames per second, starting from silence. Rates
    /// above [`MAX_RATE`](Self::MAX_RATE) are taken as it.
    pub fn new(rate: u32) -> Upsampler {
        Upsampler { rate: rate.min(Self::MAX_RATE), phase: 0, last: [0; 2] }
    }

    /// The device's rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Plays `frames` (3 kHz, the left actuator then the right), handing each frame at the
    /// device's rate to `out` as its four channels: silence on the speaker's, the actuators
    /// on [`HAPTICS_CHANNEL`] and the next. About `rate / 3000` frames come out for each one in.
    pub fn push(&mut self, frames: &[[i16; 2]], mut out: impl FnMut([i16; CHANNELS])) {
        for f in frames {
            while self.phase < self.rate {
                // The fraction of the way from the last frame to this one, in 15 bits.
                let t = ((self.phase << 15) / self.rate) as i32;
                let mut o = [0i16; CHANNELS];
                for c in 0..2 {
                    let a = self.last[c] as i32;
                    o[HAPTICS_CHANNEL + c] = (a + (f[c] as i32 - a) * t / 32768) as i16;
                }
                out(o);
                self.phase += HAPTICS_RATE;
            }
            self.phase -= self.rate;
            self.last = *f;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rate: u32, frames: &[[i16; 2]]) -> Vec<[i16; 4]> {
        let mut u = Upsampler::new(rate);
        let mut v = Vec::new();
        u.push(frames, |f| v.push(f));
        v
    }

    #[test]
    fn sixteen_frames_each_at_48k_on_the_actuators() {
        let v = run(RATE, &[[16000, -16000], [0, 0]]);
        assert_eq!(v.len(), 32);
        // The first frame is reached by a line from silence, the second from the first.
        assert_eq!(v[0], [0, 0, 0, 0]);
        assert_eq!(v[8], [0, 0, 8000, -8000]);
        assert_eq!(v[16], [0, 0, 16000, -16000]);
        assert_eq!(v[24], [0, 0, 8000, -8000]);
        assert!(v.iter().all(|f| f[0] == 0 && f[1] == 0));
    }

    #[test]
    fn any_rate_keeps_time() {
        for rate in [44_100, 8_000, 96_000, 3_000, 1_000] {
            let mut u = Upsampler::new(rate);
            let mut n = 0u64;
            for _ in 0..3000 {
                u.push(&[[0, 0]; 1], |_| n += 1);
            }
            // One second in, one second's frames out, within one.
            assert!(n.abs_diff(rate as u64) <= 1, "{rate}: {n}");
        }
    }

    #[test]
    fn block_by_block_is_all_at_once() {
        let frames: Vec<[i16; 2]> =
            (0..100).map(|i| [(i * 300) as i16, (-i * 211) as i16]).collect();
        let whole = run(44_100, &frames);
        let mut u = Upsampler::new(44_100);
        let mut parts = Vec::new();
        for c in frames.chunks(7) {
            u.push(c, |f| parts.push(f));
        }
        assert_eq!(whole, parts);
    }
}
