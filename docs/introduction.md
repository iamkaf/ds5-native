# ds5-native

Native Sony DualSense support for games: waveform HD haptics, adaptive triggers, motion, touch,
lights, speaker and microphone, over USB and Bluetooth, without SDL, Steam Input or a
companion app.

The core is a Rust library. The same engine is available to other languages:

| Language | Package | Guide |
| -- | -- | -- |
| Rust | [`ds5-native` on crates.io](https://crates.io/crates/ds5-native) | [Rust](rust.md) |
| C | `ds5native` shared/static library and `ds5_native.h`, attached to each [GitHub release](https://github.com/iamkaf/ds5-native/releases) | [C](c.md) |
| C++ | Header-only `ds5_native.hpp` (in the release archives) | [C++](cpp.md) |
| Unity | Package tarball in each release | [Unity](unity.md) |
| Godot 4.3+ | GDExtension zip in each release | [Godot](godot.md) |
| C# (.NET 8+) | P/Invoke wrapper in [`bindings/csharp`](https://github.com/iamkaf/ds5-native/tree/main/bindings/csharp) | [C#](csharp.md) |
| JavaScript (browser) | [`ds5-native` on npm](https://www.npmjs.com/package/ds5-native): WebAssembly + WebHID | [Web](web.md) |

**Try it now:** [ds5-native Studio](demo/) runs in Chrome or Edge with a DualSense connected by
Bluetooth or USB, and has a preview mode for anyone without one.

## What it does

- **HD haptics** on both grip actuators: a real-time mixer with voices, live parameters,
  spatial panning and a library of effects (footsteps on thirteen surfaces, rain, impacts,
  explosions, weapons, engines, weather, UI). See [Haptics](haptics.md) and
  [Recipes](recipes.md).
- **Adaptive triggers**: every known effect mode, validated and encoded.
- **Input**: buttons, sticks, triggers, calibrated gyroscope and accelerometer, two-finger
  touchpad, battery, jack state.
- **Output**: lightbar, player LEDs, mute LED, classic rumble, audio routing.
- **Audio**: speaker, headphones and microphone over USB and Bluetooth.
- **Connections**: discovery, hotplug, reconnection and USB↔Bluetooth switching without
  losing state.

What is verified on which hardware is in the [compatibility matrix](compatibility.md).

## Links

- [How the PS5 controller plays a vibration](paper/): a paper on the haptics, with the
  measurements and every byte layout
- [Source on GitHub](https://github.com/iamkaf/ds5-native)
- [Rust API reference](api/ds5_native/index.html) (also on [docs.rs](https://docs.rs/ds5-native))
- [Contributing](https://github.com/iamkaf/ds5-native/blob/main/CONTRIBUTING.md) and
  [security policy](https://github.com/iamkaf/ds5-native/blob/main/SECURITY.md)

ds5-native is licensed under MIT OR Apache-2.0. "PlayStation" and "DualSense" are trademarks of
Sony Interactive Entertainment Inc.; this project is not affiliated with Sony.
