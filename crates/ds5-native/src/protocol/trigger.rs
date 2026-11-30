//! Adaptive trigger effects.
//!
//! Each trigger takes an 11-byte effect block: a mode byte followed by parameters. Trigger travel
//! is split into ten zones, `0` (released) to `9` (fully pressed). Strengths and amplitudes are
//! `1..=8` as exposed here and are sent to the controller as 3-bit values (`0..=7`).
//!
//! The encodings follow the public reverse-engineering notes by John "Nielk1" Klein
//! (TriggerEffectGenerator, MIT). The `Off`, `Feedback`, `Weapon`, `Vibration`,
//! `MultiFeedback`, `Slope` and `MultiVibration` effects are the ones the console SDK
//! exposes; `Bow`, `Galloping` and `Machine` are firmware modes that games use but that may
//! change in a future firmware.

/// Size of one trigger effect block.
pub const EFFECT_SIZE: usize = 11;

const MODE_OFF: u8 = 0x05;
const MODE_FEEDBACK: u8 = 0x21;
const MODE_WEAPON: u8 = 0x25;
const MODE_VIBRATION: u8 = 0x26;
const MODE_BOW: u8 = 0x22;
const MODE_GALLOPING: u8 = 0x23;
const MODE_MACHINE: u8 = 0x27;

/// An adaptive trigger effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TriggerEffect {
    /// No effect; the trigger moves freely.
    #[default]
    Off,
    /// Constant resistance from `start` (zone `0..=9`) to the end of travel. `strength` `1..=8`.
    Feedback {
        /// First resisting zone, `0..=9`.
        start: u8,
        /// Resistance, `1..=8`.
        strength: u8,
    },
    /// Resistance between `start` and `end` that gives way with a click, like a gun trigger
    /// breaking. `start` `2..=7`, `end` `start + 1..=8`, `strength` `1..=8`.
    Weapon {
        /// Zone where resistance begins, `2..=7`.
        start: u8,
        /// Zone where the trigger breaks free, `start + 1..=8`.
        end: u8,
        /// Resistance, `1..=8`.
        strength: u8,
    },
    /// The trigger vibrates from `start` onward. `amplitude` `1..=8`, `frequency` in Hz `1..=255`.
    Vibration {
        /// First vibrating zone, `0..=9`.
        start: u8,
        /// Vibration strength, `1..=8`.
        amplitude: u8,
        /// Vibration frequency in Hz.
        frequency: u8,
    },
    /// Per-zone resistance; `0` leaves a zone free, `1..=8` sets its resistance.
    MultiFeedback([u8; 10]),
    /// Resistance ramping linearly from `start_strength` at `start` to `end_strength` at `end`,
    /// held at `end_strength` past `end`.
    Slope {
        /// First zone, `0..=8`.
        start: u8,
        /// Last zone of the ramp, `start + 1..=9`.
        end: u8,
        /// Resistance at `start`, `1..=8`.
        start_strength: u8,
        /// Resistance at `end` and beyond, `1..=8`.
        end_strength: u8,
    },
    /// Per-zone vibration amplitude (`0` = none, `1..=8`) at one frequency in Hz.
    MultiVibration {
        /// Vibration frequency in Hz.
        frequency: u8,
        /// Amplitude per zone.
        amplitude: [u8; 10],
    },
    /// Like `Weapon`, but the trigger snaps back toward `start` after the break (a bow string).
    /// `start` `0..=7`, `end` `start + 1..=8`, `strength` and `snap` `1..=8`.
    Bow {
        /// Zone where tension begins.
        start: u8,
        /// Zone where the string is fully drawn.
        end: u8,
        /// Draw resistance, `1..=8`.
        strength: u8,
        /// Snap-back force, `1..=8`.
        snap: u8,
    },
    /// A rhythmic two-beat pulse, like a horse's gait. Only noticeable at low frequencies.
    /// `start` `0..=8`, `end` `start + 1..=9`, `first_foot` `0..=6`, `second_foot`
    /// `first_foot + 1..=7`, `frequency` in Hz.
    Galloping {
        /// First zone.
        start: u8,
        /// Last zone.
        end: u8,
        /// Timing of the first beat within a cycle, `0..=6`.
        first_foot: u8,
        /// Timing of the second beat, `first_foot + 1..=7`.
        second_foot: u8,
        /// Cycles per second.
        frequency: u8,
    },
    /// Vibration alternating between two amplitudes (`0..=7`), like an automatic weapon.
    /// `period` is the alternation period in tenths of a second.
    Machine {
        /// First zone, `0..=8`.
        start: u8,
        /// Last zone, `start + 1..=9`.
        end: u8,
        /// First amplitude, `0..=7`.
        amplitude_a: u8,
        /// Second amplitude, `0..=7`.
        amplitude_b: u8,
        /// Vibration frequency in Hz.
        frequency: u8,
        /// Alternation period, in tenths of a second.
        period: u8,
    },
    /// Raw 11-byte block, for experimenting with undocumented modes.
    Raw([u8; EFFECT_SIZE]),
}

/// A trigger effect parameter is out of range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidTriggerEffect(pub &'static str);

