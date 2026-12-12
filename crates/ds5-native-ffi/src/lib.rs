//! C ABI for ds5-native. The contract is `include/ds5_native.h`; keep the two in step.
//!
//! Every exported function is `extern "C"`, takes and returns plain data or opaque pointers,
//! and never unwinds: a panic becomes `DS5_ERR_INTERNAL` (or a no-op for functions without a
//! status) with its message in `ds5_last_error`.

#![allow(clippy::missing_safety_doc)]
#![allow(missing_docs, non_camel_case_types)]

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_int};
use std::panic::{AssertUnwindSafe, catch_unwind};

use ds5_native::Transport;
use ds5_native::haptics::effects::{self, Foot, Gun, Surface};
use ds5_native::haptics::synth::{self, Oscillator, Wave};
use ds5_native::haptics::{
    Clip, Frame, Haptics, Mixer, RenderContext, Source, SourceExt, Status, Voice,
};
use ds5_native::protocol::{
    AudioConfig, AudioOutput, Calibration, ChargeState, InputState, MicInput, MuteLed, PlayerLeds,
    Rgb, Rumble, TriggerEffect,
};
use ds5_native::session::{Poll, Session};

// ---------------------------------------------------------------------------------------------
// Errors

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ds5_status {
    DS5_OK = 0,
    DS5_ERR_NOT_FOUND = 1,
    DS5_ERR_PERMISSION = 2,
    DS5_ERR_IO = 3,
    DS5_ERR_INVALID_ARGUMENT = 4,
    DS5_ERR_UNSUPPORTED = 5,
    DS5_ERR_INTERNAL = 6,
}

use ds5_status::*;

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(msg: impl Into<String>) {
    let msg = msg.into();
    // Only native errors can contain arbitrary text (OS errors or panic payloads).
    #[cfg(not(target_family = "wasm"))]
    let msg = msg.replace('\0', " ");
    LAST_ERROR.with(|e| *e.borrow_mut() = CString::new(msg).unwrap_or_default());
}

fn fail(status: ds5_status, msg: impl Into<String>) -> ds5_status {
    set_error(msg);
    status
}

/// Runs `f`, turning a panic into `DS5_ERR_INTERNAL`.
fn guard(f: impl FnOnce() -> ds5_status) -> ds5_status {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(s) => s,
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            fail(DS5_ERR_INTERNAL, format!("internal error: {msg}"))
        }
    }
}

/// Runs `f`, returning `default` on panic.
fn guard_or<T>(default: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(default)
}

#[unsafe(no_mangle)]
pub extern "C" fn ds5_version() -> u32 {
    let v = |s: &str| s.parse::<u32>().unwrap_or(0);
    (v(env!("CARGO_PKG_VERSION_MAJOR")) << 16)
        | (v(env!("CARGO_PKG_VERSION_MINOR")) << 8)
        | v(env!("CARGO_PKG_VERSION_PATCH"))
}

