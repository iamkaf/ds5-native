//! Bluetooth audio reports: HD haptics and speaker audio.
//!
//! Over Bluetooth the controller has no audio device. Haptics and speaker audio travel in
//! vendor output reports `0x32..=0x39`, which share one layout:
//!
//! ```text
//! [0]          report ID
//! [1]          sequence << 4 (shared with output report 0x31)
//! [2..]        sub-packets: header = id | two_blocks << 6 | sized << 7, length, payload
//! ...          zero padding to the report's fixed size
//! [len-4..]    CRC-32 over 0xA2 followed by the report without the CRC
//! ```
//!
//! Sub-packet `0x11` configures the stream, `0x12` carries 32 stereo frames of signed 8-bit
//! haptics PCM at 3 kHz, and `0x13`/`0x16` carry a 200-byte Opus frame for the speaker or the
//! headphone jack.
//!
//! The layout was first published by Sdore's SAxense research (<https://apps.sdore.me/SAxense>).

use super::crc;

/// Haptics sample rate over Bluetooth, in stereo frames per second.
pub const HAPTICS_RATE: u32 = 3000;
/// Stereo frames carried by one haptics sub-packet.
pub const FRAMES_PER_BLOCK: usize = 32;
/// Report ID of the haptics-only report.
pub const HAPTICS_REPORT_ID: u8 = 0x32;
/// Size of report `0x32`, including the report ID and CRC.
pub const HAPTICS_REPORT_SIZE: usize = 142;
/// Report ID of the speaker + haptics report.
pub const SPEAKER_REPORT_ID: u8 = 0x35;
/// Size of report `0x35`.
pub const SPEAKER_REPORT_SIZE: usize = 334;
/// Size of one Opus frame in the speaker stream (160 kbit/s CBR, 10 ms at 48 kHz).
pub const OPUS_FRAME_SIZE: usize = 200;
/// The controller's audio clock. Opus frames of 480 samples play over 10⅔ ms, so speaker
/// audio must be resampled to this rate before encoding at the nominal 48 kHz.
pub const SPEAKER_DAC_RATE: u32 = 45_000;

/// Fixed size of every Bluetooth audio report ID, from the controller's HID descriptor.
pub const fn report_size(id: u8) -> Option<usize> {
    match id {
        0x32..=0x38 => Some(142 + (id - 0x32) as usize * 64),
        0x39 => Some(547),
        _ => None,
    }
}

/// How much audio the controller buffers before playing it.
///
/// This is byte 9 of the `0x11` configuration sub-packet. Larger values tolerate more jitter
/// in the host's send timing at the cost of latency. Onset latencies below were measured with
/// the controller's own accelerometer on a DualSense with firmware 06.30 over Bluetooth on
/// Linux, from the moment the report was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BufferDepth {
    /// `0x10`: about 28 ms onset; no dropouts measured with a steady writer.
    #[default]
    Low,
    /// `0x20`: about 40 ms onset; more tolerance for a busy writer thread.
    Balanced,
    /// `0x40`: 50-75 ms onset.
    Safe,
    /// A raw value. `0x08` gives about 20 ms but drops out occasionally; `0x04` and `0x0C`
    /// produced no vibration at all; `0xFF` gives about 200 ms.
    Raw(u8),
}

impl BufferDepth {
    /// The raw byte.
    pub const fn byte(self) -> u8 {
        match self {
            BufferDepth::Low => 0x10,
            BufferDepth::Balanced => 0x20,
            BufferDepth::Safe => 0x40,
            BufferDepth::Raw(b) => b,
        }
    }
}

/// Converts a sample in `-1.0..=1.0` to signed 8-bit PCM, rounding and saturating.
#[inline]
pub fn quantize(sample: f32) -> i8 {
    let v = (sample * 127.0).round();
    if v.is_nan() { 0 } else { v.clamp(-128.0, 127.0) as i8 }
}

/// Builds report `0x32`: one block of 32 stereo haptics frames.
///
/// `frames` are `[left, right]` pairs already quantized. `seq` is the shared 4-bit output
/// sequence and `counter` the stream's own block counter; both wrap. Setting `mic` asks the
/// controller to stream microphone audio back in input reports.
pub fn haptics_report(
    frames: &[[i8; 2]; FRAMES_PER_BLOCK],
    seq: u8,
    counter: u8,
    depth: BufferDepth,
    mic: bool,
) -> [u8; HAPTICS_REPORT_SIZE] {
    let mut r = [0u8; HAPTICS_REPORT_SIZE];
    r[0] = HAPTICS_REPORT_ID;
    r[1] = (seq & 0x0F) << 4;
    let mask = if mic { 0xFF } else { 0xFE };
    r[2..11].copy_from_slice(&[0x91, 0x07, mask, 0, 0, 0, 0, depth.byte(), counter]);
    r[11] = 0x92;
    r[12] = (FRAMES_PER_BLOCK * 2) as u8;
    for (i, [l, rr]) in frames.iter().enumerate() {
        r[13 + 2 * i] = *l as u8;
        r[14 + 2 * i] = *rr as u8;
    }
    crc::seal(crc::SEED_OUTPUT, &mut r);
    r
}

/// Where speaker audio plays over Bluetooth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SpeakerTarget {
    /// The built-in speaker.
    #[default]
    Speaker,
    /// The 3.5 mm headphone jack.
    Headphones,
}

