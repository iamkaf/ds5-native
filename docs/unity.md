# Unity

`bindings/unity/com.iamkaf.ds5-native` is a Unity package (UPM) over the C ABI. It contains the
C# binding, a `DualSenseManager` component that handles hotplug and cleanup, and helpers that take
Unity types. Version 0.4.0 requires Unity 2021.3 or newer.

Supported: Windows x86_64, Linux x86_64 and macOS (Intel and Apple silicon), as standalone players
and in the editor, with the Mono and IL2CPP scripting backends. Other platforms (mobile, consoles,
WebGL) are not supported; the package still compiles on them, but the native library is missing,
so `DualSenseManager.IsAvailable` is false.

## Install

From the release tarball (recommended, it includes the native libraries):

1. Download `com.iamkaf.ds5-native-<version>.tgz` from the GitHub releases page.
2. In Unity, open Window, Package Manager, press `+`, choose "Add package from tarball..." and
   select the file.

Or from source by git URL, using Package Manager, `+`, "Add package from git URL..." with

```text
https://github.com/iamkaf/ds5-native.git?path=/bindings/unity/com.iamkaf.ds5-native
```

A git package contains no native libraries. Download or build them
(`cargo build -p ds5-native-ffi --release`) and put them in your project, for example under
`Assets/Plugins/`:

| File | Platform |
| --- | --- |
| `ds5native.dll` | Windows x86_64 |
| `libds5native.so` | Linux x86_64 |
| `libds5native.dylib` | macOS |

Select the file, and in the Inspector enable only the matching platform (and the editor on that
platform). Unity matches the managed `[DllImport("ds5native")]` to the enabled library.

On Linux, controller access needs the udev rule described in the main README. Without it, the
manager raises `OpenFailed` with `permissionDenied` set.

The package ships a "Basic" sample (Package Manager, the package, Samples, Import).

## Quick start

```csharp
using Ds5Native;
using Ds5Native.Integration;
using UnityEngine;

public class Demo : MonoBehaviour
{
    void OnEnable()
    {
        DualSenseManager.Instance.Connected += OnConnected;
    }

    void OnDisable()
    {
        if (DualSenseManager.HasInstance)
            DualSenseManager.Instance.Connected -= OnConnected;
    }

    void OnConnected(Controller controller)
    {
        controller.SetLightbar(Color.blue);
        controller.Haptics.Explosion().Dispose();
    }

    void Update()
    {
        Controller pad = DualSenseManager.Instance.Primary;
        if (pad == null) return;
        var input = pad.Input;                 // Ds5Native.Input
        Vector2 stick = input.LeftStick.ToVector2();
    }
}
```

`DualSenseManager` is a `DontDestroyOnLoad` singleton. Add it to a scene, or read `Instance`, which
creates it on first use. It owns one `Hub`, polls it in `Update` and raises these events on the main
thread:

- `Connected(Controller)`: a controller appeared, or came back after a disconnect.
  Controllers already plugged in at start are reported too.
- `Disconnected(Controller)`: the controller was lost. The object stays valid and is passed to
  `Connected` again on return, with its output state and haptics intact. A controller is known again
  by its Bluetooth address; one whose address could not be read returns as a new object.
- `OpenFailed(string message, bool permissionDenied)`: a device was found but could not be opened.

`Controllers` lists every controller seen, and `Primary` is the first one currently connected.
The manager owns these objects and disposes them in `OnDestroy` and `OnApplicationQuit`; do not
dispose them yourself. If the native library cannot be loaded, the manager logs an error and
`IsAvailable` is false, `Error` holds the reason, and the rest of your game keeps running.

