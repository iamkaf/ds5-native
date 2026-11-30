//! Windows backend: the HID class driver.
//!
//! Discovery walks the HID device interface class with SetupAPI. Reports go through
//! `ReadFile`/`WriteFile` on a handle opened for overlapped I/O, so one thread can read while
//! another writes. Windows requires output buffers to be the size of the collection's largest
//! output report, so writes are zero-padded after the report (and its CRC) is built.

use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::Mutex;
use std::time::Duration;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetAttributes,
    HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData, HidD_GetSerialNumberString,
    HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_GEN_FAILURE,
    ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows_sys::core::GUID;

use super::{DeviceInfo, Model, Transport};
use crate::protocol;

/// Owned Win32 handle.
#[derive(Debug)]
struct Handle(HANDLE);

// SAFETY: Win32 file and event handles may be used from any thread.
unsafe impl Send for Handle {}
// SAFETY: as above; concurrent use is serialized by the OS or by our own mutexes.
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: we own the handle and close it once.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_path(path: &str, access: u32, overlapped: bool) -> io::Result<Handle> {
    let path = wide(path);
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { 0 };
    // SAFETY: `path` is NUL-terminated and outlives the call.
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            flags,
            ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Handle(h)) }
}

fn caps(h: &Handle) -> Option<HIDP_CAPS> {
    let mut pp: PHIDP_PREPARSED_DATA = 0;
    // SAFETY: `pp` receives preparsed data that we free below.
    if unsafe { HidD_GetPreparsedData(h.0, &mut pp) } == 0 {
        return None;
    }
    // SAFETY: HIDP_CAPS is plain data; zero is a valid bit pattern.
    let mut caps: HIDP_CAPS = unsafe { std::mem::zeroed() };
    // SAFETY: `pp` is valid until freed.
    let status = unsafe { HidP_GetCaps(pp, &mut caps) };
    // SAFETY: frees what HidD_GetPreparsedData allocated.
    unsafe { HidD_FreePreparsedData(pp) };
    (status == HIDP_STATUS_SUCCESS).then_some(caps)
}

fn serial(h: &Handle) -> Option<String> {
    let mut buf = [0u16; 128];
    // SAFETY: the buffer length is given in bytes.
    let ok =
        unsafe { HidD_GetSerialNumberString(h.0, buf.as_mut_ptr().cast(), (buf.len() * 2) as u32) };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]);
    (!s.is_empty()).then_some(s)
}

fn probe(path: &str) -> Option<DeviceInfo> {
    let h = open_path(path, 0, false).ok()?;
    // SAFETY: HIDD_ATTRIBUTES is plain data.
    let mut attrs: HIDD_ATTRIBUTES = unsafe { std::mem::zeroed() };
    attrs.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
    // SAFETY: `attrs` is a valid out pointer.
    if unsafe { HidD_GetAttributes(h.0, &mut attrs) } == 0 {
        return None;
    }
    if !protocol::is_dualsense(attrs.VendorID, attrs.ProductID) {
        return None;
    }
    let caps = caps(&h)?;
    // The gamepad collection is usage page 1, usage 5.
    if caps.UsagePage != 0x01 || caps.Usage != 0x05 {
        return None;
    }
    // USB input reports are 64 bytes, Bluetooth reports 78.
    let transport = match caps.InputReportByteLength {
        64 => Transport::Usb,
        78 => Transport::Bluetooth,
        _ if path.to_ascii_lowercase().contains("00001124-0000-1000-8000-00805f9b34fb") => {
            Transport::Bluetooth
        }
        _ => Transport::Usb,
    };
    Some(DeviceInfo {
        path: path.to_string(),
        transport,
        model: Model::from_product_id(attrs.ProductID)?,
        serial: serial(&h),
    })
}

pub(super) fn enumerate() -> io::Result<Vec<DeviceInfo>> {
    // SAFETY: GUID is plain data.
    let mut guid: GUID = unsafe { std::mem::zeroed() };
    // SAFETY: writes the HID interface class GUID.
    unsafe { HidD_GetHidGuid(&mut guid) };
    // SAFETY: arguments are valid; the returned set is destroyed below.
    let set = unsafe {
        SetupDiGetClassDevsW(
            &guid,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if set == INVALID_HANDLE_VALUE as isize {
        return Err(io::Error::last_os_error());
    }
    let mut out = Vec::new();
    let mut index = 0;
    loop {
        // SAFETY: plain data.
        let mut iface: SP_DEVICE_INTERFACE_DATA = unsafe { std::mem::zeroed() };
        iface.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        // SAFETY: `set` is valid and `iface` is initialised with its size.
        if unsafe { SetupDiEnumDeviceInterfaces(set, ptr::null(), &guid, index, &mut iface) } == 0 {
            break;
        }
        index += 1;
        let mut needed = 0u32;
        // SAFETY: size query with a null buffer.
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set,
                &iface,
                ptr::null_mut(),
                0,
                &mut needed,
                ptr::null_mut(),
            )
        };
        if needed == 0 {
            continue;
        }
        // u64 storage keeps the detail struct aligned.
        let mut storage = vec![0u64; (needed as usize).div_ceil(8)];
        let detail = storage.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: `detail` points to at least `needed` bytes.
        unsafe {
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32
        };
        // SAFETY: buffer of `needed` bytes.
        let ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set,
                &iface,
                detail,
                needed,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            continue;
        }
        // SAFETY: DevicePath is a NUL-terminated string inside the buffer.
        let path = unsafe {
            let p = ptr::addr_of!((*detail).DevicePath).cast::<u16>();
            let max = (needed as usize - 4) / 2;
            let len = (0..max).position(|i| *p.add(i) == 0).unwrap_or(max);
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        };
        if let Some(info) = probe(&path) {
            out.push(info);
        }
    }
    // SAFETY: destroys the set created above.
    unsafe { SetupDiDestroyDeviceInfoList(set) };
    Ok(out)
}

