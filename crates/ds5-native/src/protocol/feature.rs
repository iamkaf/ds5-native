//! Feature reports: IMU calibration, firmware information and the controller's address.

/// Feature report with the IMU calibration.
pub const CALIBRATION: u8 = 0x05;
/// Size of the calibration report.
pub const CALIBRATION_SIZE: usize = 41;
/// Feature report with the controller's Bluetooth address.
pub const PAIRING_INFO: u8 = 0x09;
/// Size of the pairing report.
pub const PAIRING_INFO_SIZE: usize = 20;
/// Feature report with the firmware build and version.
pub const FIRMWARE_INFO: u8 = 0x20;
/// Size of the firmware report.
pub const FIRMWARE_INFO_SIZE: usize = 64;

/// Raw accelerometer units per g after calibration.
pub const ACCEL_RES_PER_G: f32 = 8192.0;
/// Degrees per second per raw gyroscope unit when calibration is missing: the raw range
/// spans ±2048 °/s, as in the Linux driver's fallback.
pub const GYRO_FALLBACK_SCALE: f32 = 2048.0 / 32767.0;

fn le16(b: &[u8], i: usize) -> i16 {
    i16::from_le_bytes([b[i], b[i + 1]])
}

/// Converts raw IMU samples to physical units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    /// Degrees per second per raw unit, per axis.
    pub gyro_scale: [f32; 3],
    /// Raw accelerometer offset per axis.
    pub accel_bias: [f32; 3],
    /// g per raw unit, per axis.
    pub accel_scale: [f32; 3],
}

impl Default for Calibration {
    /// Nominal values, used when the controller reports no usable calibration.
    fn default() -> Self {
        Calibration {
            gyro_scale: [GYRO_FALLBACK_SCALE; 3],
            accel_bias: [0.0; 3],
            accel_scale: [1.0 / ACCEL_RES_PER_G; 3],
        }
    }
}

impl Calibration {
    /// Parses feature report `0x05`. Axes with nonsensical data (as some clones report) fall
    /// back to nominal values.
    pub fn parse(r: &[u8]) -> Option<Calibration> {
        if r.len() < 35 || r[0] != CALIBRATION {
            return None;
        }
        let v = |i| le16(r, i) as i32;
        let biases = [v(1), v(3), v(5)];
        let plus_minus = [(v(7), v(9)), (v(11), v(13)), (v(15), v(17))];
        let speed_2x = (v(19) + v(21)) as f32;
        let mut cal = Calibration::default();
        for axis in 0..3 {
            let (plus, minus) = plus_minus[axis];
            let denom = (plus - biases[axis]).abs() + (minus - biases[axis]).abs();
            if denom != 0 && speed_2x != 0.0 {
                cal.gyro_scale[axis] = speed_2x / denom as f32;
            }
            let (plus, minus) = (v(23 + axis * 4), v(25 + axis * 4));
            let range_2g = plus - minus;
            if range_2g != 0 {
                cal.accel_bias[axis] = (plus - range_2g / 2) as f32;
                cal.accel_scale[axis] = 2.0 / range_2g as f32;
            }
        }
        Some(cal)
    }

    /// Angular velocity in degrees per second (pitch, yaw, roll).
    pub fn gyro(&self, raw: [i16; 3]) -> [f32; 3] {
        core::array::from_fn(|i| raw[i] as f32 * self.gyro_scale[i])
    }

    /// Acceleration in g (x, y, z).
    pub fn accel(&self, raw: [i16; 3]) -> [f32; 3] {
        core::array::from_fn(|i| (raw[i] as f32 - self.accel_bias[i]) * self.accel_scale[i])
    }
}

/// Firmware build information.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirmwareInfo {
    /// Build date and time as printed by the firmware, e.g. `"Jul  4 2025 10:10:32"`.
    pub build: String,
    /// Hardware revision.
    pub hardware_version: u32,
    /// Firmware version.
    pub firmware_version: u32,
    /// Update version: `0x0630` is shown by the console as 06.30.
    pub update_version: u16,
}

impl FirmwareInfo {
    /// Parses feature report `0x20`.
    pub fn parse(r: &[u8]) -> Option<FirmwareInfo> {
        if r.len() < 46 || r[0] != FIRMWARE_INFO {
            return None;
        }
        fn text(bytes: &[u8]) -> impl Iterator<Item = char> + '_ {
            bytes
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '?' })
        }
        let mut build = String::with_capacity(20);
        build.extend(text(&r[1..12]));
        build.push(' ');
        build.extend(text(&r[12..20]));
        Some(FirmwareInfo {
            build,
            hardware_version: u32::from_le_bytes([r[24], r[25], r[26], r[27]]),
            firmware_version: u32::from_le_bytes([r[28], r[29], r[30], r[31]]),
            update_version: u16::from_le_bytes([r[44], r[45]]),
        })
    }

    /// The update version as the console shows it, e.g. `"06.30"`.
    pub fn version_string(&self) -> String {
        format!("{:02X}.{:02X}", self.update_version >> 8, self.update_version & 0xFF)
    }

    /// Whether the firmware uses the v2 rumble emulation flag (2.21 and later; the version is encoded as `0x0215`).
    pub fn vibration_v2(&self) -> bool {
        self.update_version >= 0x0215
    }
}

