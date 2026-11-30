//! Input report parsing.
//!
//! USB sends report `0x01` (64 bytes) and Bluetooth sends report `0x31` (78 bytes, with a
//! sequence byte before the payload and a CRC at the end). Both carry the same 63-byte payload.
//! Before the host reads a feature report, a Bluetooth controller sends a reduced `0x01` report
//! (10 bytes) with sticks, buttons and triggers only.

use super::crc;

/// Report ID of the full USB input report and of the reduced Bluetooth input report.
pub const REPORT_ID_USB: u8 = 0x01;
/// Report ID of the full Bluetooth input report.
pub const REPORT_ID_BT: u8 = 0x31;
/// Size of the USB input report, including the report ID.
pub const USB_SIZE: usize = 64;
/// Size of the Bluetooth input report, including the report ID and CRC.
pub const BT_SIZE: usize = 78;
/// Size of the reduced Bluetooth input report.
pub const BT_REDUCED_SIZE: usize = 10;

/// Touchpad width in touchpad units.
pub const TOUCHPAD_WIDTH: u16 = 1920;
/// Touchpad height in touchpad units.
pub const TOUCHPAD_HEIGHT: u16 = 1080;

/// Set of pressed buttons.
///
/// The D-pad is reported as four buttons so that diagonals are two buttons held at once.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Buttons(u32);

macro_rules! buttons {
    ($($(#[$doc:meta])* $name:ident = $bit:expr;)*) => {
        impl Buttons {
            $($(#[$doc])* pub const $name: Buttons = Buttons(1 << $bit);)*

            const NAMES: &'static [(Buttons, &'static str)] = &[$((Buttons::$name, stringify!($name)),)*];
        }
    };
}

buttons! {
    /// Square.
    SQUARE = 0;
    /// Cross.
    CROSS = 1;
    /// Circle.
    CIRCLE = 2;
    /// Triangle.
    TRIANGLE = 3;
    /// L1 shoulder button.
    L1 = 4;
    /// R1 shoulder button.
    R1 = 5;
    /// L2 trigger, digital (pressed past its threshold).
    L2 = 6;
    /// R2 trigger, digital.
    R2 = 7;
    /// Create (share) button.
    CREATE = 8;
    /// Options button.
    OPTIONS = 9;
    /// Left stick click.
    L3 = 10;
    /// Right stick click.
    R3 = 11;
    /// PS button.
    PS = 12;
    /// Touchpad click.
    TOUCHPAD = 13;
    /// Microphone mute button.
    MUTE = 14;
    /// D-pad up.
    UP = 15;
    /// D-pad right.
    RIGHT = 16;
    /// D-pad down.
    DOWN = 17;
    /// D-pad left.
    LEFT = 18;
    /// DualSense Edge left function button.
    EDGE_FN_LEFT = 19;
    /// DualSense Edge right function button.
    EDGE_FN_RIGHT = 20;
    /// DualSense Edge left back paddle.
    EDGE_PADDLE_LEFT = 21;
    /// DualSense Edge right back paddle.
    EDGE_PADDLE_RIGHT = 22;
}

impl Buttons {
    /// No buttons.
    pub const NONE: Buttons = Buttons(0);

    /// Raw bit set.
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether every button in `other` is pressed.
    pub const fn contains(self, other: Buttons) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether any button in `other` is pressed.
    pub const fn intersects(self, other: Buttons) -> bool {
        self.0 & other.0 != 0
    }

    /// Buttons pressed in `self` but not in `previous`.
    pub const fn pressed_since(self, previous: Buttons) -> Buttons {
        Buttons(self.0 & !previous.0)
    }

    /// Buttons pressed in `previous` but released in `self`.
    pub const fn released_since(self, previous: Buttons) -> Buttons {
        Buttons(previous.0 & !self.0)
    }

    /// Whether no button is pressed.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Iterates the names of pressed buttons, e.g. `"CROSS"`.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Self::NAMES.iter().filter(move |(b, _)| self.contains(*b)).map(|(_, n)| *n)
    }
}

impl core::ops::BitOr for Buttons {
    type Output = Buttons;
    fn bitor(self, rhs: Buttons) -> Buttons {
        Buttons(self.0 | rhs.0)
    }
}

impl core::ops::BitOrAssign for Buttons {
    fn bitor_assign(&mut self, rhs: Buttons) {
        self.0 |= rhs.0;
    }
}

impl core::ops::BitAnd for Buttons {
    type Output = Buttons;
    fn bitand(self, rhs: Buttons) -> Buttons {
        Buttons(self.0 & rhs.0)
    }
}

impl core::fmt::Debug for Buttons {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_set().entries(self.names()).finish()
    }
}

