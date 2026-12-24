# ds5-native

<p>
  <a href="https://github.com/iamkaf/ds5-native/actions/workflows/ci.yml"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/github/ci/iamkaf/ds5-native.svg?workflow=ci.yml&amp;branch=main&amp;variant=outline&amp;size=sm&amp;font=geist&amp;mode=dark"><img alt="CI status" src="https://shieldcn.dev/github/ci/iamkaf/ds5-native.svg?workflow=ci.yml&amp;branch=main&amp;variant=outline&amp;size=sm&amp;font=geist&amp;mode=light"></picture></a>
  <a href="https://crates.io/crates/ds5-native"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/crates/v/ds5-native.svg?variant=outline&amp;size=sm&amp;font=geist&amp;mode=dark"><img alt="crates.io" src="https://shieldcn.dev/crates/v/ds5-native.svg?variant=outline&amp;size=sm&amp;font=geist&amp;mode=light"></picture></a>
  <a href="https://docs.rs/ds5-native"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/docsrs/ds5-native.svg?variant=outline&amp;size=sm&amp;font=geist&amp;mode=dark"><img alt="docs.rs" src="https://shieldcn.dev/docsrs/ds5-native.svg?variant=outline&amp;size=sm&amp;font=geist&amp;mode=light"></picture></a>
  <a href="#license"><picture><source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/license-MIT%20OR%20Apache--2.0.svg?variant=outline&amp;size=sm&amp;font=geist&amp;mode=dark"><img alt="MIT OR Apache-2.0" src="https://shieldcn.dev/badge/license-MIT%20OR%20Apache--2.0.svg?variant=outline&amp;size=sm&amp;font=geist&amp;mode=light"></picture></a>
</p>

Native Sony DualSense support for Rust games: waveform HD haptics, adaptive triggers, motion,
touch, lights, speaker and microphone, over USB and Bluetooth, without SDL, Steam Input or a
companion app.

- **HD haptics** on both grip actuators: a real-time mixer with voices, live parameters,
  spatial panning and a library of effects (footsteps, rain, impacts, explosions, weapons,
  engines, weather). Streamed as 3 kHz PCM over Bluetooth or as 48 kHz audio over USB.
- **Adaptive triggers**: every known effect mode, validated and encoded.
- **Input**: buttons, sticks, triggers, gyroscope and accelerometer (calibrated, every sample),
  two-finger touchpad, battery, headphone and mic jack state.
- **Output**: lightbar, player LEDs, mute LED, classic rumble, audio routing and volumes.
- **Audio**: speaker and headphone output and microphone capture, over USB and Bluetooth.
- **Connections**: discovery, hotplug, reconnection and switching between USB and Bluetooth
  without losing state.
- **Platforms**: Linux and Windows natively; macOS through IOHIDManager.
- **Languages and engines**: Rust, C, C++, C# (.NET 8+), Unity, Godot 4, and JavaScript in
  the browser through WebAssembly and WebHID.

