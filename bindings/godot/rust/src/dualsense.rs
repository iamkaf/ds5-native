use ds5_native::protocol::{Buttons, ChargeState, MuteLed, PlayerLeds, Rgb};
use ds5_native::{Controller, Error, Haptics, HapticsPath, Transport, Trigger};
use godot::prelude::*;

use crate::voice::DualSenseVoice;
use crate::{engine, triggers};

/// One DualSense: input, lights, adaptive triggers, haptics and speaker.
///
/// Get one from `DualSenseHub` or `DualSense.open_first()`. The handle stays valid when the
/// controller disconnects; output sent meanwhile is applied on reconnection.
#[derive(GodotClass)]
#[class(base=RefCounted, no_init)]
pub struct DualSense {
    pad: Controller,
    base: Base<RefCounted>,
}

impl DualSense {
    pub fn wrap(pad: Controller) -> Gd<DualSense> {
        Gd::from_init_fn(|base| DualSense { pad, base })
    }

    fn side(side: i64) -> Option<Trigger> {
        match side {
            0 => Some(Trigger::Left),
            1 => Some(Trigger::Right),
            _ => {
                godot_error!(
                    "DualSense: trigger side must be TRIGGER_LEFT (0) or TRIGGER_RIGHT (1)"
                );
                None
            }
        }
    }
}

fn unit_to_u8(v: f64) -> u8 {
    if v.is_finite() { (v.clamp(0.0, 1.0) * 255.0).round() as u8 } else { 0 }
}

fn channel(v: f32) -> u8 {
    unit_to_u8(f64::from(v))
}

#[godot_api]
impl DualSense {
    // Buttons: bit masks, to combine with `|` and test against `get_buttons()`.
    #[constant]
    const BUTTON_SQUARE: i64 = Buttons::SQUARE.bits() as i64;
    #[constant]
    const BUTTON_CROSS: i64 = Buttons::CROSS.bits() as i64;
    #[constant]
    const BUTTON_CIRCLE: i64 = Buttons::CIRCLE.bits() as i64;
    #[constant]
    const BUTTON_TRIANGLE: i64 = Buttons::TRIANGLE.bits() as i64;
    #[constant]
    const BUTTON_L1: i64 = Buttons::L1.bits() as i64;
    #[constant]
    const BUTTON_R1: i64 = Buttons::R1.bits() as i64;
    #[constant]
    const BUTTON_L2: i64 = Buttons::L2.bits() as i64;
    #[constant]
    const BUTTON_R2: i64 = Buttons::R2.bits() as i64;
    #[constant]
    const BUTTON_CREATE: i64 = Buttons::CREATE.bits() as i64;
    #[constant]
    const BUTTON_OPTIONS: i64 = Buttons::OPTIONS.bits() as i64;
    #[constant]
    const BUTTON_L3: i64 = Buttons::L3.bits() as i64;
    #[constant]
    const BUTTON_R3: i64 = Buttons::R3.bits() as i64;
    #[constant]
    const BUTTON_PS: i64 = Buttons::PS.bits() as i64;
    #[constant]
    const BUTTON_TOUCHPAD: i64 = Buttons::TOUCHPAD.bits() as i64;
    #[constant]
    const BUTTON_MUTE: i64 = Buttons::MUTE.bits() as i64;
    #[constant]
    const BUTTON_UP: i64 = Buttons::UP.bits() as i64;
    #[constant]
    const BUTTON_RIGHT: i64 = Buttons::RIGHT.bits() as i64;
    #[constant]
    const BUTTON_DOWN: i64 = Buttons::DOWN.bits() as i64;
    #[constant]
    const BUTTON_LEFT: i64 = Buttons::LEFT.bits() as i64;
    #[constant]
    const BUTTON_EDGE_FN_LEFT: i64 = Buttons::EDGE_FN_LEFT.bits() as i64;
    #[constant]
    const BUTTON_EDGE_FN_RIGHT: i64 = Buttons::EDGE_FN_RIGHT.bits() as i64;
    #[constant]
    const BUTTON_EDGE_PADDLE_LEFT: i64 = Buttons::EDGE_PADDLE_LEFT.bits() as i64;
    #[constant]
    const BUTTON_EDGE_PADDLE_RIGHT: i64 = Buttons::EDGE_PADDLE_RIGHT.bits() as i64;

