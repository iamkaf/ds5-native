//! Windows USB audio through WASAPI (shared mode, event driven).
//!
//! The controller appears as "Speakers (DualSense Wireless Controller)" with four channels
//! (front left/right for the speaker and jack, back left/right for the grip actuators) and as
//! "Headset Microphone (DualSense Wireless Controller)". The stream is opened as 4-channel
//! 48 kHz float with the channel mask `0x33`, and Windows converts to the endpoint format.
//!
//! Only the COM interfaces and methods used here are declared.

use std::ffi::c_void;
use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture, eRender,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::core::{GUID, HRESULT};

use super::{Capture, Playback, UsbRenderer};
use crate::hid::DeviceInfo;

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
const IID_IAUDIO_CLIENT: GUID = GUID::from_u128(0x1CB9AD4C_DBFA_4C32_B178_C2F568A703B2);
const IID_IAUDIO_RENDER_CLIENT: GUID = GUID::from_u128(0xF294ACFC_3146_4483_A7BF_ADDCA7C260E2);
const IID_IAUDIO_CAPTURE_CLIENT: GUID = GUID::from_u128(0xC8ADBD64_E71E_48A0_A4DE_185C395CD317);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00AA00389B71);
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const VT_LPWSTR: u16 = 31;

#[repr(C)]
struct PropertyKey {
    fmtid: GUID,
    pid: u32,
}

const PKEY_DEVICE_FRIENDLY_NAME: PropertyKey =
    PropertyKey { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 14 };

#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    data: [usize; 2],
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn PropVariantClear(pv: *mut PropVariant) -> HRESULT;
}

type Unknown = [unsafe extern "system" fn(); 3];

