//! ABI tests that need no controller.

use super::*;

#[test]
fn version_matches_the_crate() {
    assert_eq!(ds5_version() >> 16, env!("CARGO_PKG_VERSION_MAJOR").parse::<u32>().unwrap());
}

#[test]
fn engine_renders_library_effects() {
    let e = ds5_engine_new();
    // SAFETY: handles come from this crate and are freed below.
    unsafe {
        let h = ds5_engine_haptics(e);
        let mut v = std::ptr::null_mut();
        let args = [4.0f32, 1.0, 1.0]; // gravel, right foot, full weight
        assert_eq!(ds5_haptics_play_effect(h, 0, args.as_ptr(), args.len(), &mut v), DS5_OK);
        assert_eq!(ds5_voice_is_playing(v), 1);
        let mut buf = vec![0f32; 3000 * 2];
        ds5_engine_render(e, buf.as_mut_ptr(), 3000, 3000.0);
        let (l, r) = buf
            .chunks_exact(2)
            .fold((0.0f32, 0.0f32), |(l, r), f| (l + f[0].abs(), r + f[1].abs()));
        assert!(r > l, "right foot should be felt more on the right: {l} {r}");
        assert_eq!(ds5_voice_is_playing(v), 0);
        assert_eq!(
            ds5_haptics_play_effect(h, 999, std::ptr::null(), 0, std::ptr::null_mut()),
            DS5_ERR_INVALID_ARGUMENT
        );
        assert!(!std::ffi::CStr::from_ptr(ds5_last_error()).to_bytes().is_empty());
        ds5_voice_free(v);
        ds5_haptics_free(h);
        ds5_engine_free(e);
    }
}

#[test]
fn tones_and_pcm() {
    let e = ds5_engine_new();
    // SAFETY: as above.
    unsafe {
        let h = ds5_engine_haptics(e);
        let tone = ds5_tone {
            wave: 0,
            freq_start: 60.0,
            freq_end: 60.0,
            attack: 0.0,
            hold: 0.1,
            decay: 0.0,
            gain: 0.5,
            pan: -1.0,
        };
        assert_eq!(ds5_haptics_play_tone(h, &tone, std::ptr::null_mut()), DS5_OK);
        let mut buf = vec![0f32; 300 * 2];
        assert_eq!(ds5_engine_render(e, buf.as_mut_ptr(), 300, 3000.0), 1);
        assert!(buf.chunks_exact(2).all(|f| f[1] == 0.0));
        assert!(buf.chunks_exact(2).any(|f| f[0] > 0.4));
        let bad = ds5_tone { decay: f32::NAN, ..tone };
        assert_eq!(ds5_haptics_play_tone(h, &bad, std::ptr::null_mut()), DS5_ERR_INVALID_ARGUMENT);
        let pcm = [0.25f32, -0.25, 0.25, -0.25];
        assert_eq!(ds5_haptics_play_pcm(h, pcm.as_ptr(), 2, 1000, 0, std::ptr::null_mut()), DS5_OK);
        ds5_haptics_free(h);
        ds5_engine_free(e);
    }
}

#[test]
fn session_round_trip() {
    let s = ds5_session_new(1);
    // SAFETY: as above.
    unsafe {
        let mut buf = vec![0u8; 547];
        // Initial state report, then nothing.
        assert_eq!(ds5_session_poll(s, buf.as_mut_ptr(), buf.len()), 78);
        assert_eq!(buf[0], 0x31);
        assert_eq!(ds5_session_poll(s, buf.as_mut_ptr(), buf.len()), 0);
        let eff = ds5_trigger_effect { mode: 2, p: [4, 6, 6, 0, 0, 0], ..Default::default() };
        assert_eq!(ds5_session_set_trigger(s, 1, &eff), DS5_OK);
        assert_eq!(ds5_session_poll(s, buf.as_mut_ptr(), buf.len()), 78);
        assert_eq!(buf[3 + 10], 0x25);
        let h = ds5_session_haptics(s);
        ds5_haptics_play_effect(h, 15, std::ptr::null(), 0, std::ptr::null_mut());
        assert_eq!(ds5_session_wants_tick(s), 1);
        assert_eq!(ds5_session_tick(s), 1);
        assert_eq!(ds5_session_poll(s, buf.as_mut_ptr(), buf.len()), 142);
        assert_eq!(buf[0], 0x32);
        // Too small a buffer is refused.
        assert_eq!(ds5_session_poll(s, buf.as_mut_ptr(), 10), 0);
        let mut input = ds5_input::default();
        ds5_session_input(s, &mut input);
        assert_eq!(input.left_x, 128);
        ds5_haptics_free(h);
        ds5_session_free(s);
    }
}

#[test]
fn trigger_encoding_validates() {
    let mut out = [0u8; 11];
    let ok = ds5_trigger_effect { mode: 1, p: [3, 8, 0, 0, 0, 0], ..Default::default() };
    let bad = ds5_trigger_effect { mode: 1, p: [30, 8, 0, 0, 0, 0], ..Default::default() };
    // SAFETY: valid pointers.
    unsafe {
        assert_eq!(ds5_trigger_encode(&ok, out.as_mut_ptr()), DS5_OK);
        assert_eq!(out[0], 0x21);
        assert_eq!(ds5_trigger_encode(&bad, out.as_mut_ptr()), DS5_ERR_INVALID_ARGUMENT);
        assert_eq!(
            ds5_trigger_encode(std::ptr::null(), out.as_mut_ptr()),
            DS5_ERR_INVALID_ARGUMENT
        );
    }
}

#[test]
fn null_handles_are_harmless() {
    // SAFETY: every function accepts null handles.
    unsafe {
        ds5_haptics_free(std::ptr::null_mut());
        ds5_voice_set_gain(std::ptr::null_mut(), 1.0);
        ds5_session_free(std::ptr::null_mut());
        assert_eq!(ds5_session_tick(std::ptr::null_mut()), 0);
        assert_eq!(ds5_engine_render(std::ptr::null_mut(), std::ptr::null_mut(), 0, 3000.0), 0);
    }
}

#[test]
fn struct_layouts_match_the_header() {
    use std::mem::{offset_of, size_of};
    // These sizes and offsets are relied on by the JavaScript and C# bindings.
    assert_eq!(size_of::<ds5_touch>(), 6);
    assert_eq!(size_of::<ds5_input>(), 72);
    assert_eq!(offset_of!(ds5_input, buttons), 8);
    assert_eq!(offset_of!(ds5_input, gyro_raw), 12);
    assert_eq!(offset_of!(ds5_input, accel_raw), 18);
    assert_eq!(offset_of!(ds5_input, gyro_dps), 24);
    assert_eq!(offset_of!(ds5_input, accel_g), 36);
    assert_eq!(offset_of!(ds5_input, sensor_timestamp), 48);
    assert_eq!(offset_of!(ds5_input, touches), 52);
    assert_eq!(offset_of!(ds5_input, battery_percent), 64);
    assert_eq!(offset_of!(ds5_input, trigger_status), 69);
    assert_eq!(size_of::<ds5_trigger_effect>(), 32);
    assert_eq!(offset_of!(ds5_trigger_effect, p), 4);
    assert_eq!(offset_of!(ds5_trigger_effect, zones), 10);
    assert_eq!(offset_of!(ds5_trigger_effect, raw), 20);
    assert_eq!(size_of::<ds5_tone>(), 32);
    assert_eq!(size_of::<ds5_audio_config>(), 8);
}