/// An analog stick. `0` is left/up, `255` is right/down, and `128` is roughly centred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stick {
    /// Horizontal position, `0` = left.
    pub x: u8,
    /// Vertical position, `0` = up.
    pub y: u8,
}

impl Default for Stick {
    fn default() -> Self {
        Stick { x: 128, y: 128 }
    }
}

impl Stick {
    /// Position mapped to `-1.0..=1.0` on both axes, up being negative `y`.
    pub fn normalized(self) -> (f32, f32) {
        let f = |v: u8| ((v as f32 - 127.5) / 127.5).clamp(-1.0, 1.0);
        (f(self.x), f(self.y))
    }
}

/// One touchpad contact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Touch {
    /// Whether a finger is down.
    pub active: bool,
    /// Contact id; it increments with every new touch, which tells repeated taps apart.
    pub id: u8,
    /// Horizontal position, `0..TOUCHPAD_WIDTH`.
    pub x: u16,
    /// Vertical position, `0..TOUCHPAD_HEIGHT`.
    pub y: u16,
}

/// Charging state of the battery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChargeState {
    /// Running on battery.
    #[default]
    Discharging,
    /// Connected to power and charging.
    Charging,
    /// Connected to power and full.
    Full,
    /// Charging is paused because the temperature or voltage is out of range.
    Error,
    /// A state this crate does not know. The raw nibble is kept.
    Unknown(u8),
}

/// Battery status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Battery {
    /// Charge level, `0..=100`, in steps of 10 (reported as tenths, rounded up by 5).
    pub percent: u8,
    /// Charging state.
    pub state: ChargeState,
}

/// Raw adaptive trigger status reported by the controller.
///
/// As mapped by others (not verified here): the low nibble is the trigger stop position and
/// the high nibble the effect state, where for feedback `0` is unloaded and `1` loaded, for
/// weapon `0` ready, `1` firing and `2` fired, and for vibration `0` idle and `1` vibrating.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TriggerStatus(pub u8);

impl TriggerStatus {
    /// Effect state (high nibble).
    pub const fn state(self) -> u8 {
        self.0 >> 4
    }

    /// Trigger stop position (low nibble).
    pub const fn position(self) -> u8 {
        self.0 & 0x0F
    }
}

/// A decoded input report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InputState {
    /// Left stick.
    pub left_stick: Stick,
    /// Right stick.
    pub right_stick: Stick,
    /// L2 analog value, `0..=255`.
    pub l2: u8,
    /// R2 analog value, `0..=255`.
    pub r2: u8,
    /// Pressed buttons, including the D-pad.
    pub buttons: Buttons,
    /// Report counter, incremented by the controller for every report.
    pub counter: u8,
    /// Whether this state came from a full report. Reduced Bluetooth reports only carry sticks,
    /// triggers and buttons; every other field then keeps its default.
    pub full: bool,
    /// Raw gyroscope sample (pitch, yaw, roll). See [`Calibration`](super::Calibration) to convert.
    pub gyro: [i16; 3],
    /// Raw accelerometer sample (x, y, z). See [`Calibration`](super::Calibration) to convert.
    pub accel: [i16; 3],
    /// Motion sensor timestamp, in units of 1/3 µs. It wraps around.
    pub sensor_timestamp: u32,
    /// Touchpad contacts.
    pub touches: [Touch; 2],
    /// Right and left adaptive trigger status, in that order as reported (index 0 = right).
    pub trigger_status: [TriggerStatus; 2],
    /// Battery.
    pub battery: Battery,
    /// Headphones are plugged into the 3.5 mm jack.
    pub headphones: bool,
    /// A headset microphone is plugged into the jack.
    pub external_mic: bool,
    /// The microphone is muted (the mute LED state the controller tracks).
    pub mic_muted: bool,
}