/// A controller's Bluetooth address, the stable identity of a controller across USB and
/// Bluetooth connections.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MacAddress(pub [u8; 6]);

impl MacAddress {
    /// Parses feature report `0x09`.
    pub fn parse_pairing_info(r: &[u8]) -> Option<MacAddress> {
        if r.len() < 7 || r[0] != PAIRING_INFO {
            return None;
        }
        Some(MacAddress([r[6], r[5], r[4], r[3], r[2], r[1]]))
    }

    /// Parses `aa:bb:cc:dd:ee:ff` (any case, `:` or `-` separators, or none).
    pub fn parse_str(s: &str) -> Option<MacAddress> {
        let hex: Vec<u8> = s.bytes().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() != 12 || s.bytes().any(|c| !(c.is_ascii_hexdigit() || c == b':' || c == b'-'))
        {
            return None;
        }
        let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
        Some(MacAddress(core::array::from_fn(|i| digit(hex[2 * i]) << 4 | digit(hex[2 * i + 1]))))
    }
}

impl core::fmt::Display for MacAddress {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl core::fmt::Debug for MacAddress {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "MacAddress({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_math() {
        let mut r = [0u8; CALIBRATION_SIZE];
        r[0] = CALIBRATION;
        let put = |r: &mut [u8], i: usize, v: i16| r[i..i + 2].copy_from_slice(&v.to_le_bytes());
        for axis in 0..3 {
            put(&mut r, 1 + axis * 2, 0); // bias
            put(&mut r, 7 + axis * 4, 1000); // plus
            put(&mut r, 9 + axis * 4, -1000); // minus
            put(&mut r, 23 + axis * 4, 8292); // accel plus
            put(&mut r, 25 + axis * 4, -8092); // accel minus
        }
        put(&mut r, 19, 500);
        put(&mut r, 21, 500);
        let cal = Calibration::parse(&r).unwrap();
        assert_eq!(cal.gyro([2000, 0, -2000]), [1000.0, 0.0, -1000.0]);
        let a = cal.accel([8292, 100, -8092]);
        assert!((a[0] - 1.0).abs() < 1e-4 && a[1].abs() < 1e-4 && (a[2] + 1.0).abs() < 1e-4);
    }

    #[test]
    fn broken_calibration_falls_back() {
        let mut r = [0u8; CALIBRATION_SIZE];
        r[0] = CALIBRATION;
        let cal = Calibration::parse(&r).unwrap();
        assert_eq!(cal, Calibration::default());
        assert!((cal.gyro([32767, 0, 0])[0] - 2048.0).abs() < 0.01);
        assert!(Calibration::parse(&r[..10]).is_none());
    }

    #[test]
    fn firmware_info() {
        let mut r = [0u8; FIRMWARE_INFO_SIZE];
        r[0] = FIRMWARE_INFO;
        r[1..12].copy_from_slice(b"Jul  4 2025");
        r[12..20].copy_from_slice(b"10:10:32");
        r[24..28].copy_from_slice(&0x617u32.to_le_bytes());
        r[44..46].copy_from_slice(&0x0630u16.to_le_bytes());
        let fw = FirmwareInfo::parse(&r).unwrap();
        assert_eq!(fw.build, "Jul  4 2025 10:10:32");
        assert_eq!(fw.hardware_version, 0x617);
        assert_eq!(fw.version_string(), "06.30");
        assert!(fw.vibration_v2());

        r[4] = 0;
        r[12..15].copy_from_slice(&[b'9', 0xff, 0]);
        assert_eq!(FirmwareInfo::parse(&r).unwrap().build, "Jul 9?");
    }

    #[test]
    fn mac_address() {
        let r = [0x09, 0xbc, 0x9a, 0x78, 0x56, 0x34, 0x12, 0, 0];
        let mac = MacAddress::parse_pairing_info(&r).unwrap();
        assert_eq!(mac.to_string(), "12:34:56:78:9a:bc");
        assert_eq!(MacAddress::parse_str("12:34:56:78:9A:BC"), Some(mac));
        assert_eq!(MacAddress::parse_str("123456789abc"), Some(mac));
        assert_eq!(MacAddress::parse_str("12:34:56:78:9a"), None);
        assert_eq!(MacAddress::parse_str("zz:34:56:78:9a:bc"), None);
    }
}
