//! Output report encoding: rumble, lightbar, LEDs, adaptive triggers and audio routing.
//!
//! USB uses report `0x02` (48 bytes, or 64 for a DualSense Edge). Bluetooth uses report `0x31`
//! (78 bytes) with a sequence byte, a `0x10` tag and a CRC. Both carry the same 47-byte common
//! block.
//!
//! Every field group has a "valid" flag. The controller only applies groups whose flag is set,
//! so [`OutputState::encode_common`] sets flags only for the groups that changed since the
//! previous report. This keeps the crate from overwriting settings it does not own and keeps
//! trigger effects from restarting on every report.

use super::crc;
use super::trigger::{EFFECT_SIZE, InvalidTriggerEffect, TriggerEffect};

/// Report ID of the USB output report.
pub const REPORT_ID_USB: u8 = 0x02;
/// Report ID of the Bluetooth output report.
pub const REPORT_ID_BT: u8 = 0x31;
/// Size of the USB output report, including the report ID.
pub const USB_SIZE: usize = 48;
/// Size of the DualSense Edge USB output report: the common block plus a 16-byte extension,
/// sent as zeros.
pub const USB_EDGE_SIZE: usize = 64;
/// Size of the Bluetooth output report, including the report ID and CRC.
pub const BT_SIZE: usize = 78;
/// Size of the block shared by USB and Bluetooth output reports.
pub const COMMON_SIZE: usize = 47;

const FLAG0_COMPATIBLE_VIBRATION: u8 = 1 << 0;
const FLAG0_HAPTICS_SELECT: u8 = 1 << 1;
const FLAG0_RIGHT_TRIGGER: u8 = 1 << 2;
const FLAG0_LEFT_TRIGGER: u8 = 1 << 3;
const FLAG0_HEADPHONE_VOLUME: u8 = 1 << 4;
const FLAG0_SPEAKER_VOLUME: u8 = 1 << 5;
const FLAG0_MIC_VOLUME: u8 = 1 << 6;
const FLAG0_AUDIO_CONTROL: u8 = 1 << 7;
const FLAG1_MUTE_LED: u8 = 1 << 0;
const FLAG1_POWER_SAVE: u8 = 1 << 1;
const FLAG1_LIGHTBAR: u8 = 1 << 2;
const FLAG1_RELEASE_LEDS: u8 = 1 << 3;
const FLAG1_PLAYER_LEDS: u8 = 1 << 4;
const FLAG1_MOTOR_POWER: u8 = 1 << 6;
const FLAG1_AUDIO_CONTROL2: u8 = 1 << 7;
const FLAG2_LED_BRIGHTNESS: u8 = 1 << 0;
const FLAG2_COMPATIBLE_VIBRATION2: u8 = 1 << 2;

const POWER_SAVE_MIC_MUTE: u8 = 1 << 4;

/// An RGB colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// Builds a colour.
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }
}

/// Conventional rumble motor speeds.
///
/// Setting any non-zero value switches the actuators to rumble emulation, which silences
/// high-definition haptics until rumble returns to zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rumble {
    /// Low-frequency (left, "strong") motor, `0..=255`.
    pub low: u8,
    /// High-frequency (right, "weak") motor, `0..=255`.
    pub high: u8,
}

/// Brightness of the player indicator LEDs and the lightbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LedBrightness {
    /// Full brightness.
    #[default]
    High,
    /// Medium brightness.
    Medium,
    /// Low brightness.
    Low,
}

/// Player indicator LEDs: the five white LEDs below the touchpad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlayerLeds {
    /// Bit `i` lights LED `i`, left to right; only bits `0..=4` are used.
    pub mask: u8,
    /// Switch instantly instead of fading.
    pub instant: bool,
}

impl PlayerLeds {
    /// The pattern the PS5 uses for player `1..=4`; other values turn all LEDs off.
    pub const fn player(n: u8) -> PlayerLeds {
        let mask = match n {
            1 => 0b00100,
            2 => 0b01010,
            3 => 0b10101,
            4 => 0b11011,
            _ => 0,
        };
        PlayerLeds { mask, instant: false }
    }
}

