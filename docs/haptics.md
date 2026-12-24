# Haptics guide

For ready-to-use patterns (weapons, vehicles, weather, hits from a direction), see the
[recipes](recipes.md).

The DualSense has a voice-coil actuator in each grip. They are driven by a waveform, like small
speakers you feel instead of hear. Conventional rumble motors only offer a speed. HD haptics
give you the whole signal: frequency, envelope and texture, independently per side.

## How playback works

```text
game threads                      output thread (per controller)
────────────                      ──────────────────────────────
haptics.play(source) ──queue──▶   Mixer: sums voices, applies gain/pan,
voice.set_gain / set_pan /        master gain, soft limiter
  set_param      ──atomics──▶        │
                                     ├─ Bluetooth: 32 frames @ 3 kHz, 8-bit, every 10⅔ ms
                                     └─ USB: 48 kHz float into channels 3-4 of the audio device
```

- A **source** (`haptics::Source`) renders stereo frames `[left, right]` in `-1.0..=1.0` at
  whatever rate the transport asks for. Write effects in seconds and hertz, never in samples,
  and they play the same over both transports.
- A **voice** is a playing source. `Haptics::play` returns a `Voice` you can steer while it
  plays: `set_gain`, `set_pan`, `set_param(i, value)`, `stop`, `stop_with_fade`. These only
  write atomics.
- The **mixer** runs on the controller's output thread with preallocated buffers. Up to 64
  voices play at once. Starting another stops the oldest. The soft limiter applies
  the same gain to both grips so loud peaks keep their stereo position.
- `Haptics::set_master_gain` is the place for a player-facing intensity setting.

## What feels good

The actuators vibrate the controller much more strongly at 60 Hz than at 150 Hz. Those are the
only two frequencies measured, so where the response peaks and how far it extends are not known.
Measured with the controller's own accelerometer (firmware 06.30, resting on a table):

| Signal | Bluetooth | USB |
| -- | -- | -- |
| Rest | 2-4 mg | 2 mg |
| 60 Hz sine, gain 0.8 | 1100-1200 mg | 1080-1250 mg |
| 150 Hz sine, full scale | about 350 mg | 200-300 mg |
| Classic rumble, full | about 450 mg | 430-500 mg |

Rules of thumb:

- **Weight** lives at 30-80 Hz. A decaying sine (`synth::ping`) at 45-70 Hz is a thump.
- **Contact** is a transient: a few milliseconds of filtered noise or a fast-decaying ping at
  150-300 Hz. Heels, clicks, impacts.
- **Texture** is 150-300 Hz with fine variation: grains (`effects::grains`), filtered noise,
  tremolo.
- **Direction** is pan. The left and right grips are far enough apart that a fully panned
  effect is clearly one-sided.
- **Contrast beats level.** A quiet bed with sharp transients reads better than everything
  at full scale. The mixer's soft limiter keeps sums safe, but it flattens dynamics.
- Over Bluetooth samples are 8-bit at 3 kHz: content above 1.5 kHz is lost and very quiet
  detail is quantized.

## Building blocks

```rust
use ds5_native::haptics::{Envelope, SourceExt, synth};

// Tones and noise (play forever until shaped)
synth::sine(60.0);
synth::square(40.0);
synth::noise();          // white, clocked at 3 kHz on both transports
synth::noise().mono().pan(-0.35); // one texture, louder on the left
synth::brown_noise();    // low rumble
synth::sweep(30.0, 300.0, 0.5); // finishes by itself
synth::ping(55.0, 0.2);         // struck resonance, finishes by itself

// Shaping
synth::sine(60.0)
    .envelope(Envelope::percussive(0.005, 0.25)) // attack, decay
    .gain(0.8)
    .pan(-0.5)
    .lowpass(200.0);

// Time
synth::ping(80.0, 0.1)
    .then(synth::ping(60.0, 0.15).delay(0.05)) // sequence with a gap
    .repeat(3, 0.2);                            // three times, 200 ms apart

// Layers
synth::sine(40.0).duration(1.0).mix(synth::noise().lowpass(300.0).gain(0.2).duration(1.0));
```

White and brown noise are independent on each grip by default, as in wind and rain.
Use `.mono()` before panning to place one sound between the grips. Footsteps, impacts
and hits already do this.

Every combinator is a zero-allocation wrapper, apart from `boxed()` and `Layer`.

### Ducking

By default voices start at priority 0 with ducking off. Play an impact through
`h.with_ducking(1, amount, attack, release)` to lower the level of every voice below
priority 1 from the first frame. This handle shares the mixer and leaves the original
handle's defaults alone. Use `voice.set_priority` and `voice.set_ducking` for live changes.