    #[constant]
    const TRIGGER_LEFT: i64 = 0;
    #[constant]
    const TRIGGER_RIGHT: i64 = 1;

    #[constant]
    const TRANSPORT_USB: i64 = 0;
    #[constant]
    const TRANSPORT_BLUETOOTH: i64 = 1;

    #[constant]
    const MUTE_OFF: i64 = 0;
    #[constant]
    const MUTE_ON: i64 = 1;
    #[constant]
    const MUTE_PULSE: i64 = 2;

    // Arguments for the "footstep" effect (surface, foot) and the gun effects.
    #[constant]
    const SURFACE_CONCRETE: i64 = 0;
    #[constant]
    const SURFACE_WOOD: i64 = 1;
    #[constant]
    const SURFACE_METAL: i64 = 2;
    #[constant]
    const SURFACE_GRASS: i64 = 3;
    #[constant]
    const SURFACE_GRAVEL: i64 = 4;
    #[constant]
    const SURFACE_SAND: i64 = 5;
    #[constant]
    const SURFACE_SNOW: i64 = 6;
    #[constant]
    const SURFACE_WATER: i64 = 7;
    #[constant]
    const SURFACE_MUD: i64 = 8;
    #[constant]
    const SURFACE_ICE: i64 = 9;
    #[constant]
    const SURFACE_GLASS: i64 = 10;
    #[constant]
    const SURFACE_LEAVES: i64 = 11;
    #[constant]
    const SURFACE_DRY_SOIL: i64 = 12;
    #[constant]
    const FOOT_LEFT: i64 = 0;
    #[constant]
    const FOOT_RIGHT: i64 = 1;
    #[constant]
    const GUN_PISTOL: i64 = 0;
    #[constant]
    const GUN_RIFLE: i64 = 1;
    #[constant]
    const GUN_SHOTGUN: i64 = 2;
    #[constant]
    const GUN_SMG: i64 = 3;
    #[constant]
    const GUN_SNIPER: i64 = 4;

    // Waves for `play_tone`.
    #[constant]
    const WAVE_SINE: i64 = 0;
    #[constant]
    const WAVE_SQUARE: i64 = 1;
    #[constant]
    const WAVE_TRIANGLE: i64 = 2;
    #[constant]
    const WAVE_SAW: i64 = 3;

    /// Opens the first DualSense found. Returns null (and logs why) if there is none.
    /// Games should prefer `DualSenseHub`, which handles hotplug.
    #[func]
    fn open_first() -> Option<Gd<DualSense>> {
        match Controller::open_first() {
            Ok(pad) => Some(DualSense::wrap(pad)),
            Err(Error::NotFound) => {
                godot_warn!("DualSense.open_first: no DualSense found");
                None
            }
            Err(e) => {
                godot_error!("DualSense.open_first: {e}");
                None
            }
        }
    }

    /// Names of the haptic effects `play_effect` accepts.
    #[func]
    fn effect_names() -> PackedStringArray {
        engine::EFFECTS.iter().map(|e| GString::from(e.0)).collect()
    }

    /// Whether the named effect plays until stopped (rain, engine, ...) rather than finishing.
    #[func]
    fn effect_is_continuous(name: GString) -> bool {
        let name = name.to_string();
        engine::EFFECTS.iter().any(|e| e.0 == name && e.1)
    }

    /// Checks a trigger dictionary without a controller. Returns "" if it is valid, otherwise
    /// the reason it is not.
    #[func]
    fn trigger_error(effect: VarDictionary) -> GString {
        match triggers::parse(&effect) {
            Ok(_) => GString::new(),
            Err(e) => GString::from(&e),
        }
    }

    /// The 11-byte block sent to the controller for a trigger dictionary. Empty (and an
    /// error is logged) if the dictionary is invalid.
    #[func]
    fn encode_trigger(effect: VarDictionary) -> PackedByteArray {
        match triggers::parse(&effect).and_then(|e| e.encode().map_err(|e| e.to_string())) {
            Ok(block) => PackedByteArray::from(block.as_slice()),
            Err(e) => {
                godot_error!("DualSense.encode_trigger: {e}");
                PackedByteArray::new()
            }
        }
    }

