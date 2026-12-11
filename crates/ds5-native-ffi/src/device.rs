//! Device functions: controllers, hubs, speaker and microphone. Native builds only.

use std::ffi::c_int;

use ds5_native::protocol::{MuteLed, PlayerLeds, Rgb};
use ds5_native::{
    Controller, Error, HapticsPath, Hub, HubEvent, InputCursor, Model, Options, Trigger,
};

use super::*;

#[derive(Debug)]
pub struct ds5_controller(Controller);
#[derive(Debug)]
pub struct ds5_hub {
    hub: Hub,
    pending: std::sync::Mutex<std::collections::VecDeque<HubEvent>>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ds5_info {
    pub transport: u32,
    pub model: u32,
    pub mac: [u8; 6],
    pub has_mac: u8,
    pub reserved: u8,
    pub firmware: u16,
    pub haptics_path: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ds5_hub_event {
    pub kind: u32,
    pub permission_denied: u32,
    pub controller: *mut ds5_controller,
}

fn status_of(e: &Error) -> ds5_status {
    match e {
        Error::NotFound => DS5_ERR_NOT_FOUND,
        Error::PermissionDenied(_) => DS5_ERR_PERMISSION,
        Error::InvalidTriggerEffect(_) => DS5_ERR_INVALID_ARGUMENT,
        _ => DS5_ERR_IO,
    }
}

fn open(out: *mut *mut ds5_controller, options: Options) -> ds5_status {
    guard(|| {
        if out.is_null() {
            return fail(DS5_ERR_INVALID_ARGUMENT, "out is null");
        }
        let result = ds5_native::hid::enumerate()
            .map_err(Error::from)
            .and_then(|d| d.into_iter().next().ok_or(Error::NotFound))
            .and_then(|info| Controller::open_with(&info, options));
        match result {
            Ok(c) => {
                // SAFETY: `out` is a valid out pointer.
                unsafe { *out = Box::into_raw(Box::new(ds5_controller(c))) };
                DS5_OK
            }
            Err(e) => fail(status_of(&e), e.to_string()),
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_open_first(out: *mut *mut ds5_controller) -> ds5_status {
    open(out, Options::default())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_open_first_grabbed(
    out: *mut *mut ds5_controller,
) -> ds5_status {
    open(out, Options::default().grab_os_input(true))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_free(c: *mut ds5_controller) {
    if !c.is_null() {
        // SAFETY: created by Box::into_raw in this crate.
        drop(unsafe { Box::from_raw(c) });
    }
}

/// # Safety
/// `c` must be a valid handle or null.
unsafe fn ctl<'a>(c: *const ds5_controller) -> Option<&'a Controller> {
    // SAFETY: guaranteed by the caller.
    unsafe { c.as_ref() }.map(|c| &c.0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_is_connected(c: *const ds5_controller) -> c_int {
    // SAFETY: valid handle or null.
    unsafe { ctl(c) }.is_some_and(Controller::is_connected) as c_int
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_same_as(
    a: *const ds5_controller,
    b: *const ds5_controller,
) -> c_int {
    // SAFETY: both handles are valid or null.
    let (Some(a), Some(b)) = (unsafe { ctl(a) }, unsafe { ctl(b) }) else {
        return 0;
    };
    a.same_as(b) as c_int
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_info(
    c: *const ds5_controller,
    out: *mut ds5_info,
) -> ds5_status {
    guard(|| {
        // SAFETY: valid pointers or null.
        let (Some(c), Some(out)) = (unsafe { ctl(c) }, unsafe { out.as_mut() }) else {
            return fail(DS5_ERR_INVALID_ARGUMENT, "null argument");
        };
        let Some(info) = c.info() else {
            return fail(DS5_ERR_NOT_FOUND, "never connected");
        };
        *out = ds5_info {
            transport: (info.transport == ds5_native::Transport::Bluetooth) as u32,
            model: (info.model == Model::DualSenseEdge) as u32,
            mac: info.mac.map(|m| m.0).unwrap_or_default(),
            has_mac: info.mac.is_some() as u8,
            reserved: 0,
            firmware: info.firmware.as_ref().map_or(0, |f| f.update_version),
            haptics_path: match c.haptics_path() {
                HapticsPath::Bluetooth => 0,
                HapticsPath::UsbAudio => 1,
                HapticsPath::RumbleFallback => 2,
                _ => 3,
            },
        };
        DS5_OK
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_input(c: *const ds5_controller, out: *mut ds5_input) {
    // SAFETY: valid pointers or null.
    if let (Some(c), Some(out)) = (unsafe { ctl(c) }, unsafe { out.as_mut() }) {
        let cal = c.info().map(|i| i.calibration).unwrap_or_default();
        *out = to_c_input(&c.input(), &cal);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_read_inputs(
    c: *const ds5_controller,
    cursor: *mut u64,
    out: *mut ds5_input,
    cap: usize,
) -> usize {
    // SAFETY: valid pointers or null.
    let (Some(c), Some(cursor)) = (unsafe { ctl(c) }, unsafe { cursor.as_mut() }) else {
        return 0;
    };
    if *cursor == 0 {
        *cursor = c.input_cursor().to_raw();
        return 0;
    }
    if out.is_null() || cap == 0 {
        return 0;
    }
    let cal = c.info().map(|i| i.calibration).unwrap_or_default();
    let mut cur = InputCursor::from_raw(*cursor);
    let mut states = Vec::new();
    c.read_inputs(&mut cur, &mut states);
    // Return at most `cap` of the oldest states and keep the cursor on the rest.
    let n = states.len().min(cap);
    let skip = states.len() - n;
    // SAFETY: the caller provides `cap` writable ds5_input values.
    let out = unsafe { std::slice::from_raw_parts_mut(out, cap) };
    for (o, s) in out.iter_mut().zip(states.iter()) {
        *o = to_c_input(s, &cal);
    }
    *cursor = cur.to_raw() - skip as u64;
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_set_lightbar(c: *mut ds5_controller, r: u8, g: u8, b: u8) {
    // SAFETY: valid handle or null.
    if let Some(c) = unsafe { ctl(c) } {
        c.set_lightbar(Rgb::new(r, g, b));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_set_player_leds(
    c: *mut ds5_controller,
    mask: u8,
    instant: c_int,
) {
    // SAFETY: valid handle or null.
    if let Some(c) = unsafe { ctl(c) } {
        c.set_player_leds(PlayerLeds { mask, instant: instant != 0 });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_set_mute_led(c: *mut ds5_controller, mode: u8) {
    // SAFETY: valid handle or null.
    if let Some(c) = unsafe { ctl(c) } {
        c.set_mute_led(match mode {
            1 => MuteLed::On,
            2 => MuteLed::Pulse,
            _ => MuteLed::Off,
        });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_set_rumble(c: *mut ds5_controller, low: u8, high: u8) {
    // SAFETY: valid handle or null.
    if let Some(c) = unsafe { ctl(c) } {
        c.set_rumble(low, high);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_set_trigger(
    c: *mut ds5_controller,
    which: u32,
    effect: *const ds5_trigger_effect,
) -> ds5_status {
    guard(|| {
        // SAFETY: valid handle or null.
        let Some(c) = (unsafe { ctl(c) }) else {
            return fail(DS5_ERR_INVALID_ARGUMENT, "controller is null");
        };
        match checked_effect(effect) {
            Ok(e) => {
                let t = if which == 0 { Trigger::Left } else { Trigger::Right };
                match c.set_trigger(t, e) {
                    Ok(()) => DS5_OK,
                    Err(err) => fail(status_of(&err), err.to_string()),
                }
            }
            Err(s) => s,
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_set_audio(
    c: *mut ds5_controller,
    audio: *const ds5_audio_config,
) {
    // SAFETY: valid pointers or null.
    if let (Some(c), Some(a)) = (unsafe { ctl(c) }, unsafe { audio.as_ref() }) {
        c.set_audio(to_audio(a));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_haptics(c: *mut ds5_controller) -> *mut ds5_haptics {
    // SAFETY: valid handle or null.
    match unsafe { ctl(c) } {
        Some(c) => Box::into_raw(Box::new(ds5_haptics(c.haptics().clone()))),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_speaker(c: *mut ds5_controller) -> *mut ds5_haptics {
    // SAFETY: valid handle or null.
    match unsafe { ctl(c) } {
        Some(c) => Box::into_raw(Box::new(ds5_haptics(c.speaker().mixer().clone()))),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_mic_start(c: *mut ds5_controller) {
    // SAFETY: valid handle or null.
    if let Some(c) = unsafe { ctl(c) } {
        c.microphone().start();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_mic_stop(c: *mut ds5_controller) {
    // SAFETY: valid handle or null.
    if let Some(c) = unsafe { ctl(c) } {
        c.microphone().stop();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_controller_mic_read(
    c: *mut ds5_controller,
    out: *mut f32,
    cap: usize,
) -> usize {
    // SAFETY: valid handle or null.
    let Some(c) = (unsafe { ctl(c) }) else { return 0 };
    if out.is_null() {
        return 0;
    }
    // SAFETY: the caller provides `cap` floats.
    c.microphone().read(unsafe { std::slice::from_raw_parts_mut(out, cap) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_hub_new(out: *mut *mut ds5_hub) -> ds5_status {
    guard(|| {
        if out.is_null() {
            return fail(DS5_ERR_INVALID_ARGUMENT, "out is null");
        }
        // SAFETY: `out` is a valid out pointer.
        unsafe {
            *out = Box::into_raw(Box::new(ds5_hub { hub: Hub::new(), pending: Default::default() }))
        };
        DS5_OK
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_hub_free(h: *mut ds5_hub) {
    if !h.is_null() {
        // SAFETY: created by Box::into_raw in this crate.
        drop(unsafe { Box::from_raw(h) });
    }
}

fn boxed(c: Controller) -> *mut ds5_controller {
    Box::into_raw(Box::new(ds5_controller(c)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_hub_poll_event(h: *mut ds5_hub, out: *mut ds5_hub_event) -> c_int {
    // SAFETY: valid pointers or null.
    let (Some(h), Some(out)) = (unsafe { h.as_ref() }, unsafe { out.as_mut() }) else {
        return 0;
    };
    guard_or(0, || {
        let event = {
            let mut q = h.pending.lock().unwrap_or_else(|e| e.into_inner());
            q.extend(h.hub.poll_events());
            q.pop_front()
        };
        let Some(event) = event else { return 0 };
        *out = match event {
            HubEvent::Connected(c) => {
                ds5_hub_event { kind: 0, permission_denied: 0, controller: boxed(c) }
            }
            HubEvent::Reconnected(c) => {
                ds5_hub_event { kind: 1, permission_denied: 0, controller: boxed(c) }
            }
            HubEvent::Disconnected(c) => {
                ds5_hub_event { kind: 2, permission_denied: 0, controller: boxed(c) }
            }
            HubEvent::OpenFailed { permission_denied, error, .. } => {
                set_error(error);
                ds5_hub_event {
                    kind: 3,
                    permission_denied: permission_denied as u32,
                    controller: std::ptr::null_mut(),
                }
            }
            _ => return 0,
        };
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ds5_hub_connected(
    h: *mut ds5_hub,
    out: *mut *mut ds5_controller,
    cap: usize,
) -> usize {
    // SAFETY: valid handle or null.
    let Some(h) = (unsafe { h.as_ref() }) else { return 0 };
    if out.is_null() {
        return 0;
    }
    guard_or(0, || {
        let pads = h.hub.connected();
        let n = pads.len().min(cap);
        // SAFETY: the caller provides `cap` pointer slots.
        let slots = unsafe { std::slice::from_raw_parts_mut(out, cap) };
        for (slot, pad) in slots.iter_mut().zip(pads.into_iter().take(n)) {
            *slot = boxed(pad);
        }
        n
    })
}
