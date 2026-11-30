//! Linux USB audio through ALSA's libasound, loaded at runtime.
//!
//! The controller's sound card is found by matching its USB device in sysfs with the HID
//! device's, so several wired controllers each get their own card. The card is opened
//! directly (`hw:N,0`) for the lowest latency. If a sound server holds it, opening fails with
//! "device busy" and haptics fall back to rumble emulation; see the README.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::dl::dyn_api;
use super::{Capture, Playback, UsbRenderer};
use crate::hid::DeviceInfo;

dyn_api! {
    struct Api from ["libasound.so.2", "libasound.so"] {
        fn snd_pcm_open(pcm: *mut *mut c_void, name: *const c_char, stream: c_int, mode: c_int) -> c_int;
        fn snd_pcm_set_params(pcm: *mut c_void, format: c_int, access: c_int, channels: c_uint, rate: c_uint, soft_resample: c_int, latency: c_uint) -> c_int;
        fn snd_pcm_writei(pcm: *mut c_void, buf: *const c_void, frames: c_ulong) -> c_long;
        fn snd_pcm_readi(pcm: *mut c_void, buf: *mut c_void, frames: c_ulong) -> c_long;
        fn snd_pcm_recover(pcm: *mut c_void, err: c_int, silent: c_int) -> c_int;
        fn snd_pcm_close(pcm: *mut c_void) -> c_int;
        fn snd_pcm_nonblock(pcm: *mut c_void, nonblock: c_int) -> c_int;
        fn snd_pcm_start(pcm: *mut c_void) -> c_int;
        fn snd_strerror(err: c_int) -> *const c_char;
    }
}

const STREAM_PLAYBACK: c_int = 0;
const STREAM_CAPTURE: c_int = 1;
const OPEN_NONBLOCK: c_int = 1;
const FORMAT_S16_LE: c_int = 2;
const ACCESS_RW_INTERLEAVED: c_int = 3;
const RATE: u32 = 48_000;
const PERIOD: usize = 240;
const LATENCY_US: c_uint = 20_000;

fn error(api: &Api, code: c_int, what: &str) -> io::Error {
    // SAFETY: snd_strerror returns a static string.
    let msg = unsafe { CStr::from_ptr((api.snd_strerror)(code)) }.to_string_lossy();
    let kind =
        if code == -libc::EBUSY { io::ErrorKind::ResourceBusy } else { io::ErrorKind::Other };
    io::Error::new(kind, format!("{what}: {msg}"))
}

/// The USB device directory (the one with `idVendor`) above a sysfs path.
fn usb_parent(path: &Path) -> Option<PathBuf> {
    let mut p = fs::canonicalize(path).ok()?;
    loop {
        if p.join("idVendor").exists() && p.join("busnum").exists() {
            return Some(p);
        }
        if !p.pop() {
            return None;
        }
    }
}

/// The ALSA card index of the controller's audio interface.
fn find_card(device: &DeviceInfo) -> Option<u32> {
    let node = Path::new(&device.path).file_name()?.to_str()?;
    let usb = usb_parent(&Path::new("/sys/class/hidraw").join(node).join("device"))?;
    for entry in fs::read_dir("/sys/class/sound").ok()?.flatten() {
        let name = entry.file_name();
        let Some(index) = name.to_str().and_then(|n| n.strip_prefix("card")) else { continue };
        let Ok(index) = index.parse() else { continue };
        if usb_parent(&entry.path().join("device")).as_deref() == Some(usb.as_path()) {
            return Some(index);
        }
    }
    None
}

struct Pcm {
    api: &'static Api,
    pcm: *mut c_void,
}

// SAFETY: a snd_pcm_t is used from one thread at a time.
unsafe impl Send for Pcm {}

impl Pcm {
    fn open(api: &'static Api, name: &str, stream: c_int, channels: u32) -> io::Result<Pcm> {
        let cname = CString::new(name).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut pcm = std::ptr::null_mut();
        // Open without blocking so a busy card fails at once instead of hanging discovery,
        // then switch to blocking I/O, which paces the stream.
        // SAFETY: valid out pointer and C string.
        let r = unsafe { (api.snd_pcm_open)(&mut pcm, cname.as_ptr(), stream, OPEN_NONBLOCK) };
        if r < 0 {
            return Err(error(api, r, &format!("opening {name}")));
        }
        let pcm = Pcm { api, pcm };
        // SAFETY: `pcm` is open.
        unsafe { (api.snd_pcm_nonblock)(pcm.pcm, 0) };
        // SAFETY: `pcm` is open.
        let r = unsafe {
            (api.snd_pcm_set_params)(
                pcm.pcm,
                FORMAT_S16_LE,
                ACCESS_RW_INTERLEAVED,
                channels,
                RATE,
                0,
                LATENCY_US,
            )
        };
        if r < 0 {
            return Err(error(api, r, &format!("configuring {name} for {channels} channels")));
        }
        Ok(pcm)
    }
}

