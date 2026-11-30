//! Raw HID access: discovery and report I/O, one small backend per operating system.
//!
//! - Linux: `/dev/hidraw*` with sysfs discovery. No libudev or hidapi.
//! - Windows: the HID class driver through `CreateFileW` and overlapped I/O.
//! - macOS: IOHIDManager through the `hidapi` crate.
//!
//! [`HidDevice`] can be shared between one reading thread and one writing thread.

use std::io;
use std::time::Duration;

use crate::protocol;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as sys;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as sys;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as sys;

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod unsupported;
#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
use unsupported as sys;

/// How the controller is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transport {
    /// USB cable.
    Usb,
    /// Bluetooth.
    Bluetooth,
}

/// Which controller model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Model {
    /// DualSense (CFI-ZCT1).
    DualSense,
    /// DualSense Edge (CFI-ZCP1).
    DualSenseEdge,
}

impl Model {
    /// Model for a product ID, if it is a DualSense.
    pub const fn from_product_id(product: u16) -> Option<Model> {
        match product {
            protocol::PRODUCT_DUALSENSE => Some(Model::DualSense),
            protocol::PRODUCT_DUALSENSE_EDGE => Some(Model::DualSenseEdge),
            _ => None,
        }
    }
}

/// A DualSense HID interface found on the system.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceInfo {
    /// Platform path used to open the device. Stable for as long as the device stays
    /// connected; it changes on reconnection.
    pub path: String,
    /// USB or Bluetooth.
    pub transport: Transport,
    /// DualSense or DualSense Edge.
    pub model: Model,
    /// Serial number as reported by the operating system. Over Bluetooth this is usually the
    /// controller's address. Prefer [`Controller::mac`](crate::Controller::mac), which reads the
    /// address from the controller itself on every transport.
    pub serial: Option<String>,
}

/// Lists connected DualSense controllers.
pub fn enumerate() -> io::Result<Vec<DeviceInfo>> {
    sys::enumerate()
}

/// An open HID interface.
#[derive(Debug)]
pub struct HidDevice {
    inner: sys::Device,
    info: DeviceInfo,
}

impl HidDevice {
    /// Opens a device returned by [`enumerate`].
    pub fn open(info: &DeviceInfo) -> io::Result<HidDevice> {
        Ok(HidDevice { inner: sys::Device::open(info)?, info: info.clone() })
    }

    /// The device this handle was opened from.
    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    /// Reads one input report into `buf`, waiting at most `timeout`.
    ///
    /// Returns the report length, including the report ID, or `Ok(0)` on timeout. A
    /// disconnected device returns an error.
    pub fn read(&self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.inner.read(buf, timeout)
    }

    /// Writes one output report. `report[0]` is the report ID.
    pub fn write(&self, report: &[u8]) -> io::Result<()> {
        self.inner.write(report)
    }

    /// Reads feature report `buf[0]` into `buf` and returns its length.
    pub fn get_feature(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.get_feature(buf)
    }
}

/// Keeps the operating system's own input devices for a controller grabbed while alive.
#[derive(Debug)]
pub struct InputGrab {
    #[cfg(target_os = "linux")]
    _files: Vec<std::fs::File>,
    count: usize,
}

impl InputGrab {
    /// How many OS input devices were grabbed.
    pub fn count(&self) -> usize {
        self.count
    }
}

/// Stops the desktop and other programs from receiving this controller's input (sticks,
/// buttons, touchpad as a mouse, motion) for as long as the returned guard lives.
///
/// Linux only: it grabs the evdev nodes the kernel driver created. Nodes this process lacks
/// permission for are skipped; [`InputGrab::count`] says how many were taken. Elsewhere it
/// grabs nothing.
pub fn grab_os_input(info: &DeviceInfo) -> InputGrab {
    #[cfg(target_os = "linux")]
    {
        let files = linux::grab_os_input(info);
        InputGrab { count: files.len(), _files: files }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = info;
        InputGrab { count: 0 }
    }
}

/// Whether an I/O error means the device went away rather than a transient failure.
pub(crate) fn is_disconnect(e: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(e.kind(), NotFound | BrokenPipe | ConnectionReset | UnexpectedEof | NotConnected)
        || sys::is_disconnect(e)
}
