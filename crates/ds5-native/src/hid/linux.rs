//! Linux backend: hidraw.
//!
//! Discovery reads `/sys/class/hidraw/*/device/uevent`, which works for USB and for Bluetooth
//! controllers that BlueZ exposes through uhid. Access needs read/write permission on the
//! `/dev/hidraw*` node; see the README for a udev rule.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::time::Duration;

use super::{DeviceInfo, Model, Transport};
use crate::protocol;

const BUS_USB: u16 = 0x03;
const BUS_BLUETOOTH: u16 = 0x05;

pub(super) fn enumerate() -> io::Result<Vec<DeviceInfo>> {
    let mut out = Vec::new();
    let dir = match fs::read_dir("/sys/class/hidraw") {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e),
    };
    for entry in dir.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(uevent) = fs::read_to_string(entry.path().join("device/uevent")) else {
            continue;
        };
        if let Some(info) = parse_uevent(&uevent, name) {
            out.push(info);
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn parse_uevent(uevent: &str, node: &str) -> Option<DeviceInfo> {
    let mut id = None;
    let mut uniq = None;
    for line in uevent.lines() {
        if let Some(v) = line.strip_prefix("HID_ID=") {
            let mut parts = v.split(':').map(|p| u32::from_str_radix(p, 16).ok());
            id = Some((parts.next()??, parts.next()??, parts.next()??));
        } else if let Some(v) = line.strip_prefix("HID_UNIQ=") {
            if !v.is_empty() {
                uniq = Some(v.to_string());
            }
        }
    }
    let (bus, vendor, product) = id?;
    let (vendor, product) = (vendor as u16, product as u16);
    if !protocol::is_dualsense(vendor, product) {
        return None;
    }
    let transport = match bus as u16 {
        BUS_USB => Transport::Usb,
        BUS_BLUETOOTH => Transport::Bluetooth,
        _ => return None,
    };
    Some(DeviceInfo {
        path: format!("/dev/{node}"),
        transport,
        model: Model::from_product_id(product)?,
        serial: uniq,
    })
}

#[derive(Debug)]
pub(super) struct Device {
    file: File,
}

// _IOC(_IOC_READ | _IOC_WRITE, 'H', 0x07, len)
const fn hidiocgfeature(len: usize) -> u64 {
    (3 << 30) | ((len as u64) << 16) | ((b'H' as u64) << 8) | 0x07
}

impl Device {
    pub(super) fn open(info: &DeviceInfo) -> io::Result<Device> {
        let file = OpenOptions::new().read(true).write(true).open(&info.path)?;
        Ok(Device { file })
    }

    pub(super) fn read(&self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let mut pfd = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
        loop {
            // SAFETY: `pfd` is a valid pollfd and we pass a count of one.
            let n = unsafe { libc::poll(&mut pfd, 1, ms) };
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if n == 0 {
                return Ok(0);
            }
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
                && pfd.revents & libc::POLLIN == 0
            {
                return Err(io::Error::from(io::ErrorKind::NotConnected));
            }
            break;
        }
        match (&self.file).read(buf) {
            Ok(0) => Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            other => other,
        }
    }

    pub(super) fn write(&self, report: &[u8]) -> io::Result<()> {
        let n = (&self.file).write(report)?;
        if n != report.len() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "short HID write"));
        }
        Ok(())
    }

    pub(super) fn get_feature(&self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the ioctl writes at most `buf.len()` bytes, which is encoded in the request.
        let n = unsafe {
            libc::ioctl(self.file.as_raw_fd(), hidiocgfeature(buf.len()) as _, buf.as_mut_ptr())
        };
        if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
    }
}

// _IOW('E', 0x90, int)
const EVIOCGRAB: u64 = (1 << 30) | (4 << 16) | ((b'E' as u64) << 8) | 0x90;

/// Grabs the evdev nodes (gamepad, motion sensors, touchpad) the kernel created for this
/// controller, so the desktop and other programs stop receiving its input while the returned
/// files stay open. Nodes this process may not open are skipped.
pub(super) fn grab_os_input(info: &DeviceInfo) -> Vec<File> {
    let Some(node) = std::path::Path::new(&info.path).file_name() else { return Vec::new() };
    let dir = std::path::Path::new("/sys/class/hidraw").join(node).join("device/input");
    let mut grabs = Vec::new();
    for input in fs::read_dir(dir).into_iter().flatten().flatten() {
        for ev in fs::read_dir(input.path()).into_iter().flatten().flatten() {
            let name = ev.file_name();
            let Some(name) = name.to_str().filter(|n| n.starts_with("event")) else { continue };
            let Ok(f) = OpenOptions::new().read(true).open(format!("/dev/input/{name}")) else {
                continue;
            };
            // SAFETY: EVIOCGRAB takes an int by value.
            if unsafe { libc::ioctl(f.as_raw_fd(), EVIOCGRAB as _, 1 as libc::c_int) } == 0 {
                grabs.push(f);
            }
        }
    }
    grabs
}

pub(super) fn is_disconnect(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::ENODEV | libc::EIO | libc::ENXIO))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bluetooth_uevent() {
        let ev = "DRIVER=playstation\nHID_ID=0005:0000054C:00000CE6\nHID_NAME=DualSense Wireless Controller\nHID_PHYS=00:00:00:00:00:00\nHID_UNIQ=12:34:56:78:9a:bc\nMODALIAS=hid:b0005g0000v0000054Cp00000CE6\n";
        let info = parse_uevent(ev, "hidraw7").unwrap();
        assert_eq!(info.path, "/dev/hidraw7");
        assert_eq!(info.transport, Transport::Bluetooth);
        assert_eq!(info.model, Model::DualSense);
        assert_eq!(info.serial.as_deref(), Some("12:34:56:78:9a:bc"));
    }

    #[test]
    fn parses_usb_edge_and_ignores_others() {
        let ev = "HID_ID=0003:0000054C:00000DF2\nHID_UNIQ=\n";
        let info = parse_uevent(ev, "hidraw1").unwrap();
        assert_eq!((info.transport, info.model), (Transport::Usb, Model::DualSenseEdge));
        assert_eq!(info.serial, None);
        assert!(parse_uevent("HID_ID=0003:0000046D:0000C52B\n", "hidraw0").is_none());
        assert!(parse_uevent("HID_ID=garbage\n", "hidraw0").is_none());
    }

    #[test]
    fn feature_ioctl_number() {
        // HIDIOCGFEATURE(64) as computed by the kernel headers.
        assert_eq!(hidiocgfeature(64), 0xC040_4807);
    }
}
