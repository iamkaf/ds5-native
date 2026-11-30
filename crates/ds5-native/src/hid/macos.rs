//! macOS backend: IOHIDManager through `hidapi`.
//!
//! The device is opened twice without exclusive access, once for reading and once for writing,
//! so that a blocking read never delays a time-critical haptics write.

use std::io;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use super::{DeviceInfo, Model, Transport};
use crate::protocol;

fn api() -> io::Result<&'static Mutex<HidApi>> {
    static API: OnceLock<Result<Mutex<HidApi>, String>> = OnceLock::new();
    API.get_or_init(|| HidApi::new().map(Mutex::new).map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| io::Error::other(e.clone()))
}

fn err(e: hidapi::HidError) -> io::Error {
    io::Error::other(e.to_string())
}

pub(super) fn enumerate() -> io::Result<Vec<DeviceInfo>> {
    let mut api = api()?.lock().unwrap_or_else(|e| e.into_inner());
    api.refresh_devices().map_err(err)?;
    let mut out = Vec::new();
    for d in api.device_list() {
        if !protocol::is_dualsense(d.vendor_id(), d.product_id()) {
            continue;
        }
        if d.usage_page() != 0x01 || d.usage() != 0x05 {
            continue;
        }
        let transport = match d.bus_type() {
            hidapi::BusType::Bluetooth => Transport::Bluetooth,
            _ => Transport::Usb,
        };
        let Some(model) = Model::from_product_id(d.product_id()) else {
            continue;
        };
        out.push(DeviceInfo {
            path: d.path().to_string_lossy().into_owned(),
            transport,
            model,
            serial: d.serial_number().filter(|s| !s.is_empty()).map(str::to_string),
        });
    }
    Ok(out)
}

pub(super) struct Device {
    reader: Mutex<HidDevice>,
    writer: Mutex<HidDevice>,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device").finish_non_exhaustive()
    }
}

impl Device {
    pub(super) fn open(info: &DeviceInfo) -> io::Result<Device> {
        let api = api()?.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::ffi::CString::new(info.path.clone())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad device path"))?;
        let reader = api.open_path(&path).map_err(err)?;
        let writer = api.open_path(&path).map_err(err)?;
        Ok(Device { reader: Mutex::new(reader), writer: Mutex::new(writer) })
    }

    pub(super) fn read(&self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let dev = self.reader.lock().unwrap_or_else(|e| e.into_inner());
        dev.read_timeout(buf, timeout.as_millis().min(i32::MAX as u128) as i32).map_err(err)
    }

    pub(super) fn write(&self, report: &[u8]) -> io::Result<()> {
        let dev = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        dev.write(report).map(|_| ()).map_err(err)
    }

    pub(super) fn get_feature(&self, buf: &mut [u8]) -> io::Result<usize> {
        let dev = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        dev.get_feature_report(buf).map_err(err)
    }
}

pub(super) fn is_disconnect(_e: &io::Error) -> bool {
    false
}
