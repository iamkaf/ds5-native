# C# / .NET binding

`bindings/csharp` contains a .NET 8 class library, `Ds5Native`, over the C ABI in
`crates/ds5-native-ffi/include/ds5_native.h`. It uses source-generated P/Invoke
(`[LibraryImport]`), blittable structs that mirror the header, and one `SafeHandle` per native
handle. It has no NuGet dependencies. The native library is not bundled with it.

## Get the native library

Either build it from a checkout:

```sh
cargo build -p ds5-native-ffi --release
```

which produces `target/release/libds5native.so` (Linux), `ds5native.dll` (Windows) or
`libds5native.dylib` (macOS), or download the `ds5native` build for your platform from the GitHub
releases page. Release archives also contain `ds5_native.h`, which the binding does not need at
build time.

## Add it to a game

The binding is a plain project, so reference it directly:

```sh
dotnet add MyGame.csproj reference path/to/ds5-native/bindings/csharp/Ds5Native/Ds5Native.csproj
```

The library needs `AllowUnsafeBlocks` only for itself; your project does not.

Ship the native library next to the game's executable. P/Invoke asks for `ds5native`, and the
runtime probes `ds5native.dll`, `libds5native.so` and `libds5native.dylib` in the application
directory. For per-RID layouts, put it under `runtimes/<rid>/native/` (`win-x64`, `linux-x64`,
`osx-arm64`, ...), which the .NET host also probes. In an MSBuild project:

```xml
<ItemGroup>
  <None Include="native/libds5native.so" Link="libds5native.so" CopyToOutputDirectory="PreserveNewest" />
</ItemGroup>
```

If your game loads native libraries from a custom location, register a resolver before the first
call into the library. The example program does this to find the repository's `target` directory:

```csharp
NativeLibrary.SetDllImportResolver(typeof(Ds5Native.Controller).Assembly, (name, asm, path) =>
    name == "ds5native" && NativeLibrary.TryLoad("/my/path/libds5native.so", out var h) ? h : IntPtr.Zero);
```

Returning `IntPtr.Zero` falls back to default probing. If the library cannot be found, the first
call throws `DllNotFoundException`.

On Linux, controller access needs the udev rule described in the main README; without it,
opening a controller throws `Ds5Exception` with `Status.Permission`.

## Run the example

```sh
cargo build -p ds5-native-ffi
dotnet run --project bindings/csharp/Example -c Release            # needs a controller
dotnet run --project bindings/csharp/Example -c Release -- --offline   # no controller
```

The default mode opens the first controller, prints its info, sets the lightbar, plays a footstep
and an explosion, and prints input for three seconds. With no controller it prints a message and
exits 1. `--offline` checks struct sizes, renders every effect through `Engine`, and drives a
`Session`; it exits non-zero on any failure, so it is suitable for CI. When run from a checkout,
the example finds the library in `target/debug` or `target/release` (the newer file wins).

## Errors

Calls that return a status throw `Ds5Exception` for anything but OK. `Status` is the `ds5_status`
and `Message` is `ds5_last_error()` for the failing call. Argument problems that can be caught
without the native library (an odd PCM buffer length, a wrong zone count) throw
`ArgumentException`. Using a disposed object throws `ObjectDisposedException`.

## Tour

### Open a controller

```csharp
using Ds5Native;

using Controller pad = Controller.OpenFirst();      // throws Ds5Exception (Status.NotFound) if none
// Controller.TryOpenFirst() returns null instead of throwing for "not found".
// Controller.OpenFirstGrabbed() also grabs input from the desktop on Linux.

DeviceInfo info = pad.Info;                          // Model, Transport, Mac, Firmware, HapticsPath
```

### Lights and rumble

```csharp
pad.SetLightbar(255, 80, 0);
pad.SetPlayerLeds(0b00100, instant: true);
pad.SetMuteLed(MuteLedMode.Pulse);
pad.SetRumble(low: 0, high: 128);
```

### Adaptive triggers

`TriggerEffect` has a factory per mode. Parameters are validated when the effect is applied (or
when you call `Encode()`), and invalid ones throw `Ds5Exception`.

```csharp
pad.SetTrigger(TriggerSide.Right, TriggerEffect.Weapon(start: 4, end: 6, strength: 6));
pad.SetTrigger(TriggerSide.Left, TriggerEffect.Feedback(start: 3, strength: 5));
pad.SetTrigger(TriggerSide.Left, TriggerEffect.Off());
```

The others are `Vibration`, `MultiFeedback`, `Slope`, `MultiVibration`, `Bow`, `Galloping`,
`Machine` and `Raw`. The parameter ranges are in the header comments for `ds5_trigger_mode`.

### Input

```csharp
Input i = pad.Input;                                 // latest state
Vector2 stick = i.LeftStick;                         // -1..1, +Y is down as on the hardware
bool jump = i.IsDown(Buttons.Cross);
Vector3 gyro = i.GyroDps;                            // degrees per second
Vector3 accel = i.AccelG;                            // g
Touch t = i.Touch0;                                  // Active, Id, X (0..1919), Y (0..1079)
BatteryStatus battery = i.Battery;                   // Percent, State
```

To see every report rather than the latest, keep a cursor. The first call with a cursor of 0 only
sets it to "now" and returns 0:

```csharp
ulong cursor = 0;
Input[] buffer = new Input[64];
// each frame:
int n = pad.ReadInputs(ref cursor, buffer);
for (int k = 0; k < n; k++) { /* buffer[k] */ }
```

If more reports are pending than fit, the cursor stays on the rest.

### Haptics effects