/// Microphone mute LED (the orange LED on the mute button).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MuteLed {
    /// Off.
    #[default]
    Off,
    /// Solid.
    On,
    /// Slow pulse.
    Pulse,
}

/// Where audio sent to the controller plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AudioOutput {
    /// Left and right channels to the headphone jack; speaker muted.
    #[default]
    Headphones,
    /// Left channel to both headphone sides; speaker muted.
    HeadphonesMonoLeft,
    /// Left channel to both headphone sides and the right channel to the speaker.
    HeadphonesAndSpeaker,
    /// Right channel to the speaker; headphones muted.
    Speaker,
}

/// Microphone selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MicInput {
    /// The controller chooses (headset microphone when one is plugged in).
    #[default]
    Auto,
    /// Built-in microphone array.
    Internal,
    /// Headset microphone on the jack.
    External,
}

/// Audio routing and volumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AudioConfig {
    /// Output path.
    pub output: AudioOutput,
    /// Microphone selection.
    pub mic_input: MicInput,
    /// Headphone volume, `0..=0x7F`.
    pub headphone_volume: u8,
    /// Speaker volume. The controller appears to accept `0x3D..=0x64`.
    pub speaker_volume: u8,
    /// Microphone gain, `0..=0x40`.
    pub mic_volume: u8,
    /// Speaker preamp gain step, `0..=7` (`2` is +6 dB, the Linux driver default).
    pub speaker_preamp: u8,
    /// Mute the microphone in hardware.
    pub mic_muted: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        AudioConfig {
            output: AudioOutput::Headphones,
            mic_input: MicInput::Auto,
            headphone_volume: 0x7C,
            speaker_volume: 0x64,
            mic_volume: 0x40,
            speaker_preamp: 2,
            mic_muted: false,
        }
    }
}

/// Strength reduction for the actuators, in 12.5 % steps (`0` = full strength, `7` = 12.5 %).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PowerReduction {
    /// Grip actuators (rumble and HD haptics), `0..=7`.
    pub grips: u8,
    /// Adaptive trigger motors, `0..=7`.
    pub triggers: u8,
}

/// Everything the host can set through the main output report.
///
/// Fields wrapped in `Option` are left alone while `None`, so the operating system or other
/// software keeps control of them until the game sets a value. Triggers and rumble are always
/// owned and default to off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OutputState {
    /// Conventional rumble.
    pub rumble: Rumble,
    /// Encoded left trigger effect.
    pub left_trigger: TriggerBlock,
    /// Encoded right trigger effect.
    pub right_trigger: TriggerBlock,
    /// Lightbar colour.
    pub lightbar: Option<Rgb>,
    /// Player indicator LEDs.
    pub player_leds: Option<PlayerLeds>,
    /// Brightness of the player LEDs.
    pub led_brightness: Option<LedBrightness>,
    /// Mute button LED.
    pub mute_led: Option<MuteLed>,
    /// Audio routing and volumes.
    pub audio: Option<AudioConfig>,
    /// Actuator strength reduction.
    pub power_reduction: Option<PowerReduction>,
}

/// An encoded trigger effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TriggerBlock(pub [u8; EFFECT_SIZE]);

impl Default for TriggerBlock {
    fn default() -> Self {
        TriggerBlock(TriggerEffect::Off.encode().expect("off always encodes"))
    }
}

impl TryFrom<TriggerEffect> for TriggerBlock {
    type Error = InvalidTriggerEffect;
    fn try_from(effect: TriggerEffect) -> Result<Self, Self::Error> {
        effect.encode().map(TriggerBlock)
    }
}