impl Drop for Pcm {
    fn drop(&mut self) {
        // SAFETY: opened by snd_pcm_open.
        unsafe { (self.api.snd_pcm_close)(self.pcm) };
    }
}

struct AlsaPlayback {
    pcm: Pcm,
    buf: Vec<i16>,
}

impl Playback for AlsaPlayback {
    fn run_block(&mut self, renderer: &mut UsbRenderer) -> io::Result<()> {
        let buf = &mut self.buf;
        renderer.render(PERIOD, RATE as f32, |i, f| {
            for c in 0..4 {
                buf[i * 4 + c] = super::to_i16(f[c]);
            }
        });
        let mut done = 0;
        let mut attempts = 0;
        while done < PERIOD {
            attempts += 1;
            if attempts > 8 {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "audio device stopped accepting data",
                ));
            }
            // SAFETY: the buffer holds PERIOD 4-channel frames.
            let r = unsafe {
                (self.pcm.api.snd_pcm_writei)(
                    self.pcm.pcm,
                    self.buf[done * 4..].as_ptr().cast(),
                    (PERIOD - done) as c_ulong,
                )
            };
            if r < 0 {
                // SAFETY: recovers from an underrun or suspend on an open PCM.
                let rr = unsafe { (self.pcm.api.snd_pcm_recover)(self.pcm.pcm, r as c_int, 1) };
                if rr < 0 {
                    return Err(error(self.pcm.api, rr, "writing audio"));
                }
                continue;
            }
            done += r as usize;
        }
        Ok(())
    }
}

struct AlsaCapture {
    pcm: Pcm,
    buf: Vec<i16>,
}

impl Capture for AlsaCapture {
    fn read(&mut self, out: &mut Vec<f32>) -> io::Result<()> {
        // SAFETY: the buffer holds PERIOD stereo frames.
        let r = unsafe {
            (self.pcm.api.snd_pcm_readi)(
                self.pcm.pcm,
                self.buf.as_mut_ptr().cast(),
                PERIOD as c_ulong,
            )
        };
        if r < 0 {
            // SAFETY: as above; recovery re-prepares the stream, which must be started again.
            let rr = unsafe { (self.pcm.api.snd_pcm_recover)(self.pcm.pcm, r as c_int, 1) };
            if rr < 0 {
                return Err(error(self.pcm.api, rr, "reading the microphone"));
            }
            // SAFETY: as above.
            unsafe { (self.pcm.api.snd_pcm_start)(self.pcm.pcm) };
            return Ok(());
        }
        for f in self.buf[..r as usize * 2].chunks_exact(2) {
            out.push((f[0] as f32 + f[1] as f32) / 65536.0);
        }
        Ok(())
    }
}

fn card_name(device: &DeviceInfo) -> io::Result<(&'static Api, String)> {
    let api = Api::get()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "libasound.so.2 not found"))?;
    let card = find_card(device).ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "no ALSA sound card for this controller")
    })?;
    Ok((api, format!("hw:{card},0")))
}

pub(super) fn open_playback(device: &DeviceInfo) -> io::Result<(Box<dyn Playback>, String)> {
    let (api, name) = card_name(device)?;
    let pcm = Pcm::open(api, &name, STREAM_PLAYBACK, 4)?;
    Ok((Box::new(AlsaPlayback { pcm, buf: vec![0; PERIOD * 4] }), format!("ALSA {name}")))
}

pub(super) fn open_capture(device: &DeviceInfo) -> io::Result<Box<dyn Capture>> {
    let (api, name) = card_name(device)?;
    let pcm = Pcm::open(api, &name, STREAM_CAPTURE, 2)?;
    // snd_pcm_set_params leaves the start threshold at the full buffer, which reads of one
    // period never reach, so start capture explicitly.
    // SAFETY: `pcm` is open and prepared.
    let r = unsafe { (api.snd_pcm_start)(pcm.pcm) };
    if r < 0 {
        return Err(error(api, r, "starting the microphone"));
    }
    Ok(Box::new(AlsaCapture { pcm, buf: vec![0; PERIOD * 2] }))
}