#[repr(C)]
struct EnumeratorVtbl {
    base: Unknown,
    enum_audio_endpoints:
        unsafe extern "system" fn(*mut c_void, i32, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct CollectionVtbl {
    base: Unknown,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    item: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct DeviceVtbl {
    base: Unknown,
    activate: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *const c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    open_property_store: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct PropertyStoreVtbl {
    base: Unknown,
    get_count: unsafe extern "system" fn(),
    get_at: unsafe extern "system" fn(),
    get_value:
        unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut PropVariant) -> HRESULT,
}

#[repr(C)]
struct AudioClientVtbl {
    base: Unknown,
    initialize: unsafe extern "system" fn(
        *mut c_void,
        i32,
        u32,
        i64,
        i64,
        *const WAVEFORMATEX,
        *const GUID,
    ) -> HRESULT,
    get_buffer_size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    get_stream_latency: unsafe extern "system" fn(),
    get_current_padding: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    is_format_supported: unsafe extern "system" fn(),
    get_mix_format: unsafe extern "system" fn(*mut c_void, *mut *mut WAVEFORMATEX) -> HRESULT,
    get_device_period: unsafe extern "system" fn(),
    start: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    stop: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    reset: unsafe extern "system" fn(),
    set_event_handle: unsafe extern "system" fn(*mut c_void, HANDLE) -> HRESULT,
    get_service: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct RenderClientVtbl {
    base: Unknown,
    get_buffer: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> HRESULT,
    release_buffer: unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT,
}

#[repr(C)]
struct CaptureClientVtbl {
    base: Unknown,
    get_buffer: unsafe extern "system" fn(
        *mut c_void,
        *mut *mut u8,
        *mut u32,
        *mut u32,
        *mut u64,
        *mut u64,
    ) -> HRESULT,
    release_buffer: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    get_next_packet_size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
}

/// An owned COM interface pointer.
struct Com(*mut c_void);

impl Com {
    /// The object's vtable, viewed as `V`.
    ///
    /// # Safety
    /// `V` must be a prefix of the object's real vtable.
    unsafe fn vtbl<V>(&self) -> &V {
        // SAFETY: a COM object starts with a pointer to its vtable.
        unsafe { &**(self.0 as *const *const V) }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: IUnknown::Release is the third vtable slot.
            unsafe {
                let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(self.vtbl::<Unknown>()[2]);
                release(self.0);
            }
        }
    }
}

fn check(hr: HRESULT, what: &str) -> io::Result<()> {
    if hr < 0 {
        Err(io::Error::other(format!("{what} failed: HRESULT 0x{:08X}", hr as u32)))
    } else {
        Ok(())
    }
}

/// COM initialised on the current thread for as long as this lives. Every object created
/// through it is used and released on the same thread.
struct ComGuard {
    owned: bool,
}

const RPC_E_CHANGED_MODE: HRESULT = 0x8001_0106_u32 as i32;

impl ComGuard {
    fn init() -> io::Result<ComGuard> {
        // SAFETY: initialising COM on this thread.
        let hr = unsafe { CoInitializeEx(ptr::null(), COINIT_MULTITHREADED as u32) };
        if hr == RPC_E_CHANGED_MODE {
            // The thread already uses another apartment; use it as is.
            return Ok(ComGuard { owned: false });
        }
        check(hr, "initialising COM")?;
        Ok(ComGuard { owned: true })
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: balances the successful CoInitializeEx above (S_OK or S_FALSE).
            unsafe { CoUninitialize() };
        }
    }
}

fn friendly_name(device: &Com) -> Option<String> {
    let mut store = ptr::null_mut();
    // SAFETY: IMMDevice::OpenPropertyStore.
    let hr = unsafe {
        (device.vtbl::<DeviceVtbl>().open_property_store)(device.0, STGM_READ, &mut store)
    };
    if hr < 0 {
        return None;
    }
    let store = Com(store);
    let mut pv = PropVariant { vt: 0, reserved: [0; 3], data: [0; 2] };
    // SAFETY: IPropertyStore::GetValue fills `pv`, which we clear afterwards.
    let hr = unsafe {
        (store.vtbl::<PropertyStoreVtbl>().get_value)(store.0, &PKEY_DEVICE_FRIENDLY_NAME, &mut pv)
    };
    let name = (hr >= 0 && pv.vt == VT_LPWSTR && pv.data[0] != 0).then(|| {
        let p = pv.data[0] as *const u16;
        // SAFETY: a VT_LPWSTR holds a NUL-terminated wide string.
        let len = (0..).take_while(|&i| unsafe { *p.add(i) } != 0).count();
        // SAFETY: `len` characters are readable.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
    });
    // SAFETY: releases the string owned by the PROPVARIANT.
    unsafe { PropVariantClear(&mut pv) };
    name
}

/// Finds the first active endpoint in `flow` whose name marks it as a DualSense.
fn find_endpoint(flow: i32) -> io::Result<(Com, String)> {
    let mut e = ptr::null_mut();
    check(
        // SAFETY: a COM call on a live interface with valid arguments.
        unsafe {
            CoCreateInstance(
                &CLSID_MM_DEVICE_ENUMERATOR,
                ptr::null_mut(),
                CLSCTX_ALL,
                &IID_IMM_DEVICE_ENUMERATOR,
                &mut e,
            )
        },
        "creating the device enumerator",
    )?;
    let e = Com(e);
    let mut c = ptr::null_mut();
    check(
        // SAFETY: a COM call on a live interface with valid arguments.
        unsafe {
            (e.vtbl::<EnumeratorVtbl>().enum_audio_endpoints)(
                e.0,
                flow,
                DEVICE_STATE_ACTIVE,
                &mut c,
            )
        },
        "listing endpoints",
    )?;
    let c = Com(c);
    let mut n = 0;
    // SAFETY: IMMDeviceCollection::GetCount.
    check(unsafe { (c.vtbl::<CollectionVtbl>().get_count)(c.0, &mut n) }, "counting endpoints")?;
    for i in 0..n {
        let mut d = ptr::null_mut();
        // SAFETY: IMMDeviceCollection::Item.
        if unsafe { (c.vtbl::<CollectionVtbl>().item)(c.0, i, &mut d) } < 0 {
            continue;
        }
        let d = Com(d);
        if let Some(name) = friendly_name(&d) {
            if name.contains("DualSense") || name.contains("Wireless Controller") {
                return Ok((d, name));
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "no DualSense audio endpoint"))
}

fn wave_format(channels: u16, mask: u32) -> WAVEFORMATEXTENSIBLE {
    let bits: u16 = 32;
    // SAFETY: plain data.
    let mut f: WAVEFORMATEXTENSIBLE = unsafe { std::mem::zeroed() };
    f.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    f.Format.nChannels = channels;
    f.Format.nSamplesPerSec = 48_000;
    f.Format.wBitsPerSample = bits;
    f.Format.nBlockAlign = channels * bits / 8;
    f.Format.nAvgBytesPerSec = 48_000 * f.Format.nBlockAlign as u32;
    f.Format.cbSize = 22;
    f.Samples.wValidBitsPerSample = bits;
    f.dwChannelMask = mask;
    f.SubFormat = KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    f
}

/// An initialised, started audio client with its event.
struct Stream {
    client: Com,
    service: Com,
    event: HANDLE,
    buffer_frames: u32,
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: IAudioClient::Stop and closing our event.
        unsafe {
            (self.client.vtbl::<AudioClientVtbl>().stop)(self.client.0);
            CloseHandle(self.event);
        }
    }
}

fn mix_channels(client: &Com) -> Option<u16> {
    let mut f = ptr::null_mut();
    // SAFETY: IAudioClient::GetMixFormat; the result is freed with CoTaskMemFree.
    if unsafe { (client.vtbl::<AudioClientVtbl>().get_mix_format)(client.0, &mut f) } < 0
        || f.is_null()
    {
        return None;
    }
    // SAFETY: `f` points to a WAVEFORMATEX.
    let ch = unsafe { (*f).nChannels };
    // SAFETY: allocated by COM.
    unsafe { CoTaskMemFree(f as *const c_void) };
    Some(ch)
}

fn activate(device: &Com) -> io::Result<Com> {
    let mut client = ptr::null_mut();
    check(
        // SAFETY: IMMDevice::Activate for IAudioClient.
        unsafe {
            (device.vtbl::<DeviceVtbl>().activate)(
                device.0,
                &IID_IAUDIO_CLIENT,
                CLSCTX_ALL,
                ptr::null(),
                &mut client,
            )
        },
        "activating the audio client",
    )?;
    Ok(Com(client))
}

fn init_shared(device: &Com, format: &WAVEFORMATEXTENSIBLE) -> io::Result<Com> {
    let client = activate(device)?;
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    check(
        // SAFETY: IAudioClient::Initialize with a valid format; 10 ms buffer in 100 ns units.
        unsafe {
            (client.vtbl::<AudioClientVtbl>().initialize)(
                client.0,
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                100_000,
                0,
                (format as *const WAVEFORMATEXTENSIBLE).cast(),
                ptr::null(),
            )
        },
        "initialising the shared stream",
    )?;
    Ok(client)
}

/// Opens a shared-mode stream in 32-bit float; Windows converts to the endpoint's format.
/// Returns the stream and the endpoint mix format's channel count.
fn open_stream(
    device: &Com,
    channels: u16,
    mask: u32,
    service: &GUID,
) -> io::Result<(Stream, u16)> {
    let probe = activate(device)?;
    let mix = mix_channels(&probe).unwrap_or(0);
    drop(probe);
    let client = init_shared(device, &wave_format(channels, mask))?;
    // SAFETY: an unnamed auto-reset event.
    let event = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut buffer_frames = 0;
    let mut svc = ptr::null_mut();
    // SAFETY: IAudioClient methods on an initialised client.
    let result = unsafe {
        check(
            (client.vtbl::<AudioClientVtbl>().set_event_handle)(client.0, event),
            "setting the event",
        )
        .and_then(|_| {
            check(
                (client.vtbl::<AudioClientVtbl>().get_buffer_size)(client.0, &mut buffer_frames),
                "reading the buffer size",
            )
        })
        .and_then(|_| {
            check(
                (client.vtbl::<AudioClientVtbl>().get_service)(client.0, service, &mut svc),
                "getting the stream service",
            )
        })
    };
    if let Err(e) = result {
        // SAFETY: our event.
        unsafe { CloseHandle(event) };
        return Err(e);
    }
    let stream = Stream { client, service: Com(svc), event, buffer_frames };
    check(
        // SAFETY: a COM call on a live interface with valid arguments.
        unsafe { (stream.client.vtbl::<AudioClientVtbl>().start)(stream.client.0) },
        "starting the stream",
    )?;
    Ok((stream, mix))
}

// Field order matters: the stream is released before COM is uninitialised.
struct WasapiPlayback {
    stream: Stream,
    _com: ComGuard,
}

impl Playback for WasapiPlayback {
    fn run_block(&mut self, renderer: &mut UsbRenderer) -> io::Result<()> {
        let s = &self.stream;
        // SAFETY: waiting on our own event.
        if unsafe { WaitForSingleObject(s.event, 100) } != WAIT_OBJECT_0 {
            return Ok(());
        }
        let mut padding = 0;
        check(
            // SAFETY: IAudioClient::GetCurrentPadding.
            unsafe {
                (s.client.vtbl::<AudioClientVtbl>().get_current_padding)(s.client.0, &mut padding)
            },
            "reading padding",
        )?;
        let frames = s.buffer_frames.saturating_sub(padding);
        if frames == 0 {
            return Ok(());
        }
        let mut data = ptr::null_mut();
        // SAFETY: the service is an IAudioRenderClient.
        let rc = unsafe { s.service.vtbl::<RenderClientVtbl>() };
        check(
            // SAFETY: IAudioRenderClient::GetBuffer for `frames` frames.
            unsafe { (rc.get_buffer)(s.service.0, frames, &mut data) },
            "getting the render buffer",
        )?;
        // SAFETY: the buffer holds `frames` frames of 4 f32 samples.
        let out =
            unsafe { std::slice::from_raw_parts_mut(data.cast::<f32>(), frames as usize * 4) };
        renderer
            .render(frames as usize, 48_000.0, |i, f| out[i * 4..i * 4 + 4].copy_from_slice(&f));
        // SAFETY: releasing exactly what we got.
        check(unsafe { (rc.release_buffer)(s.service.0, frames, 0) }, "releasing the render buffer")
    }
}

struct WasapiCapture {
    stream: Stream,
    _com: ComGuard,
}

impl Capture for WasapiCapture {
    fn read(&mut self, out: &mut Vec<f32>) -> io::Result<()> {
        let s = &self.stream;
        // SAFETY: waiting on our own event.
        if unsafe { WaitForSingleObject(s.event, 100) } != WAIT_OBJECT_0 {
            return Ok(());
        }
        // SAFETY: the service is an IAudioCaptureClient.
        let cc = unsafe { s.service.vtbl::<CaptureClientVtbl>() };
        loop {
            let mut next = 0;
            check(
                // SAFETY: a COM call on a live interface with valid arguments.
                unsafe { (cc.get_next_packet_size)(s.service.0, &mut next) },
                "reading packet size",
            )?;
            if next == 0 {
                return Ok(());
            }
            let (mut data, mut frames, mut flags) = (ptr::null_mut(), 0u32, 0u32);
            check(
                // SAFETY: a COM call on a live interface with valid arguments.
                unsafe {
                    (cc.get_buffer)(
                        s.service.0,
                        &mut data,
                        &mut frames,
                        &mut flags,
                        ptr::null_mut(),
                        ptr::null_mut(),
                    )
                },
                "getting the capture buffer",
            )?;
            // SAFETY: `frames` stereo f32 frames.
            let input =
                // SAFETY: a COM call on a live interface with valid arguments.
                unsafe { std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * 2) };
            const SILENT: u32 = 0x2;
            for f in input.chunks_exact(2) {
                out.push(if flags & SILENT != 0 { 0.0 } else { (f[0] + f[1]) * 0.5 });
            }
            check(
                // SAFETY: a COM call on a live interface with valid arguments.
                unsafe { (cc.release_buffer)(s.service.0, frames) },
                "releasing the capture buffer",
            )?;
        }
    }
}

pub(super) fn open_playback(_device: &DeviceInfo) -> io::Result<(Box<dyn Playback>, String)> {
    let com = ComGuard::init()?;
    let (render, name) = find_endpoint(eRender)?;
    let (stream, mix) = open_stream(&render, 4, 0x33, &IID_IAUDIO_RENDER_CLIENT)?;
    if mix != 0 && mix < 4 {
        return Err(io::Error::other(format!(
            "\"{name}\" is set to {mix} channels; set it to 4 channels (Quadraphonic) in Sound settings for HD haptics"
        )));
    }
    Ok((Box::new(WasapiPlayback { stream, _com: com }), format!("WASAPI {name}")))
}

pub(super) fn open_capture(_device: &DeviceInfo) -> io::Result<Box<dyn Capture>> {
    let com = ComGuard::init()?;
    let (device, _) = find_endpoint(eCapture)?;
    let (stream, _) = open_stream(&device, 2, 0x3, &IID_IAUDIO_CAPTURE_CLIENT)?;
    Ok(Box::new(WasapiCapture { stream, _com: com }))
}
