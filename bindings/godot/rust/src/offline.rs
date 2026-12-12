use ds5_native::haptics::{Frame, Haptics, Mixer};
use godot::classes::IRefCounted;
use godot::prelude::*;

use crate::engine;
use crate::voice::DualSenseVoice;

/// The haptics engine without a controller: play effects and render the result to samples,
/// for previews, tests or baking assets.
#[derive(GodotClass)]
#[class(base=RefCounted)]
pub struct DualSenseOfflineEngine {
    haptics: Haptics,
    mixer: Mixer,
    base: Base<RefCounted>,
}

impl DualSenseOfflineEngine {
    fn render_frames(
        &mut self,
        seconds: f64,
        rate: i64,
        stop_when_idle: bool,
    ) -> PackedVector2Array {
        if !(1..=192_000).contains(&rate) || !seconds.is_finite() || seconds < 0.0 {
            godot_error!("DualSenseOfflineEngine: need a rate in 1..=192000 and seconds >= 0");
            return PackedVector2Array::new();
        }
        let total = (seconds * rate as f64) as usize;
        let mut out: Vec<Vector2> = Vec::with_capacity(total);
        let mut block: [Frame; 32] = [[0.0; 2]; 32];
        while out.len() < total {
            let n = block.len().min(total - out.len());
            let active = self.mixer.render(&mut block[..n], rate as f32);
            out.extend(block[..n].iter().map(|f| Vector2::new(f[0], f[1])));
            if stop_when_idle && !active {
                break;
            }
        }
        PackedVector2Array::from(out)
    }
}

#[godot_api]
impl IRefCounted for DualSenseOfflineEngine {
    fn init(base: Base<RefCounted>) -> Self {
        let (haptics, mixer) = Haptics::new();
        DualSenseOfflineEngine { haptics, mixer, base }
    }
}

#[godot_api]
impl DualSenseOfflineEngine {
    /// Play with priority and ducking from the first frame. Times are in seconds.
    #[func]
    fn with_ducking(
        &self,
        priority: i32,
        amount: f64,
        attack: f64,
        release: f64,
    ) -> Gd<engine::DualSenseHaptics> {
        engine::DualSenseHaptics::wrap(self.haptics.with_ducking(
            priority,
            amount as f32,
            attack as f32,
            release as f32,
        ))
    }

    /// Same arguments as `DualSense.play_effect`.
    #[func]
    fn play_effect(
        &self,
        name: GString,
        #[opt(default = &PackedFloat32Array::new())] args: PackedFloat32Array,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_effect(&self.haptics, &name.to_string(), &args)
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
        engine::play_tone(&self.haptics, frequency, duration, gain, pan, wave)
    }

    #[func]
    fn play_wav(
        &self,
        wav: PackedByteArray,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_wav(&self.haptics, &wav, looped)
    }

    #[func]
    fn play_pcm(
        &self,
        frames: PackedVector2Array,
        rate: i64,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_pcm(&self.haptics, &frames, rate, looped)
    }

    #[func]
    fn stop_all(&self) {
        self.haptics.stop_all();
    }

    #[func]
    fn set_gain(&self, gain: f64) {
        if gain.is_finite() {
            self.haptics.set_master_gain(gain as f32);
        }
    }

    /// Voices playing or queued.
    #[func]
    fn get_active_voices(&self) -> i64 {
        self.haptics.active_voices() as i64
    }

    /// Renders exactly `seconds` at `rate` Hz (3000 is the Bluetooth rate, 48000 the USB one):
    /// x is the left grip, y the right grip. Advances the voices.
    #[func]
    fn render(&mut self, seconds: f64, #[opt(default = 3000)] rate: i64) -> PackedVector2Array {
        self.render_frames(seconds, rate, false)
    }

    /// Like `render`, but stops early once every voice has finished. Continuous effects run
    /// for the full `max_seconds`.
    #[func]
    fn render_until_idle(
        &mut self,
        max_seconds: f64,
        #[opt(default = 3000)] rate: i64,
    ) -> PackedVector2Array {
        self.render_frames(max_seconds, rate, true)
    }
}