impl Default for InputState {
    fn default() -> Self {
        InputState {
            left_stick: Stick::default(),
            right_stick: Stick::default(),
            l2: 0,
            r2: 0,
            buttons: Buttons::NONE,
            counter: 0,
            full: false,
            gyro: [0; 3],
            accel: [0; 3],
            sensor_timestamp: 0,
            touches: [Touch::default(); 2],
            trigger_status: [TriggerStatus::default(); 2],
            battery: Battery::default(),
            headphones: false,
            external_mic: false,
            mic_muted: false,
        }
    }
}

/// Why an input report could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// The report ID is not an input report this crate understands.
    UnknownReport(u8),
    /// The report is shorter than its ID requires.
    Truncated,
    /// The Bluetooth CRC does not match.
    BadCrc,
    /// A microphone audio report, which shares report ID `0x31` with gamepad state.
    MicAudio,
}

impl core::fmt::Display for InputError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            InputError::UnknownReport(id) => write!(f, "unknown input report 0x{id:02X}"),
            InputError::Truncated => f.write_str("truncated input report"),
            InputError::BadCrc => f.write_str("input report CRC mismatch"),
            InputError::MicAudio => f.write_str("microphone audio report"),
        }
    }
}

impl std::error::Error for InputError {}

fn le16(b: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([b[i], b[i + 1]])
}

fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn dpad(hat: u8) -> Buttons {
    match hat {
        0 => Buttons::UP,
        1 => Buttons::UP | Buttons::RIGHT,
        2 => Buttons::RIGHT,
        3 => Buttons::DOWN | Buttons::RIGHT,
        4 => Buttons::DOWN,
        5 => Buttons::DOWN | Buttons::LEFT,
        6 => Buttons::LEFT,
        7 => Buttons::UP | Buttons::LEFT,
        _ => Buttons::NONE,
    }
}

fn buttons(b0: u8, b1: u8, b2: u8) -> Buttons {
    let mut out = dpad(b0 & 0x0F);
    let map: [(u8, u8, Buttons); 19] = [
        (0, 0x10, Buttons::SQUARE),
        (0, 0x20, Buttons::CROSS),
        (0, 0x40, Buttons::CIRCLE),
        (0, 0x80, Buttons::TRIANGLE),
        (1, 0x01, Buttons::L1),
        (1, 0x02, Buttons::R1),
        (1, 0x04, Buttons::L2),
        (1, 0x08, Buttons::R2),
        (1, 0x10, Buttons::CREATE),
        (1, 0x20, Buttons::OPTIONS),
        (1, 0x40, Buttons::L3),
        (1, 0x80, Buttons::R3),
        (2, 0x01, Buttons::PS),
        (2, 0x02, Buttons::TOUCHPAD),
        (2, 0x04, Buttons::MUTE),
        (2, 0x10, Buttons::EDGE_FN_LEFT),
        (2, 0x20, Buttons::EDGE_FN_RIGHT),
        (2, 0x40, Buttons::EDGE_PADDLE_LEFT),
        (2, 0x80, Buttons::EDGE_PADDLE_RIGHT),
    ];
    let bytes = [b0, b1, b2];
    for (byte, mask, button) in map {
        if bytes[byte as usize] & mask != 0 {
            out |= button;
        }
    }
    out
}

fn touch(b: &[u8]) -> Touch {
    Touch {
        active: b[0] & 0x80 == 0,
        id: b[0] & 0x7F,
        x: b[1] as u16 | ((b[2] as u16 & 0x0F) << 8),
        y: (b[2] as u16 >> 4) | ((b[3] as u16) << 4),
    }
}