Without the manager, the binding classes work on their own: `Controller.OpenFirst()`, `Hub`,
`Engine` and `Session` are the same as in the [C#](csharp.md) binding, and must be disposed.

The Unity package avoids `System.Numerics`; sticks and sensors are `Float2` and `Float3`.
`ToVector2()` and `ToVector3()` convert them (`ToVector2` flips Y by default so up is positive).
Name clashes: with `using UnityEngine;`, the types `Input` and `Touch` are ambiguous. Write
`var input = controller.Input;` or `Ds5Native.Input`.

## Haptics

`controller.Haptics` is the mixer for the controller's HD haptics, `controller.Speaker` the
speaker. Every `Play...` call returns a `Voice`. Disposing a voice releases the handle only and
does not stop the sound, so one-shot effects can be fire-and-forget with `.Dispose()`; keep the voice
of a looping effect and call `Stop(fadeSeconds)`.

```csharp
pad.Haptics.Footstep(Surface.Gravel, Foot.Right, 0.8f).Dispose();
Voice engine = pad.Haptics.Engine(rpm: 1500f);
engine.SetParam(0, currentRpm);        // live parameter 0 is rpm
engine.Stop(0.3f);
```

Start an impact with priority and ducking already set. The new handle shares the
mixer and leaves the original defaults alone.

```csharp
using var kicks = pad.Haptics.WithDucking(1, 0.6f, 0.005f, 0.15f);
kicks.Impact().Dispose();
```

The effect list and parameters are in [Haptics](haptics.md). The Unity helpers in
`DualSenseHaptics` add:

- `PlayAt(effect, worldPosition, listener, minDistance, maxDistance, rolloff, gain, args)` on
  `Haptics` or `Controller`: pans the effect by the source's direction along the listener's right
  axis and attenuates it linearly between the two distances. It returns null when the source is out
  of range. For a moving source, call `voice.Update(worldPosition, listener)`.
- `PlayClip(AudioClip, loop)`: plays a clip as haptics. The clip must use Decompress On Load. Stereo
  maps to left and right; clips with four channels use channels 3 and 4.
- `SetLightbar(Color)`.

Over Bluetooth the haptics are the controller's HD haptics. Over USB they go through the
controller's USB audio device, which the operating system must expose; `Info.HapticsPath` tells you
which path is in use (`Bluetooth`, `UsbAudio`, `RumbleFallback`, `None`).

## Adaptive triggers

```csharp
pad.SetTrigger(TriggerSide.Right, TriggerEffect.Weapon(4, 6, 6));
pad.SetTrigger(TriggerSide.Left, TriggerEffect.Off());
```

Parameters are validated by the native library; an invalid effect throws `Ds5Exception` with
`Status.InvalidArgument` and a message describing the problem.

## Threading

The native library is thread-safe, so a `Controller`, `Haptics`, `Voice`, `Hub` and `Engine` can
be used from the main thread or any other thread. A `Session` is not thread-safe: use one from one
thread at a time. `DualSenseManager` raises its events from `Update`; if you use a `Hub` yourself,
`PollEvent` can be called from any thread, but the Unity API can only be used from the main
thread.

## Notes

- Unity's own input system, or Steam Input, may also read the controller at the same time, so both
  will see the same button presses. On Linux, `Controller.OpenFirstGrabbed()` takes the device away
  from the desktop's input stack while it is open.
- The native library is loaded lazily by the first call. In the editor it stays loaded until the
  domain or the editor exits; replace it only with the editor closed.
- Disposing everything before the player quits matters: the manager does this, and `Voice`,
  `Haptics` and `Controller` objects you hold can be disposed in `OnDestroy`.
- The offline `Engine` and `Session` work on every platform that has the library, without a
  controller, which is useful for editor previews and tests.

## Building the package

```sh
bindings/unity/pack.sh --strict <dir-with-the-three-libraries> com.iamkaf.ds5-native-0.4.0.tgz
```

The script searches the directory recursively for `ds5native.dll`, `libds5native.so` and
`libds5native.dylib`, copies them into `Plugins/`, writes `.meta` files with GUIDs derived from
each file's path (so builds are reproducible) and the right platform settings for each library, and
produces the tarball. Without `--strict` it only warns about missing libraries.

`bindings/unity/verify` compiles the runtime as `netstandard2.1` with C# 9 and runs the offline
checks:

```sh
cargo build -p ds5-native-ffi
dotnet build bindings/unity/verify/Runtime.Verify.csproj
dotnet run --project bindings/unity/verify/Offline -c Release
```

The offline checks also run `DualSenseManager` against simulated hub events and stand-ins for
Unity APIs. The player loop and `DualSenseHaptics` still require Unity.