**[Documentation](https://iamkaf.github.io/ds5-native/)** · **[Studio](https://iamkaf.github.io/ds5-native/demo/)**:
feel it in Chrome or Edge with a DualSense, or preview it without one.

Hardware status, platform by platform, is in the [compatibility matrix](https://github.com/iamkaf/ds5-native/blob/main/docs/compatibility.md).
What is verified on hardware is marked as such; the rest is labelled untested or experimental.

## Install

```sh
cargo add ds5-native
```

The crate has no build-time native dependencies. On Linux and Windows it talks to the
operating system directly. System libraries for optional features (libasound for USB audio on
Linux, libopus for Bluetooth audio) are loaded at runtime when present.

## Quick start

```rust
use ds5_native::haptics::effects::{self, Foot, Surface};
use ds5_native::protocol::{Rgb, TriggerEffect};
use ds5_native::{Controller, Trigger};

fn main() -> Result<(), ds5_native::Error> {
    let pad = Controller::open_first()?;

    pad.set_lightbar(Rgb::new(255, 80, 0));
    pad.set_trigger(Trigger::Right, TriggerEffect::Weapon { start: 4, end: 6, strength: 6 })?;
    pad.haptics().play(effects::footstep(Surface::Gravel, Foot::Left, 0.8));

    let state = pad.input();
    println!("{:?} {:?}", state.buttons, state.left_stick.normalized());
    Ok(())
}
```

For games, use `Hub`. It watches for controllers and keeps one handle per physical controller
across unplugging, sleep and switching between USB and Bluetooth, and it restores lights,
triggers and haptics on reconnection:

```rust
use ds5_native::{Hub, HubEvent};

let hub = Hub::new();
loop {
    for event in hub.poll_events() {
        if let HubEvent::Connected(pad) | HubEvent::Reconnected(pad) = event {
            println!("controller {:?} ready", pad.mac());
        }
    }
    for pad in hub.connected() {
        let input = pad.input();
        // ... run the frame ...
    }
}
```

## Haptics

Haptics are signals, not on/off rumble. A `Source` produces stereo frames for the left and right
grips; sources compose like audio:

```rust
use ds5_native::haptics::{Envelope, SourceExt, synth};

let pad = ds5_native::Controller::open_first()?;

// A heavy landing: a 55 Hz thump with a short noise transient, felt more on the left.
let landing = synth::sine(55.0)
    .envelope(Envelope::percussive(0.002, 0.18))
    .mix(synth::noise().lowpass(400.0).envelope(Envelope::percussive(0.0, 0.03)).gain(0.5))
    .pan(-0.3);
let voice = pad.haptics().play(landing);
voice.set_gain(0.7); // live changes are lock-free
```

- Synthesis primitives (`synth`), combinators (`SourceExt`), recorded clips from WAV files
  (`Clip`), spatial panning (`spatial`) and ready-made effects (`effects`).
- Continuous effects (rain, engine, wind, automatic fire) read live parameters from their
  voice, so gameplay can steer them every frame.
- The mixer runs on the controller's output thread with fixed buffers; game threads never
  block it.

The [haptics guide](https://github.com/iamkaf/ds5-native/blob/main/docs/haptics.md) covers authoring, frequencies that work well, and the
effect library. The [recipes](https://github.com/iamkaf/ds5-native/blob/main/docs/recipes.md) show complete patterns for weapons, bows,
vehicles, weather, directional hits, low health, menus and player settings.

## Other languages

The engine is also available through a C ABI, which the other bindings build on:

| Language | Get it | Guide |
| -- | -- | -- |
| C | `ds5native` libraries and `ds5_native.h` in each [release](https://github.com/iamkaf/ds5-native/releases) | [C](https://iamkaf.github.io/ds5-native/c.html) |
| C++ | Header-only RAII wrapper `ds5_native.hpp`, included in the release archives | [C++](https://iamkaf.github.io/ds5-native/cpp.html) |
| Unity | `com.iamkaf.ds5-native-<version>.tgz` in each release (Package Manager → Add package from tarball) | [Unity](https://iamkaf.github.io/ds5-native/unity.html) |
| Godot 4.3+ | `ds5-native-godot-<version>.zip` in each release (copy `addons/ds5_native`) | [Godot](https://iamkaf.github.io/ds5-native/godot.html) |
| C# (.NET 8+) | [`bindings/csharp`](https://github.com/iamkaf/ds5-native/tree/main/bindings/csharp), also zipped in each release | [C#](https://iamkaf.github.io/ds5-native/csharp.html) |
| JavaScript (browser) | `npm install ds5-native` | [Web](https://iamkaf.github.io/ds5-native/web.html) |

### Freestanding C

For a program that can carry neither Rust's standard library nor a library loaded at run time
(a game on a floppy disk, firmware), [`freestanding/ds5p.h`](https://github.com/iamkaf/ds5-native/blob/main/freestanding/ds5p.h)
and `ds5p.c` are the protocol in C with no OS calls, no allocation, no floating point and no C
library: the input report read, the trigger effects, the output report written, the Bluetooth
CRC and haptics reports, the USB audio stream's layout with 3 kHz haptics upsampled into it,
the calibration and firmware feature reports, and the I/O-free `Session`, with the haptics block
handed in where the crate's mixer would make it. Your program finds the device, moves the bytes
(over USB, the haptics to the controller's sound card) and makes the haptic signal. Copy the two files; they are
about 5 KB of x86-64 code, less when the linker drops what you never call.

```c
struct ds5p_session s;
struct ds5p_input in;
uint8_t report[547];
uint32_t n;

ds5p_session_init(&s, bluetooth, 0);
if (ds5p_parse(buf, got, &in) == DS5P_OK) ds5p_session_input(&s, &in);
s.out.own |= DS5P_OWN_LIGHTBAR;
s.out.r = 255, s.out.g = 80, s.out.b = 0;
ds5p_trigger_weapon(s.out.right, 4, 6, 6);
while ((n = ds5p_poll(&s, report))) hid_write(report, n);
```

It writes what the crate writes, byte for byte: `cargo test --test freestanding` builds it with
the system's C compiler and compares about 190,000 answers with the crate's, among them every
trigger effect's parameters, random input and output reports, every 16-bit sample's
quantization, upsampling to several device rates, and whole sessions with lights, rumble and
haptics streams.

## Platform setup

**Linux.** The library uses `/dev/hidraw*`. Most desktops grant the logged-in user access to
game controllers. If `ds5-diag list` finds nothing or reports permission denied, install the
udev rule:

```sh
sudo cp udev/70-ds5-native.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
```

USB HD haptics and the speaker use the controller's ALSA sound card directly. If a sound
server is playing through that card at the time, haptics fall back to rumble emulation
until it is free. See [limitations](https://github.com/iamkaf/ds5-native/blob/main/docs/limitations.md).

**Windows.** No setup. Steam can stay open. USB haptics use the "Speakers (DualSense Wireless
Controller)" endpoint, which must be set to 4 channels (the default).

**macOS.** Compiles and passes the unit tests; untested with a controller. USB audio is not
implemented there, so USB haptics fall back to rumble emulation.

## Diagnostics

`ds5-diag` finds, inspects, tests and demonstrates controllers:

```sh
cargo run --release -p ds5-diag -- list
cargo run --release -p ds5-diag -- info
cargo run --release -p ds5-diag -- selftest   # put the controller on a table first
cargo run --release -p ds5-diag -- demo       # every feature, driven from the controller
```

The self-test uses the controller to measure itself. Its accelerometer feels the actuators,
which checks HD haptics, both grips, rumble, recovery from rumble and onset latency. Its
microphone hears its speaker. Release builds of `ds5-diag` for Linux and Windows are attached
to each [GitHub release](https://github.com/iamkaf/ds5-native/releases).

## Examples

| Example | Shows |
| -- | -- |
| [`hello`](https://github.com/iamkaf/ds5-native/blob/main/crates/ds5-native/examples/hello.rs) | Open, read info, lights, a trigger effect, a few haptic effects |
| [`game_loop`](https://github.com/iamkaf/ds5-native/blob/main/crates/ds5-native/examples/game_loop.rs) | `Hub` hotplug, input edges, footsteps from movement, trigger-synced gunfire |
| [`authoring`](https://github.com/iamkaf/ds5-native/blob/main/crates/ds5-native/examples/authoring.rs) | Composing effects, WAV clips, live parameters, spatial panning |
| [`motion`](https://github.com/iamkaf/ds5-native/blob/main/crates/ds5-native/examples/motion.rs) | Gyro aiming from every motion sample |
| [`bake`](https://github.com/iamkaf/ds5-native/blob/main/crates/ds5-native/examples/bake.rs) | Rendering the effect library to WAV files, no controller needed |

```sh
cargo run --release -p ds5-native --example game_loop
```

## Documentation

The documentation site, [iamkaf.github.io/ds5-native](https://iamkaf.github.io/ds5-native/),
collects everything below plus the C, C# and web guides.

- [API reference](https://docs.rs/ds5-native)
- [Compatibility matrix](https://github.com/iamkaf/ds5-native/blob/main/docs/compatibility.md)
- [Haptics guide](https://github.com/iamkaf/ds5-native/blob/main/docs/haptics.md)
- [Recipes](https://github.com/iamkaf/ds5-native/blob/main/docs/recipes.md)
- [How the PS5 controller plays a vibration](https://iamkaf.github.io/ds5-native/paper/), a paper with the measurements
- [Protocol notes](https://github.com/iamkaf/ds5-native/blob/main/docs/protocol.md)
- [Known limitations](https://github.com/iamkaf/ds5-native/blob/main/docs/limitations.md)

## Credits

The wire formats here were reimplemented from public research. No code was copied.

- **SAxense** by Sdore: the first public DualSense Bluetooth haptics research
  (<https://apps.sdore.me/SAxense>, <https://github.com/egormanga/SAxense>).
- **dualsense-neo** by forgerpl: Bluetooth audio measurements, including the 45 kHz speaker
  clock and the microphone report format (<https://github.com/forgerpl/dualsense-neo>).
- **godot-dualsense-native** by Lelisvaldo: Bluetooth speaker framing and IMU self-test idea
  (<https://github.com/Lelisvaldo/godot-dualsense-native>).
- **DS5Dongle** and **dualsense-bt-haptics** by awalol (<https://github.com/awalol/DS5Dongle>).
- **TriggerEffectGenerator** by John "Nielk1" Klein: adaptive trigger encodings
  (<https://gist.github.com/Nielk1/6d54cc2c00d2201ccb8c2720ad7538db>).
- The Linux `hid-playstation` driver and SDL's `SDL_hidapi_ps5.c`: report layouts and
  calibration.

## Contributing and security

Bug reports with `ds5-diag info` and `ds5-diag selftest` output are the most useful thing you
can send, especially from hardware and platforms not yet in the compatibility matrix. See
[CONTRIBUTING.md](https://github.com/iamkaf/ds5-native/blob/main/CONTRIBUTING.md). Report vulnerabilities privately as described in
[SECURITY.md](https://github.com/iamkaf/ds5-native/blob/main/SECURITY.md).

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/iamkaf/ds5-native/blob/main/LICENSE-APACHE) or
[MIT license](https://github.com/iamkaf/ds5-native/blob/main/LICENSE-MIT) at your option. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in this work shall be dual licensed as
above, without any additional terms or conditions.

"PlayStation", "DualSense" and "PS5" are trademarks of Sony Interactive Entertainment Inc.
This project is not affiliated with or endorsed by Sony.
