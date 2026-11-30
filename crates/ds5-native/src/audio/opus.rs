//! Opus through the system's libopus, loaded at runtime.
//!
//! Bluetooth speaker audio and microphone audio are Opus-encoded. If libopus is missing
//! (`libopus.so.0`, `libopus.0.dylib` or `opus.dll`), those two features report themselves
//! unavailable and everything else keeps working.

use std::ffi::{c_int, c_void};

use super::dl::dyn_api;

dyn_api! {
    pub(crate) struct Api from ["libopus.so.0", "libopus.so", "libopus.0.dylib", "libopus.dylib", "opus.dll", "libopus-0.dll"] {
        fn opus_encoder_create(fs: i32, channels: c_int, application: c_int, error: *mut c_int) -> *mut c_void;
        fn opus_encode(st: *mut c_void, pcm: *const i16, frame_size: c_int, data: *mut u8, max: i32) -> i32;
        fn opus_encoder_destroy(st: *mut c_void) -> ();
        fn opus_decoder_create(fs: i32, channels: c_int, error: *mut c_int) -> *mut c_void;
        fn opus_decode(st: *mut c_void, data: *const u8, len: i32, pcm: *mut i16, frame_size: c_int, fec: c_int) -> c_int;
        fn opus_decoder_destroy(st: *mut c_void) -> ();
    }
}

// `opus_encoder_ctl` is variadic, so it is loaded separately.
type CtlFn = unsafe extern "C" fn(*mut c_void, c_int, ...) -> c_int;

fn ctl() -> Option<CtlFn> {
    static CTL: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    let p = *CTL.get_or_init(|| {
        Api::get()?;
        let lib = super::dl::Library::open(&[
            "libopus.so.0",
            "libopus.so",
            "libopus.0.dylib",
            "libopus.dylib",
            "opus.dll",
            "libopus-0.dll",
        ])?;
        let p = lib.symbol("opus_encoder_ctl\0")? as usize;
        Some(p)
    });
    // SAFETY: the symbol is `int opus_encoder_ctl(OpusEncoder *st, int request, ...)`.
    p.map(|p| unsafe { std::mem::transmute::<usize, CtlFn>(p) })
}

const APPLICATION_AUDIO: c_int = 2049;
const SET_BITRATE: c_int = 4002;
const SET_VBR: c_int = 4006;
const SET_COMPLEXITY: c_int = 4010;

/// Whether libopus could be loaded.
pub(crate) fn available() -> bool {
    Api::get().is_some() && ctl().is_some()
}

/// The speaker stream encoder: 48 kHz nominal stereo, 10 ms frames, 160 kbit/s CBR, giving
/// exactly 200-byte packets.
pub(crate) struct Encoder {
    st: *mut c_void,
    api: &'static Api,
}

// SAFETY: an OpusEncoder is plain memory used from one thread at a time.
unsafe impl Send for Encoder {}

impl Encoder {
    pub(crate) fn new() -> Option<Encoder> {
        let api = Api::get()?;
        let ctl = ctl()?;
        let mut err = 0;
        // SAFETY: valid arguments; the encoder is destroyed in Drop.
        let st = unsafe { (api.opus_encoder_create)(48_000, 2, APPLICATION_AUDIO, &mut err) };
        if st.is_null() || err != 0 {
            return None;
        }
        // SAFETY: documented integer CTLs on a live encoder.
        unsafe {
            ctl(st, SET_BITRATE, 160_000 as c_int);
            ctl(st, SET_VBR, 0 as c_int);
            ctl(st, SET_COMPLEXITY, 0 as c_int);
        }
        Some(Encoder { st, api })
    }

    /// Encodes 480 interleaved stereo frames into `out`; returns the packet length.
    pub(crate) fn encode(&mut self, pcm: &[i16; 960], out: &mut [u8; 200]) -> Option<usize> {
        // SAFETY: `pcm` holds 480 stereo frames and `out` 200 bytes.
        let n =
            unsafe { (self.api.opus_encode)(self.st, pcm.as_ptr(), 480, out.as_mut_ptr(), 200) };
        (n > 0).then_some(n as usize)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: created by opus_encoder_create.
        unsafe { (self.api.opus_encoder_destroy)(self.st) };
    }
}

/// The microphone stream decoder: 48 kHz mono.
pub(crate) struct Decoder {
    st: *mut c_void,
    api: &'static Api,
}

// SAFETY: an OpusDecoder is plain memory used from one thread at a time.
unsafe impl Send for Decoder {}

impl Decoder {
    pub(crate) fn new() -> Option<Decoder> {
        let api = Api::get()?;
        let mut err = 0;
        // SAFETY: valid arguments; destroyed in Drop.
        let st = unsafe { (api.opus_decoder_create)(48_000, 1, &mut err) };
        if st.is_null() || err != 0 {
            return None;
        }
        Some(Decoder { st, api })
    }

    /// Decodes one packet into `out` (mono); returns the sample count.
    pub(crate) fn decode(&mut self, packet: &[u8], out: &mut [i16; 960]) -> Option<usize> {
        // Trailing zero padding after a packet is not part of it: Opus packets carry their own
        // length in CBR mode, but the decoder needs the exact size. Strip zeros conservatively.
        let len = packet.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        if len == 0 {
            return None;
        }
        // SAFETY: `packet[..len]` is readable and `out` holds 960 samples.
        let n = unsafe {
            (self.api.opus_decode)(self.st, packet.as_ptr(), len as i32, out.as_mut_ptr(), 960, 0)
        };
        (n > 0).then_some(n as usize)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: created by opus_decoder_create.
        unsafe { (self.api.opus_decoder_destroy)(self.st) };
    }
}