    // ---- Status ---------------------------------------------------------------------------

    #[func]
    fn is_connected(&self) -> bool {
        self.pad.is_connected()
    }

    /// TRANSPORT_USB or TRANSPORT_BLUETOOTH, or -1 if the controller was never seen.
    #[func]
    fn get_transport(&self) -> i64 {
        match self.pad.info().map(|i| i.transport) {
            Some(Transport::Usb) => 0,
            Some(Transport::Bluetooth) => 1,
            None => -1,
        }
    }

    /// "DualSense" or "DualSense Edge"; "" before first connection.
    #[func]
    fn get_model(&self) -> GString {
        match self.pad.info().map(|i| i.model) {
            Some(ds5_native::Model::DualSense) => "DualSense".into(),
            Some(ds5_native::Model::DualSenseEdge) => "DualSense Edge".into(),
            None => GString::new(),
        }
    }

    /// Firmware update version such as "06.30"; "" if unknown.
    #[func]
    fn get_firmware(&self) -> GString {
        self.pad
            .info()
            .and_then(|i| i.firmware)
            .map(|f| GString::from(&f.version_string()))
            .unwrap_or_default()
    }

    /// Bluetooth address, the controller's stable identity; "" if unknown.
    #[func]
    fn get_mac(&self) -> GString {
        self.pad.mac().map(|m| GString::from(&m.to_string())).unwrap_or_default()
    }

    /// "bluetooth", "usb_audio", "rumble_fallback" or "none": how haptics reach the grips.
    #[func]
    fn get_haptics_path(&self) -> GString {
        match self.pad.haptics_path() {
            HapticsPath::Bluetooth => "bluetooth",
            HapticsPath::UsbAudio => "usb_audio",
            HapticsPath::RumbleFallback => "rumble_fallback",
            HapticsPath::None => "none",
            _ => "unknown",
        }
        .into()
    }

    // ---- Input ----------------------------------------------------------------------------

    /// Left stick, -1..1 on both axes, y positive down. No dead zone is applied.
    #[func]
    fn get_left_stick(&self) -> Vector2 {
        let (x, y) = self.pad.input().left_stick.normalized();
        Vector2::new(x, y)
    }

    /// Right stick, like `get_left_stick`.
    #[func]
    fn get_right_stick(&self) -> Vector2 {
        let (x, y) = self.pad.input().right_stick.normalized();
        Vector2::new(x, y)
    }

    /// Left trigger, 0..1.
    #[func]
    fn get_l2(&self) -> f64 {
        f64::from(self.pad.input().l2) / 255.0
    }

    /// Right trigger, 0..1.
    #[func]
    fn get_r2(&self) -> f64 {
        f64::from(self.pad.input().r2) / 255.0
    }

    /// Pressed buttons as a bit mask of the BUTTON_* constants.
    #[func]
    fn get_buttons(&self) -> i64 {
        i64::from(self.pad.input().buttons.bits())
    }

    /// Whether every button in the BUTTON_* mask is pressed.
    #[func]
    fn is_pressed(&self, button: i64) -> bool {
        let mask = i64::from(self.pad.input().buttons.bits());
        button != 0 && mask & button == button
    }

    /// Angular velocity in degrees per second (pitch, yaw, roll).
    #[func]
    fn get_gyro(&self) -> Vector3 {
        let [x, y, z] = self.pad.motion().0;
        Vector3::new(x, y, z)
    }

    /// Acceleration in g (x, y, z).
    #[func]
    fn get_accel(&self) -> Vector3 {
        let [x, y, z] = self.pad.motion().1;
        Vector3::new(x, y, z)
    }

    /// Fingers on the touchpad: an Array of Dictionaries with `id` (increments per touch) and
    /// `position` (Vector2, 0..1 from the top left).
    #[func]
    fn get_touches(&self) -> VarArray {
        use ds5_native::protocol::input::{TOUCHPAD_HEIGHT, TOUCHPAD_WIDTH};
        let mut out = VarArray::new();
        for t in self.pad.input().touches.iter().filter(|t| t.active) {
            let position = Vector2::new(
                f32::from(t.x) / f32::from(TOUCHPAD_WIDTH),
                f32::from(t.y) / f32::from(TOUCHPAD_HEIGHT),
            );
            out.push(&vdict! { "id" => i64::from(t.id), "position" => position }.to_variant());
        }
        out
    }