/// Decodes the 63-byte payload shared by USB report `0x01` and Bluetooth report `0x31`.
pub fn parse_payload(p: &[u8]) -> Result<InputState, InputError> {
    if p.len() < USB_SIZE - 1 {
        return Err(InputError::Truncated);
    }
    let status0 = p[52];
    let status1 = p[53];
    let level = status0 & 0x0F;
    let state = match status0 >> 4 {
        0x0 => ChargeState::Discharging,
        0x1 => ChargeState::Charging,
        0x2 => ChargeState::Full,
        0xA | 0xB | 0xF => ChargeState::Error,
        other => ChargeState::Unknown(other),
    };
    let percent = match state {
        ChargeState::Full => 100,
        _ => (level * 10 + 5).min(100),
    };
    Ok(InputState {
        left_stick: Stick { x: p[0], y: p[1] },
        right_stick: Stick { x: p[2], y: p[3] },
        l2: p[4],
        r2: p[5],
        counter: p[6],
        buttons: buttons(p[7], p[8], p[9]),
        full: true,
        gyro: [le16(p, 15), le16(p, 17), le16(p, 19)],
        accel: [le16(p, 21), le16(p, 23), le16(p, 25)],
        sensor_timestamp: le32(p, 27),
        touches: [touch(&p[32..36]), touch(&p[36..40])],
        trigger_status: [TriggerStatus(p[41]), TriggerStatus(p[42])],
        battery: Battery { percent, state },
        headphones: status1 & 0x01 != 0,
        external_mic: status1 & 0x02 != 0,
        mic_muted: status1 & 0x04 != 0,
    })
}