impl core::fmt::Display for InvalidTriggerEffect {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "invalid trigger effect: {}", self.0)
    }
}

impl std::error::Error for InvalidTriggerEffect {}

fn check(ok: bool, what: &'static str) -> Result<(), InvalidTriggerEffect> {
    if ok { Ok(()) } else { Err(InvalidTriggerEffect(what)) }
}

fn zones(strengths: &[u8; 10], mode: u8) -> Result<[u8; EFFECT_SIZE], InvalidTriggerEffect> {
    check(strengths.iter().all(|&s| s <= 8), "zone value must be 0..=8")?;
    let mut active: u16 = 0;
    let mut values: u32 = 0;
    for (i, &s) in strengths.iter().enumerate() {
        if s > 0 {
            active |= 1 << i;
            values |= ((s as u32 - 1) & 0x07) << (3 * i);
        }
    }
    if active == 0 {
        return Ok(off());
    }
    let mut out = [0u8; EFFECT_SIZE];
    out[0] = mode;
    out[1..3].copy_from_slice(&active.to_le_bytes());
    out[3..7].copy_from_slice(&values.to_le_bytes());
    Ok(out)
}

fn off() -> [u8; EFFECT_SIZE] {
    let mut out = [0u8; EFFECT_SIZE];
    out[0] = MODE_OFF;
    out
}

fn start_stop(start: u8, end: u8) -> [u8; 2] {
    ((1u16 << start) | (1u16 << end)).to_le_bytes()
}