/// Options that depend on the controller rather than on the requested state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct EncodeOptions {
    /// Use the "compatible vibration v2" flag (firmware 2.21 and later, encoded as `0x0215`).
    pub vibration_v2: bool,
    /// Take the lightbar and player LEDs over from the firmware's connection animation.
    ///
    /// Over Bluetooth, the controller ignores LED changes until it has finished its pairing
    /// animation and the host has released the LEDs once.
    pub release_leds: bool,
}

impl OutputState {
    /// Writes the 47-byte common block.
    ///
    /// Only field groups that differ from `previous` get their valid flag; pass `None` to send
    /// every group this state owns. Rumble is a special case: its flags are set whenever rumble
    /// is non-zero and left clear otherwise, which is also how rumble is stopped and HD haptics
    /// restored.
    pub fn encode_common(
        &self,
        previous: Option<&OutputState>,
        options: EncodeOptions,
        c: &mut [u8; COMMON_SIZE],
    ) {
        c.fill(0);
        let full = previous.is_none();
        let prev = previous.copied().unwrap_or_default();
        fn owned<T: PartialEq>(full: bool, now: &Option<T>, before: &Option<T>) -> bool {
            now.is_some() && (full || now != before)
        }

        // Rumble flags switch the actuators into rumble emulation. A report without them
        // switches back to HD haptics and also stops the motors, so stopping rumble means
        // simply clearing the flags (measured: zero motor speeds sent with the flags set keep
        // the actuators in rumble mode, silencing HD haptics).
        if self.rumble != Rumble::default() {
            c[0] |= FLAG0_HAPTICS_SELECT;
            if options.vibration_v2 {
                c[38] |= FLAG2_COMPATIBLE_VIBRATION2;
            } else {
                c[0] |= FLAG0_COMPATIBLE_VIBRATION;
            }
            c[2] = self.rumble.high;
            c[3] = self.rumble.low;
        }

        if let Some(a) = &self.audio {
            let p = prev.audio;
            let changed = |f: fn(&AudioConfig) -> u32| full || p.is_none_or(|p| f(&p) != f(a));
            if changed(|a| a.headphone_volume as u32) {
                c[0] |= FLAG0_HEADPHONE_VOLUME;
            }
            if changed(|a| a.speaker_volume as u32) {
                c[0] |= FLAG0_SPEAKER_VOLUME;
            }
            if changed(|a| a.mic_volume as u32) {
                c[0] |= FLAG0_MIC_VOLUME;
            }
            if changed(|a| (a.output as u32) << 8 | a.mic_input as u32) {
                c[0] |= FLAG0_AUDIO_CONTROL;
            }
            if changed(|a| a.speaker_preamp as u32) {
                c[1] |= FLAG1_AUDIO_CONTROL2;
            }
            if changed(|a| a.mic_muted as u32) {
                c[1] |= FLAG1_POWER_SAVE;
            }
            c[4] = a.headphone_volume.min(0x7F);
            c[5] = a.speaker_volume;
            c[6] = a.mic_volume.min(0x40);
            let path = match a.output {
                AudioOutput::Headphones => 0,
                AudioOutput::HeadphonesMonoLeft => 1,
                AudioOutput::HeadphonesAndSpeaker => 2,
                AudioOutput::Speaker => 3,
            };
            let mic = match a.mic_input {
                MicInput::Auto => 0,
                MicInput::Internal => 1,
                MicInput::External => 2,
            };
            c[7] = (path << 4) | mic;
            c[37] = a.speaker_preamp & 0x07;
            if a.mic_muted {
                c[9] |= POWER_SAVE_MIC_MUTE;
            }
        }

        if owned(full, &self.mute_led, &prev.mute_led) {
            c[1] |= FLAG1_MUTE_LED;
        }
        c[8] = match self.mute_led.unwrap_or_default() {
            MuteLed::Off => 0,
            MuteLed::On => 1,
            MuteLed::Pulse => 2,
        };

        if full || self.right_trigger != prev.right_trigger {
            c[0] |= FLAG0_RIGHT_TRIGGER;
        }
        if full || self.left_trigger != prev.left_trigger {
            c[0] |= FLAG0_LEFT_TRIGGER;
        }
        c[10..21].copy_from_slice(&self.right_trigger.0);
        c[21..32].copy_from_slice(&self.left_trigger.0);

        if owned(full, &self.power_reduction, &prev.power_reduction) {
            c[1] |= FLAG1_MOTOR_POWER;
        }
        let pr = self.power_reduction.unwrap_or_default();
        c[36] = (pr.grips & 0x07) | ((pr.triggers & 0x07) << 4);

        if owned(full, &self.player_leds, &prev.player_leds) {
            c[1] |= FLAG1_PLAYER_LEDS;
        }
        if owned(full, &self.led_brightness, &prev.led_brightness) {
            c[38] |= FLAG2_LED_BRIGHTNESS;
        }
        c[42] = match self.led_brightness.unwrap_or_default() {
            LedBrightness::High => 0,
            LedBrightness::Medium => 1,
            LedBrightness::Low => 2,
        };
        let leds = self.player_leds.unwrap_or_default();
        c[43] = (leds.mask & 0x1F) | if leds.instant { 0x20 } else { 0 };

        if owned(full, &self.lightbar, &prev.lightbar) {
            c[1] |= FLAG1_LIGHTBAR;
        }
        if options.release_leds {
            c[1] |= FLAG1_RELEASE_LEDS;
        }
        let rgb = self.lightbar.unwrap_or_default();
        c[44] = rgb.r;
        c[45] = rgb.g;
        c[46] = rgb.b;
    }
}

