# Recipes

Patterns for common gameplay moments. Each is a few lines on top of the library; adapt the
numbers to your game. They assume a `pad: Controller` (or one from `Hub::connected()`) and
`use ds5_native::haptics::{effects, synth, Envelope, SourceExt};`.

The [haptics guide](haptics.md) explains the building blocks. This page is about putting
them to work.

## Design guidance

- **Feel what you see.** Every haptic should correspond to something on screen or in the
  mix. Effects without a visible cause read as noise and get switched off.
- **Contrast is the budget.** Keep continuous beds (rain, engines, wind) quiet, so transients
  (footsteps, shots, impacts) stand out. A bed above about 30 % of full scale masks
  everything else.
- **Weight low, texture high.** 30-80 Hz says *heavy*; 150-300 Hz says *surface*. A
  footstep on metal and one on grass differ mostly above 150 Hz.
- **Use the two grips.** Direction is the cheapest immersion you have: pan anything with a
  position.
- **Pair triggers with haptics.** The adaptive trigger is the controller's second voice. A
  weapon break, a bowstring or a brake pedal sells itself when the resistance and the grip
  haptic agree.
- **Respect the player.** Expose one intensity slider (`Haptics::set_master_gain`), one for
  trigger effects (`OutputState::power_reduction`), and an off switch. Ship with defaults
  below the maximum.

## Footsteps from movement

Drive footsteps from the animation's foot-contact events when you have them. Otherwise
derive the cadence from speed:

```rust,ignore
// Once per frame. `speed01` is 0..1, `surface` comes from the ground material.
if speed01 > 0.1 && now >= next_step {
    pad.haptics().play(effects::footstep(surface, foot, speed01));
    foot = if foot == Foot::Left { Foot::Right } else { Foot::Left };
    next_step = now + Duration::from_secs_f32(0.65 - 0.3 * speed01);
}
```

For brittle ground, `Surface::Ice` gives a hard click and a hairline crackle, while
`Surface::Glass` rings after contact. Use `Surface::Leaves` for a dry crackle and
`Surface::DrySoil` for a dull thud without the squelch of `Surface::Mud`.

Landing from a jump is an impact scaled by fall speed:
`pad.haptics().play(effects::impact((fall_speed / 15.0).min(1.0)))`.

## Duck a bed under impacts

Start the road once. On each landing, give the impact a higher priority and let it
turn the road down by 60% over 5 ms. The road returns to its current gain over 150 ms.

```rust,ignore
let h = pad.haptics();
let road = h.play(effects::road(20.0, 3.5).gain(0.3)); // default priority 0

let impacts = h.with_ducking(1, 0.6, 0.005, 0.15); // priority, amount, attack, release
// On each landing, the first frame already has the settings.
impacts.play(effects::impact(1.0));
```

Other voices at priority 1 or higher keep their level. For a mix where only the road
should give way, start the road through `h.with_ducking(-1, 0.0, 0.0, 0.0)` and set the impact priority to 0.

## A semi-automatic weapon

The trigger offers resistance that breaks with a click. Fire on the frame the trigger crosses
the break, so the shot lands exactly when the finger feels the click.

```rust,ignore
pad.set_trigger(Trigger::Right, effects::triggers::pistol())?; // once, when equipped

// Every frame:
let r2 = pad.input().r2;
if r2 > 170 && !armed_fired {
    pad.haptics().play(effects::gunshot(Gun::Pistol));
    armed_fired = true;
    // spawn the bullet, muzzle flash, sound...
} else if r2 < 80 {
    armed_fired = false;
}
```

- **Empty magazine:** switch to `TriggerEffect::Off` (or `triggers::jammed()` for a stuck
  weapon) and play `effects::dry_fire()` on the pull.
- **Reload:** `effects::reload()`, timed to the animation.
- **Heavier guns:** `triggers::rifle()` and `Gun::Rifle` / `Gun::Sniper`.

## Automatic fire

```rust,ignore
pad.set_trigger(Trigger::Right, effects::triggers::automatic(rpm))?;
// On trigger pull:
let fire = pad.haptics().play(effects::automatic_fire(Gun::Smg, rpm));
// While held, spin up or overheat:
fire.set_param(0, current_rpm);
// On release or empty:
fire.stop();
```

## A bow

Tension builds as the player draws. The trigger resists with a snap at full draw, and a low
hum rises with the draw.

```rust,ignore
pad.set_trigger(Trigger::Right, effects::triggers::bow())?;
let hum = pad.haptics().play(synth::sine(45.0).param_gain(0).lowpass(120.0));

// Every frame while drawing:
hum.set_param(0, draw01 * 0.4);

// On release:
hum.stop();
pad.haptics().play(synth::ping(140.0, 0.08).mix(synth::ping(60.0, 0.2).gain(0.6)));
```

## Being hit from a direction

Pan by where the damage came from, and scale it by the damage:

