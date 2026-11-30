//! CRC-32 used by Bluetooth reports.
//!
//! Bluetooth reports end in a little-endian CRC-32 (zlib polynomial) computed over a one-byte
//! seed followed by the report without its last four bytes. The seed depends on the report
//! direction.

/// Seed byte for input reports (controller to host).
pub const SEED_INPUT: u8 = 0xA1;
/// Seed byte for output reports (host to controller).
pub const SEED_OUTPUT: u8 = 0xA2;
/// Seed byte for feature reports.
pub const SEED_FEATURE: u8 = 0xA3;

const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

fn update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc = TABLE[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

/// CRC-32 of `seed` followed by `data`.
pub fn crc32(seed: u8, data: &[u8]) -> u32 {
    !update(update(!0, &[seed]), data)
}

/// Writes the CRC of `report[..len - 4]` into the last four bytes of `report`.
pub fn seal(seed: u8, report: &mut [u8]) {
    let n = report.len() - 4;
    let crc = crc32(seed, &report[..n]);
    report[n..].copy_from_slice(&crc.to_le_bytes());
}

/// Checks the trailing CRC of a Bluetooth report.
pub fn verify(seed: u8, report: &[u8]) -> bool {
    if report.len() < 5 {
        return false;
    }
    let n = report.len() - 4;
    let expected = u32::from_le_bytes([report[n], report[n + 1], report[n + 2], report[n + 3]]);
    crc32(seed, &report[..n]) == expected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_zlib() {
        // zlib.crc32(b"\xa2123456789")
        assert_eq!(crc32(0xA2, b"123456789"), 0x63DA_9F12);
        // Standard check value for CRC-32 over "123456789" with no seed byte.
        assert_eq!(!update(!0, b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn seal_then_verify() {
        let mut report = [0u8; 78];
        report[0] = 0x31;
        report[10] = 0x55;
        seal(SEED_OUTPUT, &mut report);
        assert!(verify(SEED_OUTPUT, &report));
        report[10] = 0x56;
        assert!(!verify(SEED_OUTPUT, &report));
    }
}