#[unsafe(no_mangle)]
pub extern "C" fn ds5_last_error() -> *const c_char {
    // The pointer stays valid until the next failing call on this thread.
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

// ---------------------------------------------------------------------------------------------
// Input

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ds5_touch {
    pub active: u8,
    pub id: u8,
    pub x: u16,
    pub y: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ds5_input {
    pub left_x: u8,
    pub left_y: u8,
    pub right_x: u8,
    pub right_y: u8,
    pub l2: u8,
    pub r2: u8,
    pub counter: u8,
    pub full: u8,
    pub buttons: u32,
    pub gyro_raw: [i16; 3],
    pub accel_raw: [i16; 3],
    pub gyro_dps: [f32; 3],
    pub accel_g: [f32; 3],
    pub sensor_timestamp: u32,
    pub touches: [ds5_touch; 2],
    pub battery_percent: u8,
    pub charge_state: u8,
    pub headphones: u8,
    pub external_mic: u8,
    pub mic_muted: u8,
    pub trigger_status: [u8; 2],
    pub reserved: u8,
}

fn to_c_input(s: &InputState, cal: &Calibration) -> ds5_input {
    let touch = |t: &ds5_native::protocol::Touch| ds5_touch {
        active: t.active as u8,
        id: t.id,
        x: t.x,
        y: t.y,
    };
    ds5_input {
        left_x: s.left_stick.x,
        left_y: s.left_stick.y,
        right_x: s.right_stick.x,
        right_y: s.right_stick.y,
        l2: s.l2,
        r2: s.r2,
        counter: s.counter,
        full: s.full as u8,
        buttons: s.buttons.bits(),
        gyro_raw: s.gyro,
        accel_raw: s.accel,
        gyro_dps: cal.gyro(s.gyro),
        accel_g: cal.accel(s.accel),
        sensor_timestamp: s.sensor_timestamp,
        touches: [touch(&s.touches[0]), touch(&s.touches[1])],
        battery_percent: s.battery.percent,
        charge_state: match s.battery.state {
            ChargeState::Discharging => 0,
            ChargeState::Charging => 1,
            ChargeState::Full => 2,
            ChargeState::Error => 3,
            _ => 4,
        },
        headphones: s.headphones as u8,
        external_mic: s.external_mic as u8,
        mic_muted: s.mic_muted as u8,
        trigger_status: [s.trigger_status[0].0, s.trigger_status[1].0],
        reserved: 0,
    }
}

// ---------------------------------------------------------------------------------------------
// Triggers

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ds5_trigger_effect {
    pub mode: u32,
    pub p: [u8; 6],
    pub zones: [u8; 10],
    pub raw: [u8; 11],
    pub reserved: u8,
}

fn to_effect(e: &ds5_trigger_effect) -> Option<TriggerEffect> {
    let p = e.p;
    Some(match e.mode {
        0 => TriggerEffect::Off,
        1 => TriggerEffect::Feedback { start: p[0], strength: p[1] },
        2 => TriggerEffect::Weapon { start: p[0], end: p[1], strength: p[2] },
        3 => TriggerEffect::Vibration { start: p[0], amplitude: p[1], frequency: p[2] },
        4 => TriggerEffect::MultiFeedback(e.zones),
        5 => TriggerEffect::Slope {
            start: p[0],
            end: p[1],
            start_strength: p[2],
            end_strength: p[3],
        },
        6 => TriggerEffect::MultiVibration { frequency: p[0], amplitude: e.zones },
        7 => TriggerEffect::Bow { start: p[0], end: p[1], strength: p[2], snap: p[3] },
        8 => TriggerEffect::Galloping {
            start: p[0],
            end: p[1],
            first_foot: p[2],
            second_foot: p[3],
            frequency: p[4],
        },
        9 => TriggerEffect::Machine {
            start: p[0],
            end: p[1],
            amplitude_a: p[2],
            amplitude_b: p[3],
            frequency: p[4],
            period: p[5],
        },
        10 => TriggerEffect::Raw(e.raw),
        _ => return None,
    })
}

fn checked_effect(effect: *const ds5_trigger_effect) -> Result<TriggerEffect, ds5_status> {
    // SAFETY: the caller passes a valid pointer or null.
    let e = unsafe { effect.as_ref() }
        .ok_or_else(|| fail(DS5_ERR_INVALID_ARGUMENT, "effect is null"))?;
    let effect =
        to_effect(e).ok_or_else(|| fail(DS5_ERR_INVALID_ARGUMENT, "unknown trigger mode"))?;
    effect.encode().map_err(|err| fail(DS5_ERR_INVALID_ARGUMENT, err.to_string()))?;
    Ok(effect)
}

#[cfg_attr(not(target_family = "wasm"), unsafe(no_mangle))]
pub unsafe extern "C" fn ds5_trigger_encode(
    effect: *const ds5_trigger_effect,
    out: *mut u8,
) -> ds5_status {
    guard(|| {
        if out.is_null() {
            return fail(DS5_ERR_INVALID_ARGUMENT, "out is null");
        }
        match checked_effect(effect) {
            Ok(e) => {
                let bytes = e.encode().unwrap_or_default();
                // SAFETY: the caller provides 11 writable bytes.
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
                DS5_OK
            }
            Err(s) => s,
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Audio config

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ds5_audio_config {
    pub output: u8,
    pub mic_input: u8,
    pub headphone_volume: u8,
    pub speaker_volume: u8,
    pub mic_volume: u8,
    pub speaker_preamp: u8,
    pub mic_muted: u8,
    pub reserved: u8,
}

fn to_audio(a: &ds5_audio_config) -> AudioConfig {
    AudioConfig {
        output: match a.output {
            1 => AudioOutput::HeadphonesMonoLeft,
            2 => AudioOutput::HeadphonesAndSpeaker,
            3 => AudioOutput::Speaker,
            _ => AudioOutput::Headphones,
        },
        mic_input: match a.mic_input {
            1 => MicInput::Internal,
            2 => MicInput::External,
            _ => MicInput::Auto,
        },
        headphone_volume: a.headphone_volume,
        speaker_volume: a.speaker_volume,
        mic_volume: a.mic_volume,
        speaker_preamp: a.speaker_preamp,
        mic_muted: a.mic_muted != 0,
    }
}

#[cfg_attr(not(target_family = "wasm"), unsafe(no_mangle))]
pub unsafe extern "C" fn ds5_audio_config_default(out: *mut ds5_audio_config) {
    // SAFETY: valid out pointer or null.
    if let Some(out) = unsafe { out.as_mut() } {
        let d = AudioConfig::default();
        *out = ds5_audio_config {
            output: 0,
            mic_input: 0,
            headphone_volume: d.headphone_volume,
            speaker_volume: d.speaker_volume,
            mic_volume: d.mic_volume,
            speaker_preamp: d.speaker_preamp,
            mic_muted: 0,
            reserved: 0,
        };
    }
}

fn mute_led(mode: u8) -> MuteLed {
    match mode {
        1 => MuteLed::On,
        2 => MuteLed::Pulse,
        _ => MuteLed::Off,
    }
}

// ---------------------------------------------------------------------------------------------
// Haptics

#[derive(Debug)]
pub struct ds5_haptics(Haptics);
#[derive(Debug)]
pub struct ds5_voice(Voice);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ds5_tone {
    pub wave: u32,
    pub freq_start: f32,
    pub freq_end: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub gain: f32,
    pub pan: f32,
}

/// A gliding oscillator with an attack/hold/decay envelope.
struct Tone {
    t: ds5_tone,
    n: u64,
    phase: f32,
    noise: Option<synth::Noise>,
    one: [Frame; 1],
}

impl Source for Tone {
    fn render(&mut self, out: &mut [Frame], ctx: &RenderContext) -> Status {
        let t = self.t;
        let dt = ctx.dt();
        let total = t.attack.max(0.0) + t.hold.max(0.0) + t.decay.max(0.0);
        let k = 6.9 / t.decay.max(1e-4);
        let (gl, gr) = ((1.0 - t.pan).min(1.0) * t.gain, (1.0 + t.pan).min(1.0) * t.gain);
        let ratio = (t.freq_end.max(0.1) / t.freq_start.max(0.1)).max(1e-6);
        for (i, f) in out.iter_mut().enumerate() {
            let time = self.n as f32 * dt;
            if time >= total {
                out[i..].fill([0.0; 2]);
                return Status::Finished(i);
            }
            let env = if time < t.attack {
                time / t.attack
            } else if time < t.attack + t.hold {
                1.0
            } else {
                (-k * (time - t.attack - t.hold)).exp()
            };
            let v = match &mut self.noise {
                Some(n) => {
                    n.render(&mut self.one, ctx);
                    self.one[0][0]
                }
                None => {
                    let wave = match t.wave {
                        1 => Wave::Square,
                        2 => Wave::Triangle,
                        3 => Wave::Saw,
                        _ => Wave::Sine,
                    };
                    let freq =
                        t.freq_start.max(0.1) * ratio.powf((time / total.max(1e-4)).min(1.0));
                    let v = Oscillator::shape(wave, self.phase);
                    self.phase = (self.phase + freq * dt).fract();
                    v
                }
            };
            *f = [v * env * gl, v * env * gr];
            self.n += 1;
        }
        Status::Playing
    }
}

fn arg(args: &[f32], i: usize, default: f32) -> f32 {
    args.get(i).copied().filter(|v| v.is_finite()).unwrap_or(default)
}

fn effect_source(effect: u32, args: &[f32]) -> Option<Box<dyn Source>> {
    let gun = |v: f32| match v as u32 {
        1 => Gun::Rifle,
        2 => Gun::Shotgun,
        3 => Gun::Smg,
        4 => Gun::Sniper,
        _ => Gun::Pistol,
    };
    Some(match effect {
        0 => effects::footstep(
            Surface::ALL.get(arg(args, 0, 0.0) as usize).copied().unwrap_or(Surface::Concrete),
            if arg(args, 1, 0.0) >= 0.5 { Foot::Right } else { Foot::Left },
            arg(args, 2, 0.8),
        ),
        1 => effects::impact(arg(args, 0, 1.0)).boxed(),
        2 => effects::hit(arg(args, 0, 1.0)).boxed(),
        3 => effects::explosion(arg(args, 0, 1.0)).boxed(),
        4 => effects::gunshot(gun(arg(args, 0, 0.0))).boxed(),
        5 => effects::automatic_fire(gun(arg(args, 0, 3.0)), arg(args, 1, 900.0)).boxed(),
        6 => effects::reload().boxed(),
        7 => effects::dry_fire().boxed(),
        8 => effects::rain(arg(args, 0, 0.6)).boxed(),
        9 => effects::wind(arg(args, 0, 0.7)).boxed(),
        10 => effects::thunder().boxed(),
        11 => effects::earthquake().boxed(),
        12 => effects::engine(arg(args, 0, 1500.0)).boxed(),
        13 => effects::road(arg(args, 0, 15.0), arg(args, 1, 3.0)).boxed(),
        14 => effects::heartbeat(arg(args, 0, 70.0)).boxed(),
        15 => effects::ui_tick().boxed(),
        16 => effects::ui_confirm().boxed(),
        17 => effects::ui_error().boxed(),
        18 => effects::oscillator(
            match arg(args, 0, 0.0) as u32 {
                1 => Wave::Square,
                2 => Wave::Triangle,
                3 => Wave::Saw,
                _ => Wave::Sine,
            },
            arg(args, 1, 60.0),
        )
        .boxed(),
        _ => return None,
    })
}

fn play(h: *mut ds5_haptics, source: Box<dyn Source>, voice: *mut *mut ds5_voice) -> ds5_status {
    // SAFETY: the caller passes a valid handle or null.
    let Some(h) = (unsafe { h.as_ref() }) else {
        return fail(DS5_ERR_INVALID_ARGUMENT, "haptics is null");
    };
    let v = h.0.play_boxed(source);
    if !voice.is_null() {
        // SAFETY: `voice` is a valid out pointer.
        unsafe { *voice = Box::into_raw(Box::new(ds5_voice(v))) };
    }
    DS5_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_with_ducking(
    h: *const ds5_haptics,
    priority: i32,
    amount: f32,
    attack: f32,
    release: f32,
) -> *mut ds5_haptics {
    // SAFETY: the caller passes a valid handle or null.
    let Some(h) = (unsafe { h.as_ref() }) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(ds5_haptics(h.0.with_ducking(priority, amount, attack, release))))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_play_effect(
    h: *mut ds5_haptics,
    effect: u32,
    args: *const f32,
    nargs: usize,
    voice: *mut *mut ds5_voice,
) -> ds5_status {
    guard(|| {
        let args = if args.is_null() || nargs == 0 {
            &[][..]
        } else {
            // SAFETY: the caller provides `nargs` floats.
            unsafe { std::slice::from_raw_parts(args, nargs) }
        };
        match effect_source(effect, args) {
            Some(s) => play(h, s, voice),
            None => fail(DS5_ERR_INVALID_ARGUMENT, format!("unknown effect {effect}")),
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_play_tone(
    h: *mut ds5_haptics,
    tone: *const ds5_tone,
    voice: *mut *mut ds5_voice,
) -> ds5_status {
    guard(|| {
        // SAFETY: the caller passes a valid pointer or null.
        let Some(t) = (unsafe { tone.as_ref() }).copied() else {
            return fail(DS5_ERR_INVALID_ARGUMENT, "tone is null");
        };
        let values = [t.freq_start, t.freq_end, t.attack, t.hold, t.decay, t.gain, t.pan];
        if values.iter().any(|v| !v.is_finite()) || t.attack < 0.0 || t.hold < 0.0 || t.decay < 0.0
        {
            return fail(DS5_ERR_INVALID_ARGUMENT, "tone values must be finite and non-negative");
        }
        let noise = (t.wave == 4).then(synth::noise);
        play(h, Box::new(Tone { t, n: 0, phase: 0.0, noise, one: [[0.0; 2]] }), voice)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_play_pcm(
    h: *mut ds5_haptics,
    frames: *const f32,
    frame_count: usize,
    rate: u32,
    looped: c_int,
    voice: *mut *mut ds5_voice,
) -> ds5_status {
    guard(|| {
        if frames.is_null() || rate == 0 {
            return fail(DS5_ERR_INVALID_ARGUMENT, "frames is null or rate is zero");
        }
        // SAFETY: the caller provides `frame_count` stereo frames.
        let data = unsafe { std::slice::from_raw_parts(frames, frame_count * 2) };
        let frames: Vec<Frame> = data.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        let clip = Clip::from_frames(frames, rate);
        let source = if looped != 0 { clip.looped() } else { clip.play() };
        play(h, Box::new(source), voice)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_play_wav(
    h: *mut ds5_haptics,
    data: *const u8,
    len: usize,
    looped: c_int,
    voice: *mut *mut ds5_voice,
) -> ds5_status {
    guard(|| {
        if data.is_null() {
            return fail(DS5_ERR_INVALID_ARGUMENT, "data is null");
        }
        // SAFETY: the caller provides `len` bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        match Clip::from_wav(bytes) {
            Ok(clip) => {
                let source = if looped != 0 { clip.looped() } else { clip.play() };
                play(h, Box::new(source), voice)
            }
            Err(e) => fail(DS5_ERR_INVALID_ARGUMENT, e.to_string()),
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_stop_all(h: *mut ds5_haptics) {
    // SAFETY: valid handle or null.
    if let Some(h) = unsafe { h.as_ref() } {
        guard_or((), || h.0.stop_all());
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_set_master_gain(h: *mut ds5_haptics, gain: f32) {
    // SAFETY: valid handle or null.
    if let Some(h) = unsafe { h.as_ref() } {
        if gain.is_finite() {
            h.0.set_master_gain(gain);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_active_voices(h: *const ds5_haptics) -> usize {
    // SAFETY: valid handle or null.
    unsafe { h.as_ref() }.map_or(0, |h| h.0.active_voices())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_haptics_free(h: *mut ds5_haptics) {
    if !h.is_null() {
        // SAFETY: created by Box::into_raw in this crate.
        drop(unsafe { Box::from_raw(h) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_set_gain(v: *mut ds5_voice, gain: f32) {
    // SAFETY: valid handle or null.
    if let Some(v) = unsafe { v.as_ref() } {
        if gain.is_finite() {
            v.0.set_gain(gain);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_set_pan(v: *mut ds5_voice, pan: f32) {
    // SAFETY: valid handle or null.
    if let Some(v) = unsafe { v.as_ref() } {
        if pan.is_finite() {
            v.0.set_pan(pan);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_set_priority(v: *mut ds5_voice, priority: i32) {
    // SAFETY: valid handle or null.
    if let Some(v) = unsafe { v.as_ref() } {
        v.0.set_priority(priority);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_set_ducking(
    v: *mut ds5_voice,
    amount: f32,
    attack: f32,
    release: f32,
) {
    // SAFETY: valid handle or null.
    if let Some(v) = unsafe { v.as_ref() } {
        v.0.set_ducking(amount, attack, release);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_set_param(v: *mut ds5_voice, index: u32, value: f32) {
    // SAFETY: valid handle or null.
    if let Some(v) = unsafe { v.as_ref() } {
        if value.is_finite() {
            v.0.set_param(index as usize, value);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_stop(v: *mut ds5_voice, fade_seconds: f32) {
    // SAFETY: valid handle or null.
    if let Some(v) = unsafe { v.as_ref() } {
        v.0.stop_with_fade(if fade_seconds.is_finite() { fade_seconds } else { 0.01 });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_is_playing(v: *const ds5_voice) -> c_int {
    // SAFETY: valid handle or null.
    unsafe { v.as_ref() }.is_some_and(|v| v.0.is_playing()) as c_int
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_voice_free(v: *mut ds5_voice) {
    if !v.is_null() {
        // SAFETY: created by Box::into_raw in this crate.
        drop(unsafe { Box::from_raw(v) });
    }
}

// ---------------------------------------------------------------------------------------------
// Offline engine

#[derive(Debug)]
pub struct ds5_engine {
    haptics: Haptics,
    mixer: Mixer,
    scratch: Vec<Frame>,
}

#[unsafe(no_mangle)]
pub extern "C" fn ds5_engine_new() -> *mut ds5_engine {
    let (haptics, mixer) = Haptics::new();
    Box::into_raw(Box::new(ds5_engine { haptics, mixer, scratch: Vec::new() }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_engine_haptics(e: *mut ds5_engine) -> *mut ds5_haptics {
    // SAFETY: valid handle or null.
    match unsafe { e.as_ref() } {
        Some(e) => Box::into_raw(Box::new(ds5_haptics(e.haptics.clone()))),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_engine_render(
    e: *mut ds5_engine,
    frames: *mut f32,
    frame_count: usize,
    rate: f32,
) -> c_int {
    // SAFETY: valid handle or null.
    let Some(e) = (unsafe { e.as_mut() }) else { return 0 };
    if frames.is_null() || rate.is_nan() || rate <= 0.0 {
        return 0;
    }
    guard_or(0, || {
        e.scratch.resize(frame_count, [0.0; 2]);
        let active = e.mixer.render(&mut e.scratch, rate);
        // SAFETY: the caller provides `frame_count` stereo frames.
        let out = unsafe { std::slice::from_raw_parts_mut(frames, frame_count * 2) };
        for (o, f) in out.chunks_exact_mut(2).zip(e.scratch.iter()) {
            o[0] = f[0];
            o[1] = f[1];
        }
        active as c_int
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_engine_free(e: *mut ds5_engine) {
    if !e.is_null() {
        // SAFETY: created by Box::into_raw in this crate.
        drop(unsafe { Box::from_raw(e) });
    }
}

// ---------------------------------------------------------------------------------------------
// Session

#[derive(Debug)]
pub struct ds5_session(Session);

fn transport(t: u32) -> Transport {
    if t == 1 { Transport::Bluetooth } else { Transport::Usb }
}

#[unsafe(no_mangle)]
pub extern "C" fn ds5_session_new(t: u32) -> *mut ds5_session {
    Box::into_raw(Box::new(ds5_session(Session::new(transport(t)))))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_free(s: *mut ds5_session) {
    if !s.is_null() {
        // SAFETY: created by Box::into_raw in this crate.
        drop(unsafe { Box::from_raw(s) });
    }
}

/// # Safety
/// `ptr` must point to `len` readable bytes, or be null with `len` zero.
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        // SAFETY: guaranteed by the caller.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_handle_feature(
    s: *mut ds5_session,
    report: *const u8,
    len: usize,
) {
    // SAFETY: valid handle or null; the caller provides `len` bytes.
    if let Some(s) = unsafe { s.as_mut() } {
        // SAFETY: the caller provides `len` bytes.
        let r = unsafe { bytes(report, len) };
        guard_or((), || s.0.handle_feature(r));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_handle_input(
    s: *mut ds5_session,
    report: *const u8,
    len: usize,
) -> ds5_status {
    guard(|| {
        // SAFETY: valid handle or null.
        let Some(s) = (unsafe { s.as_mut() }) else {
            return fail(DS5_ERR_INVALID_ARGUMENT, "session is null");
        };
        // SAFETY: the caller provides `len` bytes.
        match s.0.handle_input(unsafe { bytes(report, len) }) {
            Ok(()) => DS5_OK,
            Err(e) => fail(DS5_ERR_INVALID_ARGUMENT, e.to_string()),
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_input(s: *const ds5_session, out: *mut ds5_input) {
    // SAFETY: valid handle and out pointer, or null.
    if let (Some(s), Some(out)) = (unsafe { s.as_ref() }, unsafe { out.as_mut() }) {
        *out = to_c_input(s.0.input(), s.0.calibration());
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_tick(s: *mut ds5_session) -> c_int {
    // SAFETY: valid handle or null.
    unsafe { s.as_mut() }.map_or(0, |s| guard_or(0, || s.0.tick() as c_int))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_wants_tick(s: *const ds5_session) -> c_int {
    // SAFETY: valid handle or null.
    unsafe { s.as_ref() }.is_some_and(|s| s.0.wants_tick()) as c_int
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_poll(s: *mut ds5_session, out: *mut u8, cap: usize) -> usize {
    // SAFETY: valid handle or null.
    let Some(s) = (unsafe { s.as_mut() }) else { return 0 };
    if out.is_null() || cap < 547 {
        set_error("poll needs a buffer of at least 547 bytes");
        return 0;
    }
    // SAFETY: the caller provides `cap` writable bytes.
    let buf = unsafe { std::slice::from_raw_parts_mut(out, cap) };
    guard_or(0, || match s.0.poll(buf) {
        Poll::Report(n) => n,
        Poll::Idle => 0,
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_last_block(
    s: *const ds5_session,
    out: *mut f32,
    cap: usize,
) -> usize {
    // SAFETY: valid handle or null.
    let Some(s) = (unsafe { s.as_ref() }) else { return 0 };
    if out.is_null() {
        return 0;
    }
    let block = s.0.last_block();
    let n = block.len().min(cap);
    // SAFETY: the caller provides `cap` stereo frames (2 floats each).
    let dst = unsafe { std::slice::from_raw_parts_mut(out, n * 2) };
    for (d, f) in dst.chunks_exact_mut(2).zip(block.iter()) {
        d[0] = f[0];
        d[1] = f[1];
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_haptics(s: *mut ds5_session) -> *mut ds5_haptics {
    // SAFETY: valid handle or null.
    match unsafe { s.as_ref() } {
        Some(s) => Box::into_raw(Box::new(ds5_haptics(s.0.haptics().clone()))),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_set_lightbar(s: *mut ds5_session, r: u8, g: u8, b: u8) {
    // SAFETY: valid handle or null.
    if let Some(s) = unsafe { s.as_mut() } {
        s.0.output_mut().lightbar = Some(Rgb::new(r, g, b));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_set_player_leds(
    s: *mut ds5_session,
    mask: u8,
    instant: c_int,
) {
    // SAFETY: valid handle or null.
    if let Some(s) = unsafe { s.as_mut() } {
        s.0.output_mut().player_leds = Some(PlayerLeds { mask, instant: instant != 0 });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_set_mute_led(s: *mut ds5_session, mode: u8) {
    // SAFETY: valid handle or null.
    if let Some(s) = unsafe { s.as_mut() } {
        s.0.output_mut().mute_led = Some(mute_led(mode));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_set_rumble(s: *mut ds5_session, low: u8, high: u8) {
    // SAFETY: valid handle or null.
    if let Some(s) = unsafe { s.as_mut() } {
        s.0.output_mut().rumble = Rumble { low, high };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_session_set_trigger(
    s: *mut ds5_session,
    which: u32,
    effect: *const ds5_trigger_effect,
) -> ds5_status {
    guard(|| {
        // SAFETY: valid handle or null.
        let Some(s) = (unsafe { s.as_mut() }) else {
            return fail(DS5_ERR_INVALID_ARGUMENT, "session is null");
        };
        let block = match checked_effect(effect) {
            Ok(e) => e.try_into().unwrap_or_default(),
            Err(status) => return status,
        };
        if which == 0 {
            s.0.output_mut().left_trigger = block;
        } else {
            s.0.output_mut().right_trigger = block;
        }
        DS5_OK
    })
}

#[cfg_attr(not(target_family = "wasm"), unsafe(no_mangle))]
pub unsafe extern "C" fn ds5_session_set_audio(
    s: *mut ds5_session,
    audio: *const ds5_audio_config,
) {
    // SAFETY: valid pointers or null.
    if let (Some(s), Some(a)) = (unsafe { s.as_mut() }, unsafe { audio.as_ref() }) {
        s.0.output_mut().audio = Some(to_audio(a));
    }
}

// ---------------------------------------------------------------------------------------------
// WebAssembly memory helpers (also exported natively; harmless there)

#[unsafe(no_mangle)]
pub extern "C" fn ds5_alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len.max(1)].into_boxed_slice();
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        // SAFETY: allocated by ds5_alloc with the same length.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len.max(1))) });
    }
}

#[cfg(not(target_family = "wasm"))]
mod device;
#[cfg(not(target_family = "wasm"))]
pub use device::*;

#[cfg(test)]
mod tests;
