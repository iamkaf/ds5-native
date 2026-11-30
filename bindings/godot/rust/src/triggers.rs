//! Adaptive trigger effects from GDScript dictionaries.

use ds5_native::haptics::effects::triggers as presets;
use ds5_native::protocol::TriggerEffect;
use godot::prelude::*;

/// Every key a mode accepts besides `"mode"`.
fn fields(mode: &str) -> Option<&'static [&'static str]> {
    Some(match mode {
        "off" | "pistol" | "rifle" | "accelerator" | "jammed" | "wheel_slip" => &[],
        "automatic" => &["rpm"],
        "brake" => &["force"],
        "feedback" => &["start", "strength"],
        "weapon" => &["start", "end", "strength"],
        "vibration" => &["start", "amplitude", "frequency"],
        "multi_feedback" => &["strengths"],
        "slope" => &["start", "end", "start_strength", "end_strength"],
        "multi_vibration" => &["frequency", "amplitudes"],
        "bow" => &["start", "end", "strength", "snap"],
        "galloping" => &["start", "end", "first_foot", "second_foot", "frequency"],
        "machine" => &["start", "end", "amplitude_a", "amplitude_b", "frequency", "period"],
        "raw" => &["bytes"],
        _ => return None,
    })
}

/// Mode names, for the error message and the documentation.
const MODES: &str = "off, feedback, weapon, vibration, multi_feedback, slope, multi_vibration, \
bow, galloping, machine, raw, pistol, rifle, automatic, brake, accelerator, jammed, wheel_slip";

fn number(v: &Variant) -> Option<f64> {
    if let Ok(i) = v.try_to::<i64>() {
        return Some(i as f64);
    }
    v.try_to::<f64>().ok()
}

fn text(v: &Variant) -> Option<String> {
    v.try_to::<GString>()
        .map(|s| s.to_string())
        .or_else(|_| v.try_to::<StringName>().map(|s| s.to_string()))
        .ok()
}

fn list(v: &Variant) -> Option<Vec<f64>> {
    if let Ok(a) = v.try_to::<PackedByteArray>() {
        return Some(a.as_slice().iter().map(|&b| f64::from(b)).collect());
    }
    if let Ok(a) = v.try_to::<PackedInt32Array>() {
        return Some(a.as_slice().iter().map(|&b| f64::from(b)).collect());
    }
    let a = v.try_to::<VarArray>().ok()?;
    a.iter_shared().map(|e| number(&e)).collect()
}

fn byte(v: f64, key: &str) -> Result<u8, String> {
    if v.fract() == 0.0 && (0.0..=255.0).contains(&v) {
        Ok(v as u8)
    } else {
        Err(format!("'{key}' must be an integer in 0..=255, got {v}"))
    }
}

fn bytes<const N: usize>(d: &VarDictionary, key: &str) -> Result<[u8; N], String> {
    let v = d.get(key).ok_or_else(|| format!("missing '{key}'"))?;
    let items = list(&v).ok_or_else(|| format!("'{key}' must be an array of numbers"))?;
    if items.len() != N {
        return Err(format!("'{key}' must have {N} entries, got {}", items.len()));
    }
    let mut out = [0u8; N];
    for (o, v) in out.iter_mut().zip(items) {
        *o = byte(v, key)?;
    }
    Ok(out)
}

/// Parses and validates a trigger effect dictionary.
///
/// The error text names the problem; ranges are the ones `ds5_native` enforces.
pub fn parse(d: &VarDictionary) -> Result<TriggerEffect, String> {
    let mode = d
        .get("mode")
        .and_then(|v| text(&v))
        .ok_or("missing string key 'mode'")?
        .to_ascii_lowercase();
    let allowed = fields(&mode).ok_or_else(|| format!("unknown mode '{mode}' (use {MODES})"))?;
    for (k, _) in d.iter_shared() {
        let key = text(&k).ok_or("keys must be strings")?;
        if key != "mode" && !allowed.contains(&key.as_str()) {
            return Err(format!("{mode}: unknown key '{key}' (expected {allowed:?})"));
        }
    }
    let n = |key: &str| -> Result<u8, String> {
        let v = d.get(key).ok_or_else(|| format!("{mode}: missing '{key}'"))?;
        let v = number(&v).ok_or_else(|| format!("{mode}: '{key}' must be a number"))?;
        byte(v, key).map_err(|e| format!("{mode}: {e}"))
    };
    let effect = match mode.as_str() {
        "off" => TriggerEffect::Off,
        "feedback" => TriggerEffect::Feedback { start: n("start")?, strength: n("strength")? },
        "weapon" => {
            TriggerEffect::Weapon { start: n("start")?, end: n("end")?, strength: n("strength")? }
        }
        "vibration" => TriggerEffect::Vibration {
            start: n("start")?,
            amplitude: n("amplitude")?,
            frequency: n("frequency")?,
        },
        "multi_feedback" => {
            TriggerEffect::MultiFeedback(bytes(d, "strengths").map_err(|e| format!("{mode}: {e}"))?)
        }
        "slope" => TriggerEffect::Slope {
            start: n("start")?,
            end: n("end")?,
            start_strength: n("start_strength")?,
            end_strength: n("end_strength")?,
        },
        "multi_vibration" => TriggerEffect::MultiVibration {
            frequency: n("frequency")?,
            amplitude: bytes(d, "amplitudes").map_err(|e| format!("{mode}: {e}"))?,
        },
        "bow" => TriggerEffect::Bow {
            start: n("start")?,
            end: n("end")?,
            strength: n("strength")?,
            snap: n("snap")?,
        },
        "galloping" => TriggerEffect::Galloping {
            start: n("start")?,
            end: n("end")?,
            first_foot: n("first_foot")?,
            second_foot: n("second_foot")?,
            frequency: n("frequency")?,
        },
        "machine" => TriggerEffect::Machine {
            start: n("start")?,
            end: n("end")?,
            amplitude_a: n("amplitude_a")?,
            amplitude_b: n("amplitude_b")?,
            frequency: n("frequency")?,
            period: n("period")?,
        },
        "raw" => TriggerEffect::Raw(bytes(d, "bytes").map_err(|e| format!("{mode}: {e}"))?),
        "pistol" => presets::pistol(),
        "rifle" => presets::rifle(),
        "automatic" => {
            let rpm = match d.get("rpm") {
                Some(v) => number(&v).ok_or("automatic: 'rpm' must be a number")?,
                None => 600.0,
            };
            presets::automatic(rpm as f32)
        }
        "brake" => {
            let force = match d.get("force") {
                Some(v) => number(&v).ok_or("brake: 'force' must be a number")?,
                None => 6.0,
            };
            presets::brake(force.clamp(1.0, 8.0) as u8)
        }
        "accelerator" => presets::accelerator(),
        "jammed" => presets::jammed(),
        "wheel_slip" => presets::wheel_slip(),
        _ => unreachable!("fields() accepted the mode"),
    };
    effect.encode().map_err(|e| format!("{mode}: {e}"))?;
    Ok(effect)
}