    /// Battery as a VarDictionary: `percent` (0..100), `state` ("discharging", "charging", "full",
    /// "error" or "unknown") and `charging` (bool).
    #[func]
    fn get_battery(&self) -> VarDictionary {
        let b = self.pad.input().battery;
        let state = match b.state {
            ChargeState::Discharging => "discharging",
            ChargeState::Charging => "charging",
            ChargeState::Full => "full",
            ChargeState::Error => "error",
            _ => "unknown",
        };
        vdict! {
            "percent" => i64::from(b.percent),
            "state" => state,
            "charging" => b.state == ChargeState::Charging,
        }
    }

    // ---- Output ---------------------------------------------------------------------------

    #[func]
    fn set_lightbar(&self, color: Color) {
        self.pad.set_lightbar(Rgb::new(channel(color.r), channel(color.g), channel(color.b)));
    }

    /// Lights the five player LEDs from a bit mask: bit 0 is the leftmost LED.
    #[func]
    fn set_player_leds(&self, mask: i64) {
        if !(0..=0b11111).contains(&mask) {
            godot_error!("DualSense.set_player_leds: mask must be 0..=31, got {mask}");
            return;
        }
        self.pad.set_player_leds(PlayerLeds { mask: mask as u8, instant: false });
    }

    /// Shows the PlayStation pattern for player 1..4; anything else turns the LEDs off.
    #[func]
    fn set_player_number(&self, player: i64) {
        self.pad.set_player_leds(PlayerLeds::player(player.clamp(0, 255) as u8));
    }

    /// MUTE_OFF, MUTE_ON or MUTE_PULSE.
    #[func]
    fn set_mute_led(&self, mode: i64) {
        let led = match mode {
            0 => MuteLed::Off,
            1 => MuteLed::On,
            2 => MuteLed::Pulse,
            _ => {
                godot_error!(
                    "DualSense.set_mute_led: mode must be MUTE_OFF, MUTE_ON or MUTE_PULSE"
                );
                return;
            }
        };
        self.pad.set_mute_led(led);
    }

    /// Conventional rumble, 0..1 per motor. While non-zero, HD haptics are muted.
    #[func]
    fn set_rumble(&self, low: f64, high: f64) {
        self.pad.set_rumble(unit_to_u8(low), unit_to_u8(high));
    }

    /// Sets an adaptive trigger effect from a dictionary, for example
    /// `{"mode": "weapon", "start": 4, "end": 6, "strength": 6}`. Returns false and logs the
    /// reason if the dictionary is invalid. See the docs for every mode.
    #[func]
    fn set_trigger(&self, side: i64, effect: VarDictionary) -> bool {
        let Some(side) = Self::side(side) else { return false };
        let effect = match triggers::parse(&effect) {
            Ok(e) => e,
            Err(e) => {
                godot_error!("DualSense.set_trigger: {e}");
                return false;
            }
        };
        match self.pad.set_trigger(side, effect) {
            Ok(()) => true,
            Err(e) => {
                godot_error!("DualSense.set_trigger: {e}");
                false
            }
        }
    }

    // ---- Haptics --------------------------------------------------------------------------

    /// Plays a library effect (see `effect_names()`) on the grips. `args` are the effect's
    /// Play with priority and ducking from the first frame. Times are in seconds.
    #[func]
    fn with_ducking(
        &self,
        priority: i32,
        amount: f64,
        attack: f64,
        release: f64,
    ) -> Gd<engine::DualSenseHaptics> {
        engine::DualSenseHaptics::wrap(self.pad.haptics().with_ducking(
            priority,
            amount as f32,
            attack as f32,
            release as f32,
        ))
    }

    /// positional arguments; missing ones take defaults. Returns null for an unknown name.
    #[func]
    fn play_effect(
        &self,
        name: GString,
        #[opt(default = &PackedFloat32Array::new())] args: PackedFloat32Array,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_effect(self.pad.haptics(), &name.to_string(), &args)
    }