```rust,ignore
use ds5_native::haptics::spatial::Spatial;

let v = pad.haptics().play(effects::hit(damage01));
Spatial::from_positions(player_pos, player_right, attacker_pos, 2.0, 40.0).apply(&v);
```

For heavy hits, add a short `impact` on the same side, and briefly flash the lightbar red
with `set_lightbar`.

## Explosions at a distance

```rust,ignore
let s = Spatial::from_positions(listener, right, blast_pos, 8.0, 120.0);
if s.gain > 0.02 {
    let v = pad.haptics().play(effects::explosion(blast_size01));
    s.apply(&v);
}
```

Distant explosions are mostly felt as the low rumble. For a large world, delay the voice by
the sound's travel time (`effects::explosion(..).delay(distance / 343.0)`) so the haptic
arrives with the audio.

## Vehicles

```rust,ignore
// When the player gets in:
let engine = pad.haptics().play(effects::engine(800.0));
let road = pad.haptics().play(effects::road(0.0, 3.5).gain(0.6));
pad.set_trigger(Trigger::Right, effects::triggers::accelerator())?;
pad.set_trigger(Trigger::Left, effects::triggers::brake(6))?;

// Every frame:
engine.set_param(0, rpm);
engine.set_param(1, throttle01);
road.set_param(0, speed_mps);
road.set_gain(if on_gravel { 1.0 } else { 0.4 });

// Wheel slip or ABS:
pad.set_trigger(Trigger::Left, effects::triggers::wheel_slip())?;
```

On leaving the vehicle, `stop_with_fade(0.3)` both voices and set the triggers back to `Off`.

## Weather and environment

```rust,ignore
let rain = pad.haptics().play(effects::rain(1.0));
rain.set_param(0, storm_intensity01); // follow the weather system; 0 is a clear sky
rain.set_gain(if under_roof { 0.15 } else { 1.0 }); // muffle indoors

// Lightning: thunder delayed by distance
pad.haptics().play(effects::thunder().delay(strike_distance_m / 343.0));
```

`effects::wind` and `effects::earthquake` work the same way. Keep these beds low (see
*Contrast is the budget* above).

## Low health

A heartbeat that speeds up as health falls, plus a pulsing lightbar:

```rust,ignore
let heart = pad.haptics().play(effects::heartbeat(70.0).gain(0.6));
// Every frame:
heart.set_param(0, 70.0 + (1.0 - health01) * 70.0);
let glow = (time * bpm / 60.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5;
pad.set_lightbar(Rgb::new((80.0 + 175.0 * glow) as u8, 0, 0));
```

`set_lightbar` every frame is fine: output is coalesced to one report per 10 ms.

## Menus

```rust,ignore
pad.haptics().play(effects::ui_tick());    // cursor moves
pad.haptics().play(effects::ui_confirm()); // select
pad.haptics().play(effects::ui_error());   // denied
```

Keep UI haptics short and quiet. Players move through menus fast.

## Recorded clips from a designer

Designers can author haptics as audio in any editor. Export WAV at any sample rate: mono,
stereo (left grip, right grip), or the 4-channel layout of a wired DualSense with the grips
on channels 3-4. Load once, play many times:

```rust,ignore
let door = Clip::from_wav(&std::fs::read("assets/haptics/door_heavy.wav")?)?;
pad.haptics().play(door.play());
```

To start from the built-in library, `cargo run -p ds5-native --example bake -- out_dir`
writes every effect as a WAV file to edit.

## Gyro aiming

Integrate every sample, not just the latest, and scale by the sensor clock. The `motion`
example has the full loop:

```rust,ignore
pad.read_inputs(&mut cursor, &mut samples);
for s in &samples {
    let dt = s.sensor_timestamp.wrapping_sub(last_ts) as f32 / 3_000_000.0;
    let [pitch, yaw, _] = calibration.gyro(s.gyro);
    aim_yaw += yaw * dt * sensitivity;
    aim_pitch += pitch * dt * sensitivity;
    last_ts = s.sensor_timestamp;
}
```

Enable gyro only while aiming (L2 held) or offer a "ratchet" button that suspends it, as
console games do.

## Player settings

```rust,ignore
pad.haptics().set_master_gain(settings.vibration);           // 0.0..=1.0
let mut out = pad.output_state();
out.power_reduction = Some(PowerReduction {
    grips: 0,
    triggers: ((1.0 - settings.trigger_strength) * 7.0) as u8, // 0 = full strength
});
pad.set_output_state(out);
if !settings.adaptive_triggers {
    pad.set_trigger(Trigger::Left, TriggerEffect::Off)?;
    pad.set_trigger(Trigger::Right, TriggerEffect::Off)?;
}
```

## Several players

`Hub::connected()` lists every controller. Give each player a colour and player LEDs on
connect, and keep the `Controller` handle in your player struct: the same handle comes back
on reconnection (`HubEvent::Reconnected`).

```rust,ignore
for (i, pad) in hub.connected().iter().enumerate() {
    pad.set_player_leds(PlayerLeds::player(i as u8 + 1));
}
```