/// Builds report `0x35`: configuration, one 200-byte Opus frame and one haptics block.
///
/// The controller plays one Opus frame per 10⅔ ms, the same cadence as haptics blocks.
/// Setting `mic` asks the controller to stream microphone audio back in input reports.
pub fn speaker_report(
    opus: &[u8; OPUS_FRAME_SIZE],
    target: SpeakerTarget,
    haptics: &[[i8; 2]; FRAMES_PER_BLOCK],
    seq: u8,
    counter: u8,
    depth: BufferDepth,
    mic: bool,
) -> [u8; SPEAKER_REPORT_SIZE] {
    let mut r = [0u8; SPEAKER_REPORT_SIZE];
    r[0] = SPEAKER_REPORT_ID;
    r[1] = (seq & 0x0F) << 4;
    let mask = if mic { 0xFF } else { 0xFE };
    r[2..11].copy_from_slice(&[0x91, 0x07, mask, 0, 0, 0, 0, depth.byte(), counter]);
    r[11] = match target {
        SpeakerTarget::Speaker => 0x93,
        SpeakerTarget::Headphones => 0x96,
    };
    r[12] = OPUS_FRAME_SIZE as u8;
    r[13..13 + OPUS_FRAME_SIZE].copy_from_slice(opus);
    let h = 13 + OPUS_FRAME_SIZE;
    r[h] = 0x92;
    r[h + 1] = (FRAMES_PER_BLOCK * 2) as u8;
    for (i, [l, rr]) in haptics.iter().enumerate() {
        r[h + 2 + 2 * i] = *l as u8;
        r[h + 3 + 2 * i] = *rr as u8;
    }
    crc::seal(crc::SEED_OUTPUT, &mut r);
    r
}

/// Returns the Opus payload of a microphone input report, if `report` is one.
///
/// While the microphone streams, report `0x31` alternates between gamepad state and
/// microphone audio; bit 1 of byte 1 marks audio. Each audio report carries one Opus frame of
/// 480 mono samples at 48 kHz starting at byte 3. Trailing zero padding and the CRC are left
/// in the returned slice; Opus decoders ignore padding after a complete frame.
pub fn mic_payload(report: &[u8]) -> Option<&[u8]> {
    if report.len() >= 78 && report[0] == 0x31 && report[1] & 0x02 != 0 {
        Some(&report[3..74])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_sizes_match_descriptor() {
        assert_eq!(report_size(0x32), Some(142));
        assert_eq!(report_size(0x33), Some(206));
        assert_eq!(report_size(0x35), Some(334));
        assert_eq!(report_size(0x38), Some(526));
        assert_eq!(report_size(0x39), Some(547));
        assert_eq!(report_size(0x31), None);
    }

    #[test]
    fn silent_block_known_vector() {
        let r = haptics_report(&[[0; 2]; FRAMES_PER_BLOCK], 0, 0, BufferDepth::Raw(0xFF), false);
        assert_eq!(&r[..13], &[0x32, 0, 0x91, 7, 0xFE, 0, 0, 0, 0, 0xFF, 0, 0x92, 0x40]);
        assert!(r[13..138].iter().all(|&b| b == 0));
        assert_eq!(&r[138..], &[0x96, 0x0C, 0xE2, 0x26]);
    }

    #[test]
    fn samples_are_interleaved_signed() {
        let mut frames = [[0i8; 2]; FRAMES_PER_BLOCK];
        frames[0] = [-1, 127];
        frames[31] = [-128, 5];
        let r = haptics_report(&frames, 0x13, 0xAB, BufferDepth::Low, true);
        assert_eq!(r[4], 0xFF);
        assert_eq!(r[1], 0x30);
        assert_eq!(r[9], 0x10);
        assert_eq!(r[10], 0xAB);
        assert_eq!(&r[13..15], &[0xFF, 0x7F]);
        assert_eq!(&r[75..77], &[0x80, 0x05]);
        assert!(crc::verify(crc::SEED_OUTPUT, &r));
    }

    #[test]
    fn quantize_saturates() {
        assert_eq!(quantize(0.0), 0);
        assert_eq!(quantize(1.0), 127);
        assert_eq!(quantize(-1.0), -127);
        assert_eq!(quantize(5.0), 127);
        assert_eq!(quantize(-5.0), -128);
        assert_eq!(quantize(f32::NAN), 0);
    }

    #[test]
    fn speaker_report_layout() {
        let opus = [0xF4; OPUS_FRAME_SIZE];
        let h = [[1i8, -1]; FRAMES_PER_BLOCK];
        let r = speaker_report(&opus, SpeakerTarget::Headphones, &h, 1, 2, BufferDepth::Low, true);
        assert_eq!(r.len(), report_size(SPEAKER_REPORT_ID).unwrap());
        assert_eq!(&r[..13], &[0x35, 0x10, 0x91, 7, 0xFF, 0, 0, 0, 0, 0x10, 2, 0x96, 200]);
        assert_eq!(r[213], 0x92);
        assert_eq!(&r[215..217], &[1, 0xFF]);
        assert!(crc::verify(crc::SEED_OUTPUT, &r));
    }

    #[test]
    fn mic_payload_detection() {
        let mut r = [0u8; 78];
        r[0] = 0x31;
        assert!(mic_payload(&r).is_none());
        r[1] = 0x03;
        assert_eq!(mic_payload(&r).unwrap().len(), 71);
    }
}