/// Wraps a common block into a USB output report.
pub fn usb_report(common: &[u8; COMMON_SIZE]) -> [u8; USB_SIZE] {
    let mut r = [0u8; USB_SIZE];
    r[0] = REPORT_ID_USB;
    r[1..1 + COMMON_SIZE].copy_from_slice(common);
    r
}

/// Wraps a common block into a DualSense Edge USB output report (extension left at zero).
pub fn usb_report_edge(common: &[u8; COMMON_SIZE]) -> [u8; USB_EDGE_SIZE] {
    let mut r = [0u8; USB_EDGE_SIZE];
    r[0] = REPORT_ID_USB;
    r[1..1 + COMMON_SIZE].copy_from_slice(common);
    r
}

/// Wraps a common block into a Bluetooth output report with sequence number `seq` (`0..=15`).
pub fn bt_report(common: &[u8; COMMON_SIZE], seq: u8) -> [u8; BT_SIZE] {
    let mut r = [0u8; BT_SIZE];
    r[0] = REPORT_ID_BT;
    r[1] = (seq & 0x0F) << 4;
    r[2] = 0x10;
    r[3..3 + COMMON_SIZE].copy_from_slice(common);
    crc::seal(crc::SEED_OUTPUT, &mut r);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(state: &OutputState, prev: Option<&OutputState>) -> [u8; COMMON_SIZE] {
        let mut c = [0u8; COMMON_SIZE];
        state.encode_common(
            prev,
            EncodeOptions { vibration_v2: true, release_leds: false },
            &mut c,
        );
        c
    }

    #[test]
    fn full_report_sets_owned_groups_only() {
        let c = encode(&OutputState::default(), None);
        assert_eq!(c[0], FLAG0_LEFT_TRIGGER | FLAG0_RIGHT_TRIGGER);
        assert_eq!(c[1], 0);
        assert_eq!(c[38], 0);
        assert_eq!(c[10], 0x05);
        assert_eq!(c[21], 0x05);
        let s = OutputState { lightbar: Some(Rgb::new(9, 8, 7)), ..OutputState::default() };
        let c = encode(&s, None);
        assert_eq!(c[1], FLAG1_LIGHTBAR);
        assert_eq!(&c[44..47], &[9, 8, 7]);
    }

    #[test]
    fn only_changed_groups_are_flagged() {
        let a = OutputState::default();
        let mut b = a;
        b.lightbar = Some(Rgb::new(1, 2, 3));
        let c = encode(&b, Some(&a));
        assert_eq!(c[0], 0);
        assert_eq!(c[1], FLAG1_LIGHTBAR);
        assert_eq!(&c[44..47], &[1, 2, 3]);
    }

    #[test]
    fn rumble_flags_follow_rumble() {
        let a = OutputState::default();
        let mut b = a;
        b.rumble = Rumble { low: 200, high: 10 };
        let c = encode(&b, Some(&a));
        assert_eq!(c[0], FLAG0_HAPTICS_SELECT);
        assert_eq!(c[38], FLAG2_COMPATIBLE_VIBRATION2);
        assert_eq!((c[2], c[3]), (10, 200));
        // Turning rumble off clears the flags, which hands the actuators back to HD haptics.
        let c = encode(&a, Some(&b));
        assert_eq!(c[0], 0);
        assert_eq!(c[38], 0);
        let c = encode(&a, Some(&a));
        assert_eq!(c[0], 0);
        assert_eq!(c[38], 0);
        // Firmware before 2.21 uses the v1 flag.
        let mut c = [0u8; COMMON_SIZE];
        b.encode_common(
            Some(&a),
            EncodeOptions { vibration_v2: false, release_leds: false },
            &mut c,
        );
        assert_eq!(c[0], FLAG0_HAPTICS_SELECT | FLAG0_COMPATIBLE_VIBRATION);
    }

    #[test]
    fn triggers_land_in_the_right_slots() {
        let s = OutputState {
            right_trigger: TriggerEffect::Feedback { start: 0, strength: 8 }.try_into().unwrap(),
            ..OutputState::default()
        };
        let c = encode(&s, Some(&OutputState::default()));
        assert_eq!(c[0], FLAG0_RIGHT_TRIGGER);
        assert_eq!(c[10], 0x21);
        assert_eq!(c[21], 0x05);
    }

    #[test]
    fn audio_routing() {
        let mut s = OutputState { audio: Some(AudioConfig::default()), ..OutputState::default() };
        let base = s;
        // Taking over audio sends every audio group once.
        let c = encode(&s, Some(&OutputState::default()));
        assert_eq!(c[0], 0xF0);
        assert_eq!(c[1], FLAG1_POWER_SAVE | FLAG1_AUDIO_CONTROL2);
        if let Some(a) = &mut s.audio {
            a.output = AudioOutput::Speaker;
            a.mic_muted = true;
        }
        let c = encode(&s, Some(&base));
        assert_eq!(c[0], FLAG0_AUDIO_CONTROL);
        assert_eq!(c[1], FLAG1_POWER_SAVE);
        assert_eq!(c[7], 0x30);
        assert_eq!(c[9], POWER_SAVE_MIC_MUTE);
    }

    #[test]
    fn player_leds() {
        let s = OutputState {
            player_leds: Some(PlayerLeds { instant: true, ..PlayerLeds::player(3) }),
            led_brightness: Some(LedBrightness::Low),
            power_reduction: Some(PowerReduction { grips: 2, triggers: 5 }),
            ..OutputState::default()
        };
        let c = encode(&s, Some(&OutputState::default()));
        assert_eq!(c[1], FLAG1_PLAYER_LEDS | FLAG1_MOTOR_POWER);
        assert_eq!(c[38], FLAG2_LED_BRIGHTNESS);
        assert_eq!(c[42], 2);
        assert_eq!(c[43], 0b10101 | 0x20);
        assert_eq!(c[36], 0x52);
    }

    #[test]
    fn bt_wrapper_has_tag_seq_and_crc() {
        let c = encode(&OutputState::default(), None);
        let r = bt_report(&c, 0x1B);
        assert_eq!(&r[..3], &[0x31, 0xB0, 0x10]);
        assert!(crc::verify(crc::SEED_OUTPUT, &r));
        let u = usb_report(&c);
        assert_eq!(u[0], 0x02);
        assert_eq!(&u[1..48], &c);
    }
}
