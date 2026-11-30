//! Fallback for platforms without a HID backend: finds nothing.

use std::io;
use std::time::Duration;

use super::DeviceInfo;

pub(super) fn enumerate() -> io::Result<Vec<DeviceInfo>> {
    Ok(Vec::new())
}

#[derive(Debug)]
pub(super) struct Device;

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "no HID backend for this platform")
}

impl Device {
    pub(super) fn open(_info: &DeviceInfo) -> io::Result<Device> {
        Err(unsupported())
    }

    pub(super) fn read(&self, _buf: &mut [u8], _timeout: Duration) -> io::Result<usize> {
        Err(unsupported())
    }

    pub(super) fn write(&self, _report: &[u8]) -> io::Result<()> {
        Err(unsupported())
    }

    pub(super) fn get_feature(&self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(unsupported())
    }
}

pub(super) fn is_disconnect(_e: &io::Error) -> bool {
    false
}