The amount is the fraction to remove (0 disables, 1 mutes). Attack and release are
linear ramp times in seconds. A delayed or silent voice does not trigger the reduction.
Each kick ramps independently and the largest current reduction wins. The mixer keeps
up to 64 release tails after kicks finish, dropping the oldest first. The bed's gain
and pan controls still work during the ramp. Priority has no effect on voice stealing.
See the [impact recipe](recipes.md#duck-a-bed-under-impacts).

### Recorded clips

`Clip::from_wav` loads 8/16/24/32-bit PCM or 32-bit float WAV files at any sample rate:

- mono files play on both grips;
- stereo files map left and right;
- 4-channel files use channels 3 and 4, the actuator channels of the controller's USB audio
  device. That means a file authored for a wired DualSense plays unchanged over Bluetooth.

Clips share their samples, so load once and play as often as needed:

```rust,no_run
use ds5_native::haptics::Clip;
# let haptics = ds5_native::Controller::open_first().unwrap().haptics().clone();
let clip = Clip::from_wav(&std::fs::read("door.wav").unwrap()).unwrap();
haptics.play(clip.play());
haptics.play(clip.play().speed(1.2)); // faster and higher
```

### Live parameters

Continuous effects read the four voice parameters from their `RenderContext`. Until the game
first calls `set_param(i, ..)`, an effect uses the value it was made with: `rain(0.7)` rains
at 0.7 and `engine(900.0)` idles at 900 rpm. From then on a parameter means exactly what was
set, so `0.0` is no rain, a stopped car or a stopped engine. `set_param` ignores values that
are not finite and indices past 3.

Your own sources can read parameters too. `ctx.params[i]` is `0.0` until set;
`ctx.param_or(i, default)` gives `default` instead:

```rust
use ds5_native::haptics::{from_fn, synth, SourceExt};

// Parameter 0 scales a layer in real time; the layer is silent until it is set.
let bed = synth::brown_noise().lowpass(80.0).param_gain(0);

// A fully custom source: parameter 1 is the frequency, 60 Hz until set.
let mut phase = 0.0f32;
let tone = from_fn(move |_t, ctx| {
    phase = (phase + ctx.param_or(1, 60.0).max(1.0) / ctx.rate).fract();
    let v = (phase * std::f32::consts::TAU).sin();
    Some([v, v])
});
# let _ = (bed, tone);
```

### Spatialization

```rust,no_run
use ds5_native::haptics::{effects, spatial::Spatial};
# let haptics = ds5_native::Controller::open_first().unwrap().haptics().clone();
let v = haptics.play(effects::explosion(1.0));
// listener position, listener's right vector, source position, full-strength radius, cutoff
Spatial::from_positions([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [12.0, 0.0, 4.0], 5.0, 80.0).apply(&v);
```

Update the voice every frame for moving sources; gain and pan changes are smoothed.

## Effect library

All in `haptics::effects`.

| Effect | Kind | Live parameters |
| -- | -- | -- |
| `footstep(surface, foot, weight)` | one-shot; concrete, wood, metal, grass, gravel, sand, snow, water, mud, ice, glass, leaves, dry soil | |
| `impact(strength)`, `hit(strength)` | one-shot | |
| `explosion(strength)` | one-shot, about 2 s | |
| `gunshot(gun)` | one-shot; pistol, rifle, shotgun, SMG, sniper | |
| `automatic_fire(gun, rpm)` | continuous | 0: rounds per minute (0 stops firing) |
| `reload()`, `dry_fire()` | one-shot | |
| `rain(intensity)` | continuous | 0: intensity scale (1 until set, 0 is dry) |
| `wind(strength)` | continuous | 0: strength scale (1 until set, 0 is calm) |
| `thunder()` | one-shot, about 3 s | |
| `earthquake()` | continuous | 0: strength scale (1 until set, 0 is still) |
| `engine(rpm)` | continuous | 0: rpm (fades out below 150, silent at 0), 1: load `0..=1` |
| `road(speed, spacing)` | continuous | 0: speed in m/s (0 is stopped) |
| `heartbeat(bpm)` | continuous | 0: beats per minute (0 stops it) |
| `oscillator(wave, hz)` | continuous, for tuning tools | 0: Hz (0 is silent), 1: level `0..=1` (1 until set) |
| `grains(spec)` | building block for any granular texture | |
| `ui_tick()`, `ui_confirm()`, `ui_error()` | one-shot | |

`effects::triggers` has adaptive trigger presets that pair with them (pistol, rifle,
automatic, bow, brake, accelerator, jammed, wheel slip).

To listen to the library, or to plot or edit it, render it to WAV files without a controller:

```sh
cargo run -p ds5-native --example bake -- haptics-wav
```

Footsteps, grains, the engine and noise draw fresh randomness each time they are built. For
tests that compare renders against fixed numbers, seed the thread that builds them:
`Rng::seed_entropy(Some(seed))` makes every following build repeatable until
`Rng::seed_entropy(None)`.

## Synchronizing with gameplay

- Start the voice in the same frame as the visual event. Measured onset, the time until the
  actuators move, is about 30 ms over Bluetooth (40 ms from a browser) and about 95 ms over
  USB. Over USB, start strong events a few frames early where the game knows them in advance.
- For trigger-driven events such as a gun's break point, read `InputState::r2` every frame
  and fire the haptic as the value crosses the effect's break zone. `game_loop` shows this.
- Continuous effects tied to simulation (engines, rain) should be started once and steered
  through parameters, not restarted.

## Rumble and HD haptics

`Controller::set_rumble` drives the firmware's rumble emulation. While rumble is non-zero the
controller mutes HD haptics. Setting it back to zero restores them immediately (measured).
Where no waveform path exists, for example over USB without access to the audio device, the
library reduces the haptics mix to its envelope and plays it as rumble, so effects stay
perceptible. `Controller::haptics_path` reports which path is active.
