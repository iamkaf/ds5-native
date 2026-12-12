use ds5_native::haptics::Voice;
use ds5_native::haptics::spatial::Spatial;
use godot::prelude::*;

/// A playing haptic or speaker sound. Dropping the handle does not stop it.
#[derive(GodotClass)]
#[class(base=RefCounted, no_init)]
pub struct DualSenseVoice {
    voice: Voice,
    base: Base<RefCounted>,
}

impl DualSenseVoice {
    pub fn wrap(voice: Voice) -> Gd<DualSenseVoice> {
        Gd::from_init_fn(|base| DualSenseVoice { voice, base })
    }

    pub fn place(&self, world_pos: Vector3, listener: Transform3D, near: f64, far: f64) {
        let l = listener.origin;
        let right = listener.basis.col_a();
        let s = Spatial::from_positions(
            [l.x, l.y, l.z],
            [right.x, right.y, right.z],
            [world_pos.x, world_pos.y, world_pos.z],
            near as f32,
            far as f32,
        );
        s.apply(&self.voice);
    }
}

#[godot_api]
impl DualSenseVoice {
    /// Linear gain, 1.0 as authored. Changes are smoothed.
    #[func]
    fn set_gain(&self, gain: f64) {
        if gain.is_finite() {
            self.voice.set_gain(gain as f32);
        }
    }

    /// -1 left grip only, 0 both, 1 right grip only.
    #[func]
    fn set_pan(&self, pan: f64) {
        if pan.is_finite() {
            self.voice.set_pan(pan as f32);
        }
    }

    /// Higher priorities can duck lower ones. Defaults to 0.
    #[func]
    fn set_priority(&self, priority: i32) {
        self.voice.set_priority(priority);
    }

    /// Reduce lower-priority voices by amount (0 off, 1 mute). Ramp times in seconds.
    #[func]
    fn set_ducking(&self, amount: f64, attack: f64, release: f64) {
        self.voice.set_ducking(amount as f32, attack as f32, release as f32);
    }

    /// Sets live parameter 0..=3. Effects document which they read.
    #[func]
    fn set_param(&self, index: i64, value: f64) {
        if !(0..4).contains(&index) {
            godot_error!("DualSenseVoice.set_param: index must be 0..=3, got {index}");
        } else if value.is_finite() {
            self.voice.set_param(index as usize, value as f32);
        }
    }

    /// Stops the voice, fading out over `fade` seconds.
    #[func]
    fn stop(&self, #[opt(default = 0.01)] fade: f64) {
        self.voice.stop_with_fade(if fade.is_finite() { fade as f32 } else { 0.01 });
    }

    /// Whether the voice is still queued or playing.
    #[func]
    fn is_playing(&self) -> bool {
        self.voice.is_playing()
    }

    /// Pans and attenuates the voice for a source at `world_pos` heard by `listener`.
    /// Call it every frame for a moving source.
    #[func]
    fn set_position(&self, world_pos: Vector3, listener: Transform3D, near: f64, far: f64) {
        self.place(world_pos, listener, near, far);
    }
}
