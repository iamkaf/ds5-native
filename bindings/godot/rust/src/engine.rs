//! Haptic sources by name, shared by controllers, speakers and the offline engine.

use ds5_native::haptics::effects::{self, Foot, Gun, Surface};
use ds5_native::haptics::synth::{self, Wave};
use ds5_native::haptics::{Clip, Envelope, Haptics, Source, SourceExt};
use godot::prelude::*;

use crate::voice::DualSenseVoice;

/// Library effects: name, whether they play until stopped.
pub const EFFECTS: &[(&str, bool)] = &[
    ("footstep", false),
    ("impact", false),
    ("hit", false),
    ("explosion", false),
    ("gunshot", false),
    ("automatic_fire", true),
    ("reload", false),
    ("dry_fire", false),
    ("rain", true),
    ("wind", true),
    ("thunder", false),
    ("earthquake", true),
    ("engine", true),
    ("road", true),
    ("heartbeat", true),
    ("ui_tick", false),
    ("ui_confirm", false),
    ("ui_error", false),
];

fn arg(args: &[f32], i: usize, default: f32) -> f32 {
    args.get(i).copied().filter(|v| v.is_finite()).unwrap_or(default)
}

fn gun(v: f32) -> Gun {
    match v as i64 {
        1 => Gun::Rifle,
        2 => Gun::Shotgun,
        3 => Gun::Smg,
        4 => Gun::Sniper,
        _ => Gun::Pistol,
    }
}

/// Builds a library effect. Missing or non-finite arguments take their defaults.
pub fn effect_source(name: &str, args: &[f32]) -> Option<Box<dyn Source>> {
    Some(match name {
        "footstep" => effects::footstep(
            Surface::ALL.get(arg(args, 0, 0.0) as usize).copied().unwrap_or(Surface::Concrete),
            if arg(args, 1, 0.0) >= 0.5 { Foot::Right } else { Foot::Left },
            arg(args, 2, 0.8),
        ),
        "impact" => effects::impact(arg(args, 0, 1.0)).boxed(),
        "hit" => effects::hit(arg(args, 0, 1.0)).boxed(),
        "explosion" => effects::explosion(arg(args, 0, 1.0)).boxed(),
        "gunshot" => effects::gunshot(gun(arg(args, 0, 0.0))).boxed(),
        "automatic_fire" => {
            effects::automatic_fire(gun(arg(args, 0, 3.0)), arg(args, 1, 900.0)).boxed()
        }
        "reload" => effects::reload().boxed(),
        "dry_fire" => effects::dry_fire().boxed(),
        "rain" => effects::rain(arg(args, 0, 0.6)).boxed(),
        "wind" => effects::wind(arg(args, 0, 0.7)).boxed(),
        "thunder" => effects::thunder().boxed(),
        "earthquake" => effects::earthquake().boxed(),
        "engine" => effects::engine(arg(args, 0, 1500.0)).boxed(),
        "road" => effects::road(arg(args, 0, 15.0), arg(args, 1, 3.0)).boxed(),
        "heartbeat" => effects::heartbeat(arg(args, 0, 70.0)).boxed(),
        "ui_tick" => effects::ui_tick().boxed(),
        "ui_confirm" => effects::ui_confirm().boxed(),
        "ui_error" => effects::ui_error().boxed(),
        _ => return None,
    })
}

pub fn play_effect(
    h: &Haptics,
    name: &str,
    args: &PackedFloat32Array,
) -> Option<Gd<DualSenseVoice>> {
    let Some(source) = effect_source(name, args.as_slice()) else {
        let known: Vec<&str> = EFFECTS.iter().map(|e| e.0).collect();
        godot_error!("DualSense: unknown haptic effect '{name}' (known: {})", known.join(", "));
        return None;
    };
    Some(DualSenseVoice::wrap(h.play_boxed(source)))
}

pub fn play_tone(
    h: &Haptics,
    freq: f64,
    duration: f64,
    gain: f64,
    pan: f64,
    wave: i64,
) -> Option<Gd<DualSenseVoice>> {
    let values = [freq, duration, gain, pan];
    if values.iter().any(|v| !v.is_finite()) || freq <= 0.0 || duration <= 0.0 || gain < 0.0 {
        godot_error!(
            "DualSense.play_tone: freq and duration must be positive and gain non-negative"
        );
        return None;
    }
    let wave = match wave {
        1 => Wave::Square,
        2 => Wave::Triangle,
        3 => Wave::Saw,
        _ => Wave::Sine,
    };
    let fade = (duration as f32 / 4.0).min(0.01);
    let source = synth::oscillator(wave, freq as f32)
        .envelope(Envelope::gate(duration as f32 - 2.0 * fade, fade))
        .gain(gain as f32)
        .pan(pan as f32);
    Some(DualSenseVoice::wrap(h.play(source)))
}

pub fn play_wav(h: &Haptics, wav: &PackedByteArray, looped: bool) -> Option<Gd<DualSenseVoice>> {
    match Clip::from_wav(wav.as_slice()) {
        Ok(clip) => Some(DualSenseVoice::wrap(if looped {
            h.play(clip.looped())
        } else {
            h.play(clip.play())
        })),
        Err(e) => {
            godot_error!("DualSense.play_wav: {e}");
            None
        }
    }
}

pub fn play_pcm(
    h: &Haptics,
    frames: &PackedVector2Array,
    rate: i64,
    looped: bool,
) -> Option<Gd<DualSenseVoice>> {
    if frames.is_empty() || !(1..=192_000).contains(&rate) {
        godot_error!("DualSense.play_pcm: need at least one frame and a rate in 1..=192000");
        return None;
    }
    let data: Vec<[f32; 2]> = frames.as_slice().iter().map(|v| [v.x, v.y]).collect();
    let clip = Clip::from_frames(data, rate as u32);
    Some(DualSenseVoice::wrap(if looped { h.play(clip.looped()) } else { h.play(clip.play()) }))
}

/// A reusable set of playback defaults for one mixer.
#[derive(GodotClass)]
#[class(base=RefCounted, no_init)]
pub struct DualSenseHaptics {
    haptics: Haptics,
    base: Base<RefCounted>,
}

impl DualSenseHaptics {
    pub fn wrap(haptics: Haptics) -> Gd<Self> {
        Gd::from_init_fn(|base| Self { haptics, base })
    }
}

#[godot_api]
impl DualSenseHaptics {
    /// Same arguments as `DualSense.play_effect`.
    #[func]
    fn play_effect(
        &self,
        name: GString,
        #[opt(default = &PackedFloat32Array::new())] args: PackedFloat32Array,
    ) -> Option<Gd<DualSenseVoice>> {
        play_effect(&self.haptics, &name.to_string(), &args)
    }

    #[func]
    fn play_tone(
        &self,
        frequency: f64,
        duration: f64,
        #[opt(default = 0.8)] gain: f64,
        #[opt(default = 0.0)] pan: f64,
        #[opt(default = 0)] wave: i64,
    ) -> Option<Gd<DualSenseVoice>> {
        play_tone(&self.haptics, frequency, duration, gain, pan, wave)
    }

    #[func]
    fn play_wav(
        &self,
        wav: PackedByteArray,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        play_wav(&self.haptics, &wav, looped)
    }

    #[func]
    fn play_pcm(
        &self,
        frames: PackedVector2Array,
        rate: i64,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        play_pcm(&self.haptics, &frames, rate, looped)
    }
}
