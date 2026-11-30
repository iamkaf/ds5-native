//! Automated hardware self-test.
//!
//! The controller measures itself: its accelerometer feels its own actuators, and its
//! microphone hears its own speaker. Put the controller down on a table and keep it still.

use std::time::{Duration, Instant};

use ds5_native::haptics::{Envelope, SourceExt, synth};
use ds5_native::protocol::InputState;
use ds5_native::{Controller, HapticsPath};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Pass,
    Fail,
    Skip,
}

pub struct Check {
    pub name: &'static str,
    pub outcome: Outcome,
    pub detail: String,
}

fn check(name: &'static str, ok: bool, detail: String) -> Check {
    Check { name, outcome: if ok { Outcome::Pass } else { Outcome::Fail }, detail }
}

fn skip(name: &'static str, detail: impl Into<String>) -> Check {
    Check { name, outcome: Outcome::Skip, detail: detail.into() }
}

/// Collects input reports for `window`, after waiting `settle`.
pub fn collect(pad: &Controller, settle: Duration, window: Duration) -> Vec<(Instant, InputState)> {
    std::thread::sleep(settle);
    let mut cursor = pad.input_cursor();
    let mut out = Vec::new();
    let mut batch = Vec::new();
    let end = Instant::now() + window;
    while Instant::now() < end {
        pad.wait_input(Duration::from_millis(20));
        batch.clear();
        pad.read_inputs(&mut cursor, &mut batch);
        let now = Instant::now();
        out.extend(batch.iter().map(|s| (now, *s)));
    }
    out
}

/// Accelerometer RMS around the mean, in milli-g.
pub fn tremor_mg(pad: &Controller, samples: &[(Instant, InputState)]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let cal = pad.info().map(|i| i.calibration).unwrap_or_default();
    let acc: Vec<[f32; 3]> = samples.iter().map(|(_, s)| cal.accel(s.accel)).collect();
    let n = acc.len() as f32;
    let mean: [f32; 3] = std::array::from_fn(|i| acc.iter().map(|a| a[i]).sum::<f32>() / n);
    let var =
        acc.iter().map(|a| (0..3).map(|i| (a[i] - mean[i]).powi(2)).sum::<f32>()).sum::<f32>() / n;
    var.sqrt() * 1000.0
}

fn vibration(pad: &Controller, play: impl FnOnce(&Controller), seconds: f32) -> f32 {
    play(pad);
    let s = collect(pad, Duration::from_millis(150), Duration::from_secs_f32(seconds));
    pad.haptics().stop_all();
    pad.set_rumble(0, 0);
    std::thread::sleep(Duration::from_millis(300));
    tremor_mg(pad, &s)
}

/// Time from `play` until the accelerometer moves clearly above rest, in milliseconds.
pub fn onset_ms(pad: &Controller, rest_mg: f32) -> Option<f32> {
    let cal = pad.info().map(|i| i.calibration).unwrap_or_default();
    let base = collect(pad, Duration::ZERO, Duration::from_millis(300));
    let n = base.len().max(1) as f32;
    let mean: [f32; 3] =
        std::array::from_fn(|i| base.iter().map(|(_, s)| cal.accel(s.accel)[i]).sum::<f32>() / n);
    let threshold = (rest_mg * 8.0).max(60.0) / 1000.0;
    let mut cursor = pad.input_cursor();
    let start = Instant::now();
    pad.haptics().play(synth::sine(60.0).duration(0.4));
    let mut batch = Vec::new();
    while start.elapsed() < Duration::from_millis(500) {
        pad.wait_input(Duration::from_millis(5));
        batch.clear();
        pad.read_inputs(&mut cursor, &mut batch);
        for s in &batch {
            let a = cal.accel(s.accel);
            let d = ((0..3).map(|i| (a[i] - mean[i]).powi(2)).sum::<f32>()).sqrt();
            if d > threshold {
                let t = start.elapsed().as_secs_f32() * 1000.0;
                std::thread::sleep(Duration::from_millis(500));
                return Some(t);
            }
        }
    }
    None
}