`pad.Haptics` is the mixer for the controller's actuators; `pad.Speaker` plays through the
speaker. Both are owned by the controller: do not dispose them.

```csharp
Haptics h = pad.Haptics;
h.Footstep(Surface.Gravel, Foot.Left, weight: 0.8f);
h.Explosion(1f);
h.Gunshot(Gun.Shotgun);
h.UiTick();
h.SetMasterGain(0.8f);
```

Every library effect has a method (`Impact`, `Hit`, `AutomaticFire`, `Reload`, `DryFire`, `Rain`,
`Wind`, `Thunder`, `Earthquake`, `Engine`, `Road`, `Heartbeat`, `UiConfirm`, `UiError`), and
`PlayEffect(Effect, ReadOnlySpan<float>)` is the general form. Other sources:

```csharp
h.PlayTone(new Tone(Wave.Sine, FreqStart: 80, FreqEnd: 40, Attack: 0, Hold: 0.05f, Decay: 0.2f, Gain: 0.7f, Pan: 0));
h.PlayPcm(stereoFloats, rate: 3000, loop: false);   // interleaved L,R
h.PlayWav(File.ReadAllBytes("thump.wav"));          // 4-channel files use channels 3 and 4
h.StopAll();
int active = h.ActiveVoices;
```

Start an impact with priority and ducking already set. The new handle shares the
mixer and leaves the original defaults alone.

```csharp
using var kicks = pad.Haptics.WithDucking(1, 0.6f, 0.005f, 0.15f);
kicks.Impact().Dispose();
```

### Voices and live parameters

Each play call returns a `Voice`. Disposing it releases the handle but does not stop the sound;
call `Stop` for that. Looping effects take live parameters, so you do not restart them:

```csharp
using Voice engine = h.Engine(rpm: 1200);
// every frame
engine.SetParam(0, rpm);        // parameter 0: rpm
engine.SetParam(1, load);       // parameter 1: load 0..1
engine.SetGain(0.6f);
engine.SetPan(-0.3f);
// later
engine.Stop(fadeSeconds: 0.25f);
bool stillPlaying = engine.IsPlaying;
```

Which parameter index means what is documented per effect in the header (`ds5_effect`).
The native library has no getters, so `SetGain`, `SetPan` and `SetMasterGain` are methods.

### Hotplug with a hub

`Hub` watches for controllers in the background and keeps one logical controller across
unplugging, sleep and USB/Bluetooth switches. Each event's `Controller` is a new handle that you
own and must dispose.

```csharp
using var hub = new Hub();
var pads = new List<Controller>();

while (running)
{
    while (hub.PollEvent() is { } e)
    {
        switch (e.Kind)
        {
            case HubEventKind.Connected:
            case HubEventKind.Reconnected:
                pads.Add(e.Controller!);
                break;
            case HubEventKind.Disconnected:
                e.Controller?.Dispose();   // also an owned handle; drop your copy of it too
                break;
            case HubEventKind.OpenFailed:
                Console.WriteLine(e.PermissionDenied ? "permission denied" : "open failed");
                break;
        }
    }
    // ...
}
```

`hub.Connected()` returns a fresh handle for every connected controller; dispose each.

### Offline rendering

`Engine` renders the same effects into a buffer without a controller, for tests or previews:

```csharp
using var engine = new Engine();
using Voice v = engine.Haptics.Footstep(Surface.Gravel, Foot.Right, 1f);
float[] frames = new float[2 * 3000];                // interleaved stereo
bool anyPlaying = engine.Render(frames, rate: 3000f);
```

### Session: custom HID

`Session` is the driver without I/O, for hosts that own the HID layer. You feed it reports and
send what it produces:

```csharp
using var session = new Session(Transport.Bluetooth);
session.HandleFeature(feature05);                    // 0x05 (41 bytes), 0x20 (64), 0x09 (20)

session.SetLightbar(0, 128, 255);
session.SetTrigger(TriggerSide.Right, TriggerEffect.Weapon(4, 6, 6));
session.Haptics.UiTick();

byte[] report = new byte[Session.MaxReport];
// Whenever input arrives from your HID layer:
session.HandleInput(inputReport);                    // report ID first
Input state = session.Input;

// Drive output. While WantsTick, call Tick every Session.TickIntervalMicroseconds (10667).
if (session.WantsTick) session.Tick();
int n = session.Poll(report);                        // 0 means nothing to send
if (n > 0) device.Write(report.AsSpan(0, n));        // your HID write
```

Call `Poll` after each tick and after any setter. A fresh session produces one initial state report
(0x31, 78 bytes on Bluetooth) and then nothing until something changes.

## Threading

Controllers, hubs, haptics, voices and engines are thread-safe, as the C API states. A `Session`
is not: use one from a single thread at a time. `Engine.Render` is a normal call and does not
need to be on a special thread; the controller's own mixer runs on native threads.

Disposing a `Controller` also releases its `Haptics` and `Speaker`. Each native handle is a
`SafeHandle`, so a handle in use by a call cannot be freed underneath it, and disposing twice is
harmless. A `Voice` outlives the `Haptics` it came from.

## Header notes

These are behaviours the C header leaves open. The binding assumes the following.

- `ds5_controller_read_inputs` with a cursor of 0 returns 0 and sets the cursor; this is in the
  Rust source, not the header.
- `DISCONNECTED` hub events carry a controller handle (the header only says it is NULL for
  `OPEN_FAILED`). Dispose it like the others.
- There are no getters for master gain, voice gain/pan or the current audio configuration, and
  no documented defaults for `ds5_audio_config`: start from values you know are valid.