/// One direction of overlapped I/O: an event and a scratch buffer.
#[derive(Debug)]
struct Lane {
    event: Handle,
    buf: Vec<u8>,
}

impl Lane {
    fn new(len: usize) -> io::Result<Mutex<Lane>> {
        // SAFETY: creates an unnamed manual-reset event.
        let e = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if e.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Mutex::new(Lane { event: Handle(e), buf: vec![0; len.max(1)] }))
    }
}

#[derive(Debug)]
pub(super) struct Device {
    handle: Handle,
    read: Mutex<Lane>,
    write: Mutex<Lane>,
    feature_len: usize,
}

impl Device {
    pub(super) fn open(info: &DeviceInfo) -> io::Result<Device> {
        let handle = open_path(&info.path, GENERIC_READ | GENERIC_WRITE, true)?;
        let caps = caps(&handle).ok_or_else(|| io::Error::other("HidP_GetCaps failed"))?;
        Ok(Device {
            read: Lane::new(caps.InputReportByteLength as usize)?,
            write: Lane::new(caps.OutputReportByteLength as usize)?,
            feature_len: caps.FeatureReportByteLength as usize,
            handle,
        })
    }

    /// Runs one overlapped operation to completion or timeout.
    fn overlapped(
        &self,
        lane: &mut Lane,
        timeout: Option<Duration>,
        start: impl FnOnce(HANDLE, &mut [u8], *mut OVERLAPPED) -> i32,
    ) -> io::Result<Option<usize>> {
        // SAFETY: plain data.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = lane.event.0;
        let ok = start(self.handle.0, &mut lane.buf, &mut ov);
        if ok == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(e);
            }
        }
        let ms = timeout.map_or(INFINITE, |t| t.as_millis().min(INFINITE as u128 - 1) as u32);
        // SAFETY: the event belongs to `ov`, which stays alive until the operation is reaped.
        let wait = unsafe { WaitForSingleObject(lane.event.0, ms) };
        let mut n = 0u32;
        if wait == WAIT_TIMEOUT {
            // SAFETY: cancel then reap so `ov` and the buffer are no longer in use.
            unsafe {
                CancelIoEx(self.handle.0, &ov);
                GetOverlappedResult(self.handle.0, &ov, &mut n, 1);
            }
            return Ok(None);
        }
        if wait != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the operation completed; this collects its result.
        if unsafe { GetOverlappedResult(self.handle.0, &ov, &mut n, 1) } == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) {
                return Ok(None);
            }
            return Err(e);
        }
        Ok(Some(n as usize))
    }

    pub(super) fn read(&self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let mut lane = self.read.lock().unwrap_or_else(|e| e.into_inner());
        let lane = &mut *lane;
        // SAFETY: the buffer and OVERLAPPED outlive the operation (see `overlapped`).
        let n = self.overlapped(lane, Some(timeout), |h, b, ov| unsafe {
            ReadFile(h, b.as_mut_ptr(), b.len() as u32, ptr::null_mut(), ov)
        })?;
        let Some(n) = n else { return Ok(0) };
        let n = n.min(buf.len());
        buf[..n].copy_from_slice(&lane.buf[..n]);
        Ok(n)
    }

    pub(super) fn write(&self, report: &[u8]) -> io::Result<()> {
        let mut lane = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let lane = &mut *lane;
        if report.len() > lane.buf.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "report longer than the device accepts",
            ));
        }
        lane.buf[..report.len()].copy_from_slice(report);
        lane.buf[report.len()..].fill(0);
        // SAFETY: the buffer and OVERLAPPED outlive the operation (see `overlapped`).
        let n = self.overlapped(lane, Some(Duration::from_secs(1)), |h, b, ov| unsafe {
            WriteFile(h, b.as_ptr(), b.len() as u32, ptr::null_mut(), ov)
        })?;
        match n {
            Some(_) => Ok(()),
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "HID write timed out")),
        }
    }

    pub(super) fn get_feature(&self, buf: &mut [u8]) -> io::Result<usize> {
        let mut tmp = vec![0u8; self.feature_len.max(buf.len())];
        tmp[0] = buf[0];
        // SAFETY: `tmp` is writable for its full length.
        let ok = unsafe {
            HidD_GetFeature(self.handle.0, tmp.as_mut_ptr().cast::<c_void>(), tmp.len() as u32)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let n = buf.len();
        buf.copy_from_slice(&tmp[..n]);
        Ok(n)
    }
}

pub(super) fn is_disconnect(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error().map(|c| c as u32),
        Some(ERROR_DEVICE_NOT_CONNECTED | ERROR_FILE_NOT_FOUND | ERROR_GEN_FAILURE)
    )
}
