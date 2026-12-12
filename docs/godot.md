# Godot

`bindings/godot` is a GDExtension for Godot 4.3 and later. It is written in Rust with
[godot-rust](https://godot-rust.github.io) and links the `ds5-native` crate directly, so it does
not need the C library. It adds five classes.

| Class | Base | Purpose |
| -- | -- | -- |
| `DualSenseHub` | `Node` | Finds controllers, keeps one `DualSense` per physical controller, emits signals. |
| `DualSense` | `RefCounted` | One controller: input, lights, adaptive triggers, haptics, speaker. |
| `DualSenseHaptics` | `RefCounted` | Playback with a shared priority and ducking settings. |
| `DualSenseVoice` | `RefCounted` | A playing haptic or speaker sound: gain, pan, parameters, stop. |
| `DualSenseOfflineEngine` | `RefCounted` | The haptics engine without a controller, for previews and tests. |

Errors never raise: a bad argument logs an error in Godot's output and the call returns `null` or
`false`.

## Install

Download `ds5-native-godot-<version>.zip` from the GitHub release and copy `addons/ds5_native`
into your project's `addons` folder. The folder holds `ds5_native.gdextension`, the libraries for
Linux x86_64, Windows x86_64 and macOS (universal), and the license files. Reopen the project; no
plugin needs enabling.

To build it from a checkout instead, with Rust 1.94 or newer:

```sh
bindings/godot/install.sh path/to/your/project          # debug build
bindings/godot/install.sh path/to/your/project release
```

This runs `cargo build -p ds5-native-godot` and copies the library and the `.gdextension` file to
`<project>/addons/ds5_native`. When you export, the export presets pick up the library
automatically because the `.gdextension` file lists it.

The extension is built against the Godot 4.3 API, so one build works in every later 4.x
release.

## Quick start

Add a `DualSenseHub` node to a scene, or create one in code, and connect its signals. It starts
watching when it enters the tree and polls in `_process`.

```gdscript
extends Node

@onready var hub: DualSenseHub = $DualSenseHub
var pad: DualSense

func _ready() -> void:
    hub.controller_connected.connect(_on_connected)
    hub.controller_reconnected.connect(_on_connected)
    hub.controller_disconnected.connect(func(p): print("lost ", p.get_mac()))
    hub.open_failed.connect(func(message): push_warning(message))

func _on_connected(new_pad: DualSense) -> void:
    pad = new_pad
    pad.set_lightbar(Color.ORANGE)
    pad.set_player_number(1)
    pad.set_trigger(DualSense.TRIGGER_RIGHT,
        {"mode": "weapon", "start": 4, "end": 6, "strength": 6})

func _process(_delta: float) -> void:
    if pad and pad.get_r2() > 0.75:
        pad.play_effect("gunshot", PackedFloat32Array([DualSense.GUN_RIFLE]))
```

Signals:

- `controller_connected(pad)`: a controller the hub had not seen before.
- `controller_reconnected(pad)`: a known controller returned, possibly over the other transport.
  It is the same `DualSense` object as before, with its output state carried over.
- `controller_disconnected(pad)`: the object stays valid and reconnects on its own.
- `open_failed(message)`: a controller was found but could not be opened. On Linux this usually
  means the udev rule is missing (see below).

`DualSenseHub` has an `auto_start` property (default on). With it off, call `start()` yourself.
`stop()` joins the scan thread and closes every controller; it also runs when the node leaves
the tree. `get_controllers()` returns every controller seen so far, and
`get_connected_controllers()` those connected now.

For quick scripts, `DualSense.open_first()` opens the first controller or returns `null`. It does
no hotplug handling.

## Input

Read input from `DualSense` objects, typically in `_process`. Values are the latest report; the
input thread runs independently of the frame rate.

| Method | Returns |
| -- | -- |
| `get_left_stick()`, `get_right_stick()` | `Vector2`, -1 to 1, y positive downwards (as `Input.get_vector`). No dead zone is applied. |
| `get_l2()`, `get_r2()` | `float`, 0 to 1 |
| `get_buttons()` | `int` bit mask of the `BUTTON_*` constants |
| `is_pressed(button)` | whether every button in the `BUTTON_*` mask is held |
| `get_gyro()` | `Vector3`, degrees per second (pitch, yaw, roll) |
| `get_accel()` | `Vector3`, in g |
| `get_touches()` | `Array` of `{"id": int, "position": Vector2}`, position 0 to 1 from the top left; active fingers only |
| `get_battery()` | `{"percent": int, "state": String, "charging": bool}` |
| `is_connected()`, `get_transport()`, `get_model()`, `get_firmware()`, `get_mac()`, `get_haptics_path()` | status |

Buttons are `BUTTON_SQUARE`, `CROSS`, `CIRCLE`, `TRIANGLE`, `L1`, `R1`, `L2`, `R2`, `CREATE`,
`OPTIONS`, `L3`, `R3`, `PS`, `TOUCHPAD`, `MUTE`, `UP`, `RIGHT`, `DOWN`, `LEFT` and, on the Edge,
`EDGE_FN_LEFT`, `EDGE_FN_RIGHT`, `EDGE_PADDLE_LEFT`, `EDGE_PADDLE_RIGHT`. To detect a press,
compare with the previous frame: `pressed = buttons & ~last_buttons`.

`get_transport()` returns `DualSense.TRANSPORT_USB` or `TRANSPORT_BLUETOOTH` (-1 if the
controller was never seen).

## Lights and rumble

- `set_lightbar(color: Color)`
- `set_player_leds(mask: int)`: five LEDs, bit 0 is the leftmost. `set_player_number(n)` shows the
  PlayStation pattern for player 1 to 4.
- `set_mute_led(mode)`: `MUTE_OFF`, `MUTE_ON`, `MUTE_PULSE`
- `set_rumble(low, high)`: 0 to 1 per motor. While rumble is non-zero the controller mutes HD
  haptics; set it back to zero to restore them. Prefer haptics.

All output setters are cheap to call every frame; changes are coalesced and sent at most every
10 ms.

## Adaptive triggers

`set_trigger(side, effect)` takes `DualSense.TRIGGER_LEFT` or `TRIGGER_RIGHT` and a dictionary
with a `"mode"` key. It returns `true` on success. An unknown mode, a missing or unknown key, a
non-integer value or a value outside the allowed range logs an error naming the problem and
returns `false`; the trigger is left as it was. `DualSense.trigger_error(effect)` returns the
same message as a string without logging (empty if valid), and `DualSense.encode_trigger(effect)`
returns the 11-byte block that would be sent.

Zones run from 0 (released) to 9 (fully pressed). Strengths and amplitudes are 1 to 8.

| `mode` | Keys | Ranges |
| -- | -- | -- |
| `"off"` | | |
| `"feedback"` | `start`, `strength` | start 0-9 |
| `"weapon"` | `start`, `end`, `strength` | start 2-7, end start+1 to 8 |
| `"vibration"` | `start`, `amplitude`, `frequency` | frequency in Hz, 1-255 |
| `"multi_feedback"` | `strengths` (10 values) | 0 leaves a zone free, 1-8 |
| `"slope"` | `start`, `end`, `start_strength`, `end_strength` | start 0-8, end start+1 to 9 |
| `"multi_vibration"` | `frequency`, `amplitudes` (10 values) | 0-8 per zone |
| `"bow"` | `start`, `end`, `strength`, `snap` | start 0-7, end start+1 to 8 |
| `"galloping"` | `start`, `end`, `first_foot`, `second_foot`, `frequency` | first_foot 0-6, second_foot first_foot+1 to 7 |
| `"machine"` | `start`, `end`, `amplitude_a`, `amplitude_b`, `frequency`, `period` | amplitudes 0-7, period in tenths of a second |
| `"raw"` | `bytes` (11 values) | for experiments |

Presets from `haptics::effects::triggers` take no keys unless noted: `"pistol"`, `"rifle"`,
`"automatic"` (optional `rpm`, default 600), `"brake"` (optional `force` 1-8, default 6),
`"accelerator"`, `"jammed"`, `"wheel_slip"`.

```gdscript
pad.set_trigger(DualSense.TRIGGER_RIGHT, {"mode": "weapon", "start": 4, "end": 6, "strength": 6})
pad.set_trigger(DualSense.TRIGGER_RIGHT, {"mode": "automatic", "rpm": 900})
pad.set_trigger(DualSense.TRIGGER_LEFT, {"mode": "off"})
```

## Haptics

`play_effect(name, args = [])` starts a library effect and returns a `DualSenseVoice`, or `null`
for an unknown name. `args` is a `PackedFloat32Array` of positional arguments; missing or
non-finite ones take the default in the table. `DualSense.effect_names()` lists the names and
`DualSense.effect_is_continuous(name)` says whether an effect plays until stopped.

| Effect | Kind | Arguments (defaults) | Live parameters |
| -- | -- | -- | -- |
| `footstep` | one-shot | surface (0), foot (0), weight 0-1 (0.8) | |
| `impact`, `hit` | one-shot | strength (1) | |
| `explosion` | one-shot, about 2 s | strength (1) | |
| `gunshot` | one-shot | gun (0) | |
| `automatic_fire` | continuous | gun (3), rounds per minute (900) | 0: rounds per minute |
| `reload`, `dry_fire` | one-shot | | |
| `rain` | continuous | intensity (0.6) | 0: intensity scale |
| `wind` | continuous | strength (0.7) | 0: strength scale |
| `thunder` | one-shot, about 3 s | | |
| `earthquake` | continuous | | 0: strength scale |
| `engine` | continuous | rpm (1500) | 0: rpm, 1: load 0-1 |
| `road` | continuous | speed in m/s (15), spacing (3) | 0: speed in m/s |
| `heartbeat` | continuous | beats per minute (70) | 0: beats per minute |
| `ui_tick`, `ui_confirm`, `ui_error` | one-shot | | |

Surfaces are `SURFACE_CONCRETE`, `WOOD`, `METAL`, `GRASS`, `GRAVEL`, `SAND`, `SNOW`, `WATER`,
`MUD`, `ICE`, `GLASS`, `LEAVES` and `DRY_SOIL` (all prefixed with `SURFACE_`). Feet are
`FOOT_LEFT` and `FOOT_RIGHT`. Guns are `GUN_PISTOL`, `RIFLE`, `SHOTGUN`, `SMG`,
`SNIPER`. For what the effects are tuned for and how to combine them, see the
[haptics guide](haptics.md) and the [recipes](recipes.md).

```gdscript
pad.play_effect("footstep", PackedFloat32Array([DualSense.SURFACE_GRAVEL, DualSense.FOOT_RIGHT, 0.9]))

var engine := pad.play_effect("engine")
engine.set_param(0, 3200.0)   # rpm, every frame
engine.stop(0.3)              # fade out over 0.3 s
```

Other sources:

- `play_tone(frequency, duration, gain = 0.8, pan = 0.0, wave = WAVE_SINE)`; waves are
  `WAVE_SINE`, `SQUARE`, `TRIANGLE`, `SAW`.
- `play_wav(bytes: PackedByteArray, looped = false)`: 8, 16, 24 or 32-bit PCM or 32-bit float
  WAV at any rate. Mono plays on both grips, stereo maps left and right, four channels use
  channels 3 and 4 as for a wired controller. Load the bytes with `FileAccess.get_file_as_bytes`.
- `play_pcm(frames: PackedVector2Array, rate, looped = false)`: x is the left grip, y the right,
  -1 to 1.
- `stop_all_haptics()` and `set_haptics_gain(gain)` (a player-facing intensity setting; 1 is full).

On a controller or offline engine, `var kicks = pad.with_ducking(1, 0.6, 0.005, 0.15)`
sets the priority, reduction, attack and release for voices from that handle.
`kicks.play_effect("impact")` applies them from the first frame. The same handle
also supports `play_tone`, `play_pcm` and `play_wav`.

`DualSenseVoice` has `set_gain(g)`, `set_pan(p)` (-1 left grip only, 1 right grip only),
`set_priority(priority)`, `set_ducking(amount, attack, release)`, `set_param(index, value)`
(index 0 to 3), `stop(fade = 0.01)` and `is_playing()`. Dropping the
object does not stop the sound. Up to 64 voices play at once; starting another stops the oldest.

Start the voice in the same frame as the event it belongs to. Onset latency is about 30 ms over
Bluetooth and about 95 ms over USB.

### Speaker

`play_sound_tone`, `play_sound_wav` and `play_sound_pcm` take the same arguments as their haptic
counterparts and play through the controller's speaker (or headphone jack), returning a
`DualSenseVoice`. `stop_all_sounds()` and `set_speaker_volume(volume)` control it.

### Positional haptics

```gdscript
func explode(world_pos: Vector3) -> void:
    var listener := get_viewport().get_camera_3d().global_transform
    pad.play_effect_at("explosion", PackedFloat32Array([1.0]), world_pos, listener, 5.0, 80.0)
```

`play_effect_at(name, args, world_pos, listener, near, far)` pans by the source's direction along
the listener's right axis and attenuates by distance: full strength within `near`, falling off
with inverse distance to silence at `far`. The grips give one axis of direction, left and right.
For a moving source or continuous effect, keep the voice and call
`voice.set_position(world_pos, listener, near, far)` every frame; changes are smoothed.

## Offline engine

`DualSenseOfflineEngine.new()` is the haptics engine without a controller. It has the same
`play_effect`, `play_tone`, `play_wav`, `play_pcm`, plus `stop_all()` and `set_gain()`, and renders
instead of playing:

- `render(seconds, rate = 3000)` returns exactly that many seconds of audio as a
  `PackedVector2Array` (x left grip, y right grip).
- `render_until_idle(max_seconds, rate = 3000)` stops early once every voice has finished.
  Continuous effects run for the full `max_seconds`.

3000 Hz is the Bluetooth rate and 48000 Hz the USB one. Use it to preview or plot effects, bake
them to `AudioStreamWAV`, or write tests that need no hardware. The extension's own test suite is
built on it.

```gdscript
var engine := DualSenseOfflineEngine.new()
engine.play_effect("footstep", PackedFloat32Array([DualSense.SURFACE_WOOD, DualSense.FOOT_RIGHT]))
var frames := engine.render_until_idle(2.0)
```

## Notes

- Godot's own `Input` also sees the controller as a joypad. Both read the same device, so
  either use Godot's input for gameplay and the extension for lights, triggers and haptics, or
  read everything from `DualSense`. Ignore the joypad in Godot's input map if you do the latter.
- HD haptics over Bluetooth are 8-bit at 3 kHz and work without any setup. Over USB the
  extension uses the controller's audio interface; where it cannot, haptics fall back to rumble
  (see `get_haptics_path()`).
- On Linux, opening the device needs the udev rule in `udev/70-ds5-native.rules`. Without it
  `open_failed` fires with a permission message.
- Only the DualSense and DualSense Edge are supported, on Linux, Windows and macOS. Web and
  mobile exports are not supported.
- The hub starts a background thread, and each controller runs its own input and output
  threads. Do not leave a hub running in an editor tool script.
- C# projects can use the .NET binding in `bindings/csharp` directly instead of this extension;
  see the [C# page](csharp.md).

## Development

```sh
bindings/godot/test/run_tests.sh     # builds, installs into the test project, runs it headless
bindings/godot/install.sh bindings/godot/demo
```

The test project never opens a controller. `bindings/godot/demo` is a small project using
`DualSenseHub`: footsteps from the left stick, an R2 weapon trigger with a gunshot, and the
lightbar following the stick. Run `install.sh` on it once, then open it in Godot.
`bindings/godot/pack.sh <libs-dir> <out.zip>` builds the release archive from the three platform
libraries named as in `ds5_native.gdextension`.