pub fn run(pad: &Controller) -> Vec<Check> {
    let mut checks = Vec::new();
    let info = pad.info();
    checks.push(check(
        "identity",
        info.as_ref().is_some_and(|i| i.mac.is_some() && i.firmware.is_some()),
        info.as_ref()
            .map(|i| {
                format!(
                    "{:?} over {:?}, firmware {}",
                    i.model,
                    i.transport,
                    i.firmware.as_ref().map_or("?".into(), |f| f.version_string())
                )
            })
            .unwrap_or_default(),
    ));

    // Input rate and sanity.
    let s = collect(pad, Duration::from_millis(200), Duration::from_secs(1));
    let rate = s.len();
    let full = s.iter().filter(|(_, s)| s.full).count();
    checks.push(check(
        "input reports",
        rate > 100 && full == rate,
        format!("{rate} reports/s, {full} full"),
    ));
    let (_, accel) = pad.motion();
    let g = accel.iter().map(|a| a * a).sum::<f32>().sqrt();
    checks.push(check("accelerometer", (0.8..1.2).contains(&g), format!("|a| = {g:.3} g at rest")));
    let (gyro, _) = pad.motion();
    let w = gyro.iter().map(|a| a * a).sum::<f32>().sqrt();
    checks.push(check("gyroscope", w < 5.0, format!("|ω| = {w:.2} °/s at rest")));
    let battery = pad.input().battery;
    checks.push(check(
        "battery",
        battery.percent > 0,
        format!("{}% {:?}", battery.percent, battery.state),
    ));

    // Vibration measured by the accelerometer.
    let rest = tremor_mg(pad, &s);
    let still = rest < 40.0;
    checks.push(check("at rest", still, format!("{rest:.1} mg (put the controller on a table)")));
    let path = pad.haptics_path();
    let hd = vibration(pad, |p| drop(p.haptics().play(synth::sine(60.0).gain(0.8))), 0.8);
    let hd_ok = matches!(path, HapticsPath::Bluetooth | HapticsPath::UsbAudio)
        && hd > rest * 10.0
        && hd > 100.0;
    checks.push(check(
        "HD haptics",
        hd_ok,
        format!("{hd:.0} mg at 60 Hz via {path:?} (rest {rest:.1} mg)"),
    ));
    let left =
        vibration(pad, |p| drop(p.haptics().play(synth::sine(60.0).gain(0.8).pan(-1.0))), 0.6);
    let right =
        vibration(pad, |p| drop(p.haptics().play(synth::sine(60.0).gain(0.8).pan(1.0))), 0.6);
    checks.push(check(
        "left and right actuators",
        left > rest * 5.0 && right > rest * 5.0,
        format!("left {left:.0} mg, right {right:.0} mg"),
    ));
    let texture = vibration(
        pad,
        |p| drop(p.haptics().play(synth::sine(150.0).envelope(Envelope::gate(1.0, 0.01)))),
        0.6,
    );
    checks.push(check(
        "high-frequency haptics",
        texture > rest * 3.0,
        format!("{texture:.0} mg at 150 Hz"),
    ));
    match onset_ms(pad, rest) {
        Some(ms) => {
            // Measured: about 30 ms over Bluetooth, about 90-100 ms over USB audio, where the
            // controller itself buffers the stream.
            let limit = if path == HapticsPath::UsbAudio { 150.0 } else { 60.0 };
            checks.push(check(
                "haptics latency",
                ms < limit,
                format!("{ms:.0} ms from play() to motion (limit {limit:.0} ms)"),
            ))
        }
        None => checks.push(check("haptics latency", false, "no onset detected".into())),
    }
    let rumble = vibration(pad, |p| p.set_rumble(255, 255), 0.6);
    checks.push(check("classic rumble", rumble > rest * 10.0, format!("{rumble:.0} mg")));
    let after = vibration(pad, |p| drop(p.haptics().play(synth::sine(60.0).gain(0.8))), 0.5);
    checks.push(check(
        "HD haptics after rumble",
        path == HapticsPath::RumbleFallback || after > hd * 0.5,
        format!("{after:.0} mg (must return to the HD level of {hd:.0} mg)"),
    ));

    // Speaker heard by the microphone.
    let audio = pad.audio_status();
    if audio.speaker && audio.microphone {
        let mic = pad.microphone();
        mic.start();
        std::thread::sleep(Duration::from_millis(400));
        let mut buf = vec![0.0f32; 48_000];
        mic.read(&mut buf);
        std::thread::sleep(Duration::from_millis(300));
        let n = mic.read(&mut buf);
        let quiet = rms(&buf[..n]);
        let v = pad.speaker().play(synth::sine(1000.0).gain(0.5));
        std::thread::sleep(Duration::from_millis(500));
        mic.read(&mut buf);
        std::thread::sleep(Duration::from_millis(400));
        let n = mic.read(&mut buf);
        let loud = rms(&buf[..n]);
        v.stop();
        mic.stop();
        checks.push(check(
            "speaker → microphone",
            n > 1000 && loud > quiet * 3.0 && loud > 0.005,
            format!("tone {:.1} dBFS vs quiet {:.1} dBFS ({n} samples)", db(loud), db(quiet)),
        ));
    } else {
        checks.push(skip(
            "speaker → microphone",
            audio.error.unwrap_or_else(|| "audio unavailable".into()),
        ));
    }

    let st = pad.stats();
    checks.push(check(
        "transport health",
        st.write_errors == 0 && st.input_errors == 0,
        format!(
            "{} writes, {} haptic blocks ({} late), {} write errors, {} bad input reports",
            st.output_reports, st.haptic_blocks, st.late_blocks, st.write_errors, st.input_errors
        ),
    ));
    checks
}

fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

fn db(v: f32) -> f32 {
    20.0 * v.max(1e-6).log10()
}
