# C and C++

The C API is the `ds5native` library with the header `ds5_native.h`. It exposes the whole
library: controllers and hotplug, input, lights, triggers, haptics effects and voices, the
speaker and microphone, an offline haptics engine and the I/O-free `Session`.

## Get the library

Each [GitHub release](https://github.com/iamkaf/ds5-native/releases) has an archive per
platform with `include/ds5_native.h` and the libraries:

| Platform | Shared | Static |
| -- | -- | -- |
| Linux x86_64 | `libds5native.so` | `libds5native.a` (link `-lpthread -ldl -lm`) |
| Windows x86_64 | `ds5native.dll` + `ds5native.dll.lib` | `ds5native.lib` (link `ws2_32 userenv ntdll bcrypt` and the HID/audio system libraries; prefer the DLL) |
| macOS (arm64 + x86_64) | `libds5native.dylib` | `libds5native.a` (link `-framework IOKit -framework CoreFoundation`) |

Or build it: `cargo build --release -p ds5-native-ffi` puts it in `target/release/`.

## Conventions

- Functions that can fail return `ds5_status`; `ds5_last_error()` describes the failure.
- Every handle you receive is yours to free with its `*_free` function. Handles are
  independent: freeing one never invalidates another.
- Everything is thread-safe except a `ds5_session`, which belongs to one thread at a time.

## Example

```c
#include "ds5_native.h"

ds5_controller *pad;
if (ds5_controller_open_first(&pad) != DS5_OK) {
    fprintf(stderr, "%s\n", ds5_last_error());
    return 1;
}
ds5_controller_set_lightbar(pad, 255, 80, 0);

ds5_trigger_effect pistol = {0};
pistol.mode = DS5_TRIGGER_WEAPON;
pistol.p[0] = 4; pistol.p[1] = 6; pistol.p[2] = 6;   /* start, end, strength */
ds5_controller_set_trigger(pad, DS5_TRIGGER_RIGHT, &pistol);

ds5_haptics *h = ds5_controller_haptics(pad);
float step[3] = {DS5_SURFACE_GRAVEL, 0 /* left foot */, 0.8f};
ds5_haptics_play_effect(h, DS5_EFFECT_FOOTSTEP, step, 3, NULL);

/* Set priority, amount, attack and release before queuing the impact. */
ds5_haptics *kicks = ds5_haptics_with_ducking(h, 1, 0.6f, 0.005f, 0.15f);
ds5_haptics_play_effect(kicks, DS5_EFFECT_IMPACT, NULL, 0, NULL);
ds5_haptics_free(kicks);

ds5_voice *engine;
float rpm = 900;
ds5_haptics_play_effect(h, DS5_EFFECT_ENGINE, &rpm, 1, &engine);
ds5_voice_set_param(engine, 0, 4500);   /* rev it */
ds5_voice_stop(engine, 0.3f);
ds5_voice_free(engine);

ds5_input in;
ds5_controller_input(pad, &in);
if (in.buttons & DS5_BUTTON_CROSS) { /* ... */ }

ds5_haptics_free(h);
ds5_controller_free(pad);
```

The full program, including an offline self-check used in CI, is
[`bindings/c/example.c`](https://github.com/iamkaf/ds5-native/blob/main/bindings/c/example.c):

```sh
cargo build --release -p ds5-native-ffi
cc bindings/c/example.c -Icrates/ds5-native-ffi/include -Ltarget/release -lds5native -o example
LD_LIBRARY_PATH=target/release ./example
```

## Hotplug

```c
ds5_hub *hub;
ds5_hub_new(&hub);
ds5_hub_event ev;
while (ds5_hub_poll_event(hub, &ev)) {
    if (ev.kind == DS5_HUB_CONNECTED || ev.kind == DS5_HUB_RECONNECTED) {
        /* keep ev.controller; free it when done */
    } else if (ev.controller) {
        ds5_controller_free(ev.controller);
    }
}
```

Each event gives you a fresh handle. Use `ds5_controller_same_as(a, b)` to match it to one you
kept, even if the controller lacks a Bluetooth address. Free each handle once. A reconnected
controller keeps its lights, triggers and playing haptics.

## Bring your own HID: sessions

If your engine already reads the controller, use a `ds5_session`: pass it input and feature
reports, call `ds5_session_tick` every `DS5_SESSION_TICK_US` microseconds while
`ds5_session_wants_tick` is true, and send each report `ds5_session_poll` returns.
