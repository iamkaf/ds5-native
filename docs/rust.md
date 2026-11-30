# Rust

```sh
cargo add ds5-native
```

No build-time native dependencies. On Linux and Windows the crate talks to the operating
system directly; libasound (Linux USB audio) and libopus (Bluetooth audio) are loaded at
runtime when present. The [API reference](api/ds5_native/index.html) documents every type.

## Open a controller

```rust,ignore
use ds5_native::haptics::effects::{self, Foot, Surface};
use ds5_native::protocol::{Rgb, TriggerEffect};
use ds5_native::{Controller, Trigger};

let pad = Controller::open_first()?;
pad.set_lightbar(Rgb::new(255, 80, 0));
pad.set_trigger(Trigger::Right, TriggerEffect::Weapon { start: 4, end: 6, strength: 6 })?;
pad.haptics().play(effects::footstep(Surface::Gravel, Foot::Left, 0.8));
println!("{:?}", pad.input().buttons);
```

## Games: use the hub

`Hub` finds controllers as they connect and keeps one `Controller` handle per physical
controller across unplugging, sleep and switching between USB and Bluetooth, restoring
lights, triggers and haptics on reconnection.

```rust,ignore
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

## Your own HID layer: `Session`

`ds5_native::session::Session` is the same driver without threads or I/O. Feed it input
reports and feature reports, call `tick()` every 10⅔ ms while haptics play, and send whatever
`poll()` returns. The web package and engine integrations that already own HID access use it.

## Platform setup

- **Linux**: needs `/dev/hidraw*` access; most desktops grant it to the logged-in user. If not,
  install [`udev/70-ds5-native.rules`](https://github.com/iamkaf/ds5-native/blob/main/udev/70-ds5-native.rules).
  Set `Options::grab_os_input` to keep the desktop from reacting to the controller while a game
  runs.
- **Windows**: no setup. USB haptics use the "Speakers (DualSense Wireless Controller)"
  endpoint at 4 channels, the default.
- **macOS**: builds and passes the unit tests; untested with a controller.

## Examples

The repository's [examples](https://github.com/iamkaf/ds5-native/tree/main/crates/ds5-native/examples)
cover a game loop with hotplug and trigger-synced gunfire, effect authoring, gyro aiming, and
rendering the effect library to WAV files. `ds5-diag` (in the releases) tests a controller
with its own sensors and demonstrates every feature.