impl TriggerEffect {
    /// Encodes the effect into the 11-byte block sent to the controller.
    ///
    /// Effects whose parameters produce no force (a strength of 0) encode as [`Off`](Self::Off),
    /// like the console SDK does.
    pub fn encode(&self) -> Result<[u8; EFFECT_SIZE], InvalidTriggerEffect> {
        use TriggerEffect::*;
        Ok(match *self {
            Off => off(),
            Feedback { start, strength } => {
                check(start <= 9, "feedback start must be 0..=9")?;
                check(strength <= 8, "feedback strength must be 0..=8")?;
                let mut z = [0u8; 10];
                z[start as usize..].fill(strength);
                zones(&z, MODE_FEEDBACK)?
            }
            Weapon { start, end, strength } => {
                check((2..=7).contains(&start), "weapon start must be 2..=7")?;
                check(end > start && end <= 8, "weapon end must be start+1..=8")?;
                check(strength <= 8, "weapon strength must be 0..=8")?;
                if strength == 0 {
                    return Ok(off());
                }
                let mut out = [0u8; EFFECT_SIZE];
                out[0] = MODE_WEAPON;
                out[1..3].copy_from_slice(&start_stop(start, end));
                out[3] = strength - 1;
                out
            }
            Vibration { start, amplitude, frequency } => {
                check(start <= 9, "vibration start must be 0..=9")?;
                check(amplitude <= 8, "vibration amplitude must be 0..=8")?;
                if frequency == 0 {
                    return Ok(off());
                }
                let mut z = [0u8; 10];
                z[start as usize..].fill(amplitude);
                let mut out = zones(&z, MODE_VIBRATION)?;
                if out[0] == MODE_VIBRATION {
                    out[9] = frequency;
                }
                out
            }
            MultiFeedback(z) => zones(&z, MODE_FEEDBACK)?,
            Slope { start, end, start_strength, end_strength } => {
                check(start <= 8, "slope start must be 0..=8")?;
                check(end > start && end <= 9, "slope end must be start+1..=9")?;
                check((1..=8).contains(&start_strength), "slope start strength must be 1..=8")?;
                check((1..=8).contains(&end_strength), "slope end strength must be 1..=8")?;
                let slope = (end_strength as f32 - start_strength as f32) / (end - start) as f32;
                let mut z = [0u8; 10];
                for (i, v) in z.iter_mut().enumerate().skip(start as usize) {
                    *v = if i as u8 <= end {
                        (start_strength as f32 + slope * (i as u8 - start) as f32).round() as u8
                    } else {
                        end_strength
                    };
                }
                zones(&z, MODE_FEEDBACK)?
            }
            MultiVibration { frequency, amplitude } => {
                if frequency == 0 {
                    check(amplitude.iter().all(|&a| a <= 8), "zone value must be 0..=8")?;
                    return Ok(off());
                }
                let mut out = zones(&amplitude, MODE_VIBRATION)?;
                if out[0] == MODE_VIBRATION {
                    out[9] = frequency;
                }
                out
            }
            Bow { start, end, strength, snap } => {
                check(start <= 7, "bow start must be 0..=7")?;
                check(end > start && end <= 8, "bow end must be start+1..=8")?;
                check(strength <= 8 && snap <= 8, "bow strength and snap must be 0..=8")?;
                if strength == 0 || snap == 0 {
                    return Ok(off());
                }
                let pair = ((strength as u16 - 1) & 7) | (((snap as u16 - 1) & 7) << 3);
                let mut out = [0u8; EFFECT_SIZE];
                out[0] = MODE_BOW;
                out[1..3].copy_from_slice(&start_stop(start, end));
                out[3..5].copy_from_slice(&pair.to_le_bytes());
                out
            }
            Galloping { start, end, first_foot, second_foot, frequency } => {
                check(start <= 8, "galloping start must be 0..=8")?;
                check(end > start && end <= 9, "galloping end must be start+1..=9")?;
                check(first_foot <= 6, "galloping first foot must be 0..=6")?;
                check(
                    second_foot > first_foot && second_foot <= 7,
                    "galloping second foot must be first_foot+1..=7",
                )?;
                if frequency == 0 {
                    return Ok(off());
                }
                let mut out = [0u8; EFFECT_SIZE];
                out[0] = MODE_GALLOPING;
                out[1..3].copy_from_slice(&start_stop(start, end));
                out[3] = (second_foot & 7) | ((first_foot & 7) << 3);
                out[4] = frequency;
                out
            }
            Machine { start, end, amplitude_a, amplitude_b, frequency, period } => {
                check(start <= 8, "machine start must be 0..=8")?;
                check(end > start && end <= 9, "machine end must be start+1..=9")?;
                check(amplitude_a <= 7 && amplitude_b <= 7, "machine amplitudes must be 0..=7")?;
                if frequency == 0 {
                    return Ok(off());
                }
                let mut out = [0u8; EFFECT_SIZE];
                out[0] = MODE_MACHINE;
                out[1..3].copy_from_slice(&start_stop(start, end));
                out[3] = (amplitude_a & 7) | ((amplitude_b & 7) << 3);
                out[4] = frequency;
                out[5] = period;
                out
            }
            Raw(bytes) => bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TriggerEffect::*;

    #[test]
    fn off_block() {
        assert_eq!(Off.encode().unwrap(), [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn feedback_from_zone_3() {
        let b = Feedback { start: 3, strength: 8 }.encode().unwrap();
        assert_eq!(b[0], 0x21);
        assert_eq!(u16::from_le_bytes([b[1], b[2]]), 0b11_1111_1000);
        let forces = u32::from_le_bytes([b[3], b[4], b[5], b[6]]);
        for zone in 0..10 {
            let f = (forces >> (3 * zone)) & 7;
            assert_eq!(f, if zone >= 3 { 7 } else { 0 });
        }
    }

    #[test]
    fn zero_strength_is_off() {
        assert_eq!(Feedback { start: 0, strength: 0 }.encode().unwrap()[0], 0x05);
        assert_eq!(Weapon { start: 2, end: 5, strength: 0 }.encode().unwrap()[0], 0x05);
        assert_eq!(Vibration { start: 0, amplitude: 5, frequency: 0 }.encode().unwrap()[0], 0x05);
        assert_eq!(MultiFeedback([0; 10]).encode().unwrap()[0], 0x05);
    }

    #[test]
    fn weapon_block() {
        let b = Weapon { start: 2, end: 6, strength: 8 }.encode().unwrap();
        assert_eq!(b, [0x25, 0b0100_0100, 0, 7, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn vibration_block() {
        let b = Vibration { start: 0, amplitude: 1, frequency: 30 }.encode().unwrap();
        assert_eq!(b[0], 0x26);
        assert_eq!(u16::from_le_bytes([b[1], b[2]]), 0x3FF);
        assert_eq!(u32::from_le_bytes([b[3], b[4], b[5], b[6]]), 0);
        assert_eq!(b[9], 30);
    }

    #[test]
    fn slope_ramps() {
        let b = Slope { start: 0, end: 9, start_strength: 1, end_strength: 8 }.encode().unwrap();
        let forces = u32::from_le_bytes([b[3], b[4], b[5], b[6]]);
        assert_eq!(forces & 7, 0);
        assert_eq!((forces >> 27) & 7, 7);
    }

    #[test]
    fn machine_and_bow_and_galloping() {
        let m =
            Machine { start: 1, end: 9, amplitude_a: 3, amplitude_b: 7, frequency: 5, period: 3 };
        assert_eq!(m.encode().unwrap(), [0x27, 0x02, 0x02, 3 | (7 << 3), 5, 3, 0, 0, 0, 0, 0]);
        let b = Bow { start: 1, end: 4, strength: 8, snap: 2 }.encode().unwrap();
        assert_eq!(&b[..5], &[0x22, 0x12, 0x00, 7 | (1 << 3), 0]);
        let g = Galloping { start: 0, end: 9, first_foot: 2, second_foot: 5, frequency: 2 };
        assert_eq!(&g.encode().unwrap()[..5], &[0x23, 0x01, 0x02, 5 | (2 << 3), 2]);
    }

    #[test]
    fn rejects_out_of_range() {
        assert!(Feedback { start: 10, strength: 1 }.encode().is_err());
        assert!(Weapon { start: 1, end: 5, strength: 1 }.encode().is_err());
        assert!(Weapon { start: 5, end: 5, strength: 1 }.encode().is_err());
        assert!(MultiFeedback([9; 10]).encode().is_err());
        assert!(
            Machine { start: 0, end: 9, amplitude_a: 8, amplitude_b: 0, frequency: 1, period: 1 }
                .encode()
                .is_err()
        );
    }
}