/// Decodes any DualSense input report, USB or Bluetooth, full or reduced.
pub fn parse(report: &[u8]) -> Result<InputState, InputError> {
    match (report.first().copied(), report.len()) {
        (None, _) => Err(InputError::Truncated),
        (Some(REPORT_ID_BT), n) if n >= BT_SIZE => {
            let report = &report[..BT_SIZE];
            if !crc::verify(crc::SEED_INPUT, report) {
                return Err(InputError::BadCrc);
            }
            if report[1] & 0x02 != 0 {
                return Err(InputError::MicAudio);
            }
            parse_payload(&report[2..])
        }
        (Some(REPORT_ID_USB), n) if n >= USB_SIZE => parse_payload(&report[1..]),
        (Some(REPORT_ID_USB), n) if n >= BT_REDUCED_SIZE => {
            let p = &report[1..];
            Ok(InputState {
                left_stick: Stick { x: p[0], y: p[1] },
                right_stick: Stick { x: p[2], y: p[3] },
                buttons: buttons(p[4], p[5], p[6] & 0x03),
                counter: p[6] >> 2,
                l2: p[7],
                r2: p[8],
                ..InputState::default()
            })
        }
        (Some(REPORT_ID_USB | REPORT_ID_BT), _) => Err(InputError::Truncated),
        (Some(id), _) => Err(InputError::UnknownReport(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb_report() -> [u8; USB_SIZE] {
        let mut r = [0u8; USB_SIZE];
        r[0] = REPORT_ID_USB;
        let p = &mut r[1..];
        p[0] = 0;
        p[1] = 255;
        p[2] = 128;
        p[3] = 128;
        p[4] = 10;
        p[5] = 200;
        p[6] = 42;
        p[7] = 0x20 | 0x03; // cross, hat down-right
        p[8] = 0x01 | 0x20; // L1, options
        p[9] = 0x01 | 0x40; // PS, Edge left paddle
        p[15..17].copy_from_slice(&(-5i16).to_le_bytes());
        p[21..23].copy_from_slice(&8192i16.to_le_bytes());
        p[27..31].copy_from_slice(&123_456u32.to_le_bytes());
        // Touch 0: active, id 3, x = 0x123 (291), y = 0x2AB (683).
        p[32] = 3;
        p[33] = 0x23;
        p[34] = 0xB1;
        p[35] = 0x2A;
        // Touch 1 inactive.
        p[36] = 0x80 | 9;
        p[41] = 0x21;
        p[52] = 0x15; // charging, level 5
        p[53] = 0x05; // headphones + muted
        r
    }

    #[test]
    fn parses_usb_report() {
        let s = parse(&usb_report()).unwrap();
        assert!(s.full);
        assert_eq!(s.left_stick, Stick { x: 0, y: 255 });
        assert_eq!((s.l2, s.r2, s.counter), (10, 200, 42));
        assert!(s.buttons.contains(Buttons::CROSS | Buttons::DOWN | Buttons::RIGHT));
        assert!(s.buttons.contains(Buttons::L1 | Buttons::OPTIONS | Buttons::PS));
        assert!(s.buttons.contains(Buttons::EDGE_PADDLE_LEFT));
        assert!(!s.buttons.intersects(Buttons::UP | Buttons::LEFT | Buttons::SQUARE));
        assert_eq!(s.gyro[0], -5);
        assert_eq!(s.accel[0], 8192);
        assert_eq!(s.sensor_timestamp, 123_456);
        assert_eq!(s.touches[0], Touch { active: true, id: 3, x: 0x123, y: 0x2AB });
        assert!(!s.touches[1].active);
        assert_eq!(s.touches[1].id, 9);
        assert_eq!(s.trigger_status[0].state(), 2);
        assert_eq!(s.trigger_status[0].position(), 1);
        assert_eq!(s.battery, Battery { percent: 55, state: ChargeState::Charging });
        assert!(s.headphones && s.mic_muted && !s.external_mic);
    }

    #[test]
    fn parses_bt_report_and_checks_crc() {
        let usb = usb_report();
        let mut bt = [0u8; BT_SIZE];
        bt[0] = REPORT_ID_BT;
        bt[1] = 0x10;
        bt[2..65].copy_from_slice(&usb[1..]);
        crc::seal(crc::SEED_INPUT, &mut bt);
        assert_eq!(parse(&bt).unwrap(), parse(&usb).unwrap());
        bt[5] ^= 1;
        assert_eq!(parse(&bt), Err(InputError::BadCrc));
        bt[5] ^= 1;
        bt[1] = 0x13;
        crc::seal(crc::SEED_INPUT, &mut bt);
        assert_eq!(parse(&bt), Err(InputError::MicAudio));
    }

    #[test]
    fn parses_reduced_bt_report() {
        let r = [0x01, 1, 2, 3, 4, 0x08 | 0x80, 0x02, 0xF1, 77, 88];
        let s = parse(&r).unwrap();
        assert!(!s.full);
        assert_eq!(s.left_stick, Stick { x: 1, y: 2 });
        assert_eq!((s.l2, s.r2), (77, 88));
        assert!(s.buttons.contains(Buttons::TRIANGLE | Buttons::R1 | Buttons::PS));
        assert!(!s.buttons.intersects(Buttons::UP | Buttons::DOWN | Buttons::EDGE_PADDLE_RIGHT));
        assert_eq!(s.counter, 0x3C);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse(&[]), Err(InputError::Truncated));
        assert_eq!(parse(&[0x31, 0, 0]), Err(InputError::Truncated));
        assert_eq!(parse(&[0x07; 64]), Err(InputError::UnknownReport(0x07)));
    }

    #[test]
    fn edge_detection() {
        let a = Buttons::CROSS | Buttons::L1;
        let b = Buttons::CROSS | Buttons::R1;
        assert_eq!(b.pressed_since(a), Buttons::R1);
        assert_eq!(b.released_since(a), Buttons::L1);
        assert_eq!(format!("{:?}", Buttons::CROSS | Buttons::PS), "{\"CROSS\", \"PS\"}");
    }

    #[test]
    fn stick_normalization() {
        assert_eq!(Stick { x: 0, y: 255 }.normalized(), (-1.0, 1.0));
        let (x, _) = Stick::default().normalized();
        assert!(x.abs() < 0.01);
    }
}
