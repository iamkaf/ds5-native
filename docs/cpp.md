# C++

`ds5_native.hpp` is a header-only C++17 wrapper over the [C API](c.md). It adds move-only
RAII handles, `enum class` types, a `ds5::error` exception and typed helpers for effects and
triggers. You still link the same `ds5native` library; nothing is compiled into your program
beyond the header.

It needs C++17 and no other dependency. It builds cleanly with `-Wall -Wextra -Wpedantic
-Werror` on g++ and clang++.

## Get the files

Each [GitHub release](https://github.com/iamkaf/ds5-native/releases) has an archive per
platform with `include/ds5_native.h` and the libraries (see [C](c.md#get-the-library)). The
archives do not contain the wrapper: take
[`bindings/cpp/include/ds5_native.hpp`](https://github.com/iamkaf/ds5-native/blob/main/bindings/cpp/include/ds5_native.hpp)
from the repository and put it next to `ds5_native.h`. Use the header from the same tag as
the library you link.

## Build

With any compiler:

```sh
c++ -std=c++17 -Iinclude example.cpp -Llib -lds5native -o example
LD_LIBRARY_PATH=lib ./example
```

With CMake, add `bindings/cpp` as a subdirectory (or copy the two headers into your tree)
and link the interface target:

```cmake
add_subdirectory(ds5-native/bindings/cpp)   # defines ds5native::cpp
target_link_libraries(game PRIVATE ds5native::cpp ds5native)
```

`ds5native::cpp` sets `cxx_std_17` and the include directories (`bindings/cpp/include` and
the C header from `crates/ds5-native-ffi/include`). It does not link the library; point
`target_link_directories` or an imported target at the archive you unpacked. When you build
inside the repository, the example target is on by default and finds the library in
`DS5_NATIVE_LIB_DIR` (default `target/debug`); turn it off with `-DDS5_BUILD_EXAMPLE=OFF`:

```sh
cargo build -p ds5-native-ffi
cmake -S bindings/cpp -B build
cmake --build build
./build/ds5_cpp_example --offline
```

## Example

```cpp
#include "ds5_native.hpp"

try {
    ds5::Controller pad = ds5::Controller::open_first();
    pad.set_lightbar(255, 80, 0);
    pad.set_trigger(ds5::TriggerSide::Right, ds5::TriggerEffect::weapon(4, 6, 6));  // start, end, strength

    ds5::Haptics h = pad.haptics();
    h.footstep(ds5::Surface::Gravel, ds5::Foot::Left, 0.8f);

    ds5::Voice engine = h.engine(900.0f);
    engine.set_param(0, 4500.0f);   // rev it
    engine.stop(0.3f);

    ds5::Input in = pad.input();
    if (in.pressed(ds5::Button::Cross)) { /* ... */ }
} catch (const ds5::error& e) {
    std::fprintf(stderr, "%s\n", e.what());
}
```

The full program, including an offline self-check used in CI, is
[`bindings/cpp/example.cpp`](https://github.com/iamkaf/ds5-native/blob/main/bindings/cpp/example.cpp).

## Handles and ownership

`Controller`, `Hub`, `Haptics`, `Voice`, `Engine` and `Session` own their native handle and
free it in the destructor. They are move-only. A moved-from or default-constructed object is
empty: query methods return neutral values (`Voice::playing()` is false, `Controller::input()`
is zeroed), setters do nothing, and methods that need a handle throw `ds5::error` with status
`InvalidArgument`. There is no way to double free.

As in the C API, handles are independent. `Controller::haptics()`, `speaker()`,
`Engine::haptics()` and `Session::haptics()` each return a new `Haptics` front end for the
same mixer, and it may outlive the object it came from. Destroying a `Voice` does not stop
the sound; call `Voice::stop()`.

## Errors

Every call that can fail throws `ds5::error`, derived from `std::runtime_error`.
`what()` is the text of `ds5_last_error()` and `status()` is a `ds5::Status`:
`NotFound`, `Permission`, `Io`, `InvalidArgument`, `Unsupported` or `Internal`.

```cpp
try {
    auto pad = ds5::Controller::open_first();
} catch (const ds5::error& e) {
    if (e.status() == ds5::Status::NotFound) { /* no controller */ }
}
```

Calls that cannot fail in the C API (lights, rumble, voice setters, `Session::tick`) are
`noexcept`. Trigger factories throw `InvalidArgument` for a parameter outside 0..255; the
library checks the ranges proper (for example a weapon start of 2..7) when you call
`encode()` or `set_trigger()`.

Passing an `Effect`, `Surface` or other enum value that the library does not define is
undefined behaviour for the casts to the C enums, as it would be in C; use the named values.

## Input

`ds5::Input` wraps `ds5_input` (`raw()` gives the C struct). Sticks and analog triggers are
normalized: `left_stick()` and `right_stick()` return `{x, y}` in -1..1 with positive y down,
`l2()` and `r2()` return 0..1. `pressed(Button)` is true when all bits of the mask are held,
and `Button` supports `|`, `&`, `^` and `~`. `touches()`, `gyro_dps()`, `accel_g()`,
`battery_percent()` and `charge_state()` cover the rest.

To read every report instead of the latest state, keep a cursor:

```cpp
std::uint64_t cursor = 0;
pad.read_inputs(cursor);               // 0 on first use: moves the cursor to the newest report
for (const ds5::Input& in : pad.read_inputs(cursor)) { /* reports since the last call */ }
```

## Triggers

`ds5::TriggerEffect` has a factory per mode: `off`, `feedback`, `weapon`, `vibration`,
`multi_feedback`, `slope`, `multi_vibration`, `bow`, `galloping`, `machine` and `raw`.
`encode()` returns the 11-byte block and throws on invalid parameters.

## Haptics

```cpp
ds5::Haptics h = pad.haptics();
h.play(ds5::Effect::Footstep, {float(ds5::Surface::Wood), 1.0f, 0.8f});  // generic form
h.footstep(ds5::Surface::Wood, ds5::Foot::Right, 0.8f);                    // typed helper
h.explosion(1.0f);
auto kicks = h.with_ducking(1, 0.6f, 0.005f, 0.15f); // priority, amount, attack, release
kicks.impact(); // settings apply from the first frame

ds5::Voice rain = h.rain(0.6f);   // looping effects run until stopped
rain.set_gain(0.5f);
rain.stop(1.0f);

h.tone(ds5::Tone::glide(ds5::Wave::Sine, 80, 40, 0.2f));
h.pcm(frames, 3000);              // std::vector<float>, interleaved L/R
h.wav(bytes);                     // std::vector<uint8_t> or pointer + size
h.set_master_gain(0.7f);
h.stop_all();
```

Effect arguments and voice parameters are the ones in the [C header](c.md) and
[Haptics](haptics.md). The speaker and microphone work the same way: `pad.speaker()` returns
a `Haptics`, and `mic_start()`, `mic_read()` and `mic_stop()` read mono 48 kHz floats.

## Offline engine

```cpp
ds5::Engine engine;
ds5::Haptics h = engine.haptics();
ds5::Voice v = h.footstep(ds5::Surface::Gravel, ds5::Foot::Right, 1.0f);
std::vector<float> frames(3000 * 2);       // interleaved stereo
engine.render(frames, 3000.0f);            // true if anything plays
```

## Hotplug

```cpp
ds5::Hub hub;
while (std::optional<ds5::HubEvent> ev = hub.poll_event()) {
    switch (ev->kind) {
    case ds5::HubEventKind::Connected:
    case ds5::HubEventKind::Reconnected:
        pads.push_back(std::move(ev->controller));
        break;
    case ds5::HubEventKind::OpenFailed:
        std::fprintf(stderr, "%s\n", ev->message.c_str());
        break;
    default:
        break;   // Disconnected: ev->controller is yours; it is freed when ev goes out of scope
    }
}
```

## Bring your own HID: sessions

`ds5::Session` is the driver without I/O. Pass it feature reports (`handle_feature`) and
input reports (`handle_input`), call `tick()` every `ds5::session_tick_interval` while
`wants_tick()` is true, and send each non-empty report `poll()` returns:

```cpp
ds5::Session s(ds5::Transport::Bluetooth);
std::vector<std::uint8_t> report = s.poll();   // the first state report: 78 bytes, id 0x31
```

## Threading

As in C, everything is thread-safe except `Session`, which belongs to one thread at a time.
`ds5_last_error()` is thread-local; `ds5::error` copies it when thrown, so the message is
safe to keep. A single wrapper object must not be moved or destroyed while another thread
is using it. The device types are unavailable in a WebAssembly build.