    /// Like `play_effect`, panned and attenuated for a source at `world_pos` heard by
    /// `listener`: full strength within `near`, silent beyond `far`. Steer a moving source with
    /// `DualSenseVoice.set_position`.
    #[func]
    fn play_effect_at(
        &self,
        name: GString,
        args: PackedFloat32Array,
        world_pos: Vector3,
        listener: Transform3D,
        near: f64,
        far: f64,
    ) -> Option<Gd<DualSenseVoice>> {
        if !(near.is_finite() && far.is_finite() && near > 0.0 && far > near) {
            godot_error!("DualSense.play_effect_at: need 0 < near < far");
            return None;
        }
        // Place the voice before it first plays: it starts with unit gain otherwise.
        let h = self.pad.haptics();
        let source = engine::effect_source(&name.to_string(), args.as_slice());
        let Some(source) = source else {
            return engine::play_effect(h, &name.to_string(), &args);
        };
        let voice = DualSenseVoice::wrap(h.play_boxed(source));
        voice.bind().place(world_pos, listener, near, far);
        Some(voice)
    }

    /// A shaped tone of `frequency` Hz for `duration` seconds. `wave` is a WAVE_* constant.
    #[func]
    fn play_tone(
        &self,
        frequency: f64,
        duration: f64,
        #[opt(default = 0.8)] gain: f64,
        #[opt(default = 0.0)] pan: f64,
        #[opt(default = 0)] wave: i64,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_tone(self.pad.haptics(), frequency, duration, gain, pan, wave)
    }

    /// Plays a WAV file's bytes (8/16/24/32-bit PCM or float; mono, stereo or 4-channel).
    #[func]
    fn play_wav(
        &self,
        wav: PackedByteArray,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_wav(self.pad.haptics(), &wav, looped)
    }

    /// Plays stereo frames (x = left grip, y = right grip, -1..1) sampled at `rate` Hz.
    #[func]
    fn play_pcm(
        &self,
        frames: PackedVector2Array,
        rate: i64,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_pcm(self.pad.haptics(), &frames, rate, looped)
    }

    #[func]
    fn stop_all_haptics(&self) {
        self.pad.haptics().stop_all();
    }

    /// Master intensity for all haptics, linear; 1.0 is full. For a player-facing setting.
    #[func]
    fn set_haptics_gain(&self, gain: f64) {
        if gain.is_finite() {
            self.pad.haptics().set_master_gain(gain as f32);
        }
    }

    #[func]
    fn get_haptics_gain(&self) -> f64 {
        f64::from(self.pad.haptics().master_gain())
    }

    // ---- Speaker --------------------------------------------------------------------------

    /// Plays a tone through the controller's speaker (or headphone jack).
    #[func]
    fn play_sound_tone(
        &self,
        frequency: f64,
        duration: f64,
        #[opt(default = 0.5)] gain: f64,
        #[opt(default = 0)] wave: i64,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_tone(self.speaker(), frequency, duration, gain, 0.0, wave)
    }

    /// Plays a WAV file's bytes through the speaker.
    #[func]
    fn play_sound_wav(
        &self,
        wav: PackedByteArray,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_wav(self.speaker(), &wav, looped)
    }

    /// Plays stereo frames through the speaker.
    #[func]
    fn play_sound_pcm(
        &self,
        frames: PackedVector2Array,
        rate: i64,
        #[opt(default = false)] looped: bool,
    ) -> Option<Gd<DualSenseVoice>> {
        engine::play_pcm(self.speaker(), &frames, rate, looped)
    }

    #[func]
    fn stop_all_sounds(&self) {
        self.pad.speaker().stop_all();
    }

    /// Speaker volume, linear.
    #[func]
    fn set_speaker_volume(&self, volume: f64) {
        if volume.is_finite() {
            self.pad.speaker().set_volume(volume as f32);
        }
    }

    /// Closes the connection now. The handle then reports `is_connected() == false`.
    #[func]
    fn close(&self) {
        self.pad.close();
    }
}

impl DualSense {
    fn speaker(&self) -> &Haptics {
        self.pad.speaker().mixer()
    }
}
