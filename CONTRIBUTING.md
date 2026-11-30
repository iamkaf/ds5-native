# Contributing

Thanks for helping. The most valuable contributions are hardware results, because no single
person owns every controller, firmware and platform.

## What fits

- **Hardware reports.** Run `ds5-diag info` and `ds5-diag selftest` and open an issue with the
  output, your OS, transport (USB or Bluetooth) and controller model. Results for the
  DualSense Edge, macOS, Windows over Bluetooth, and firmware other than 06.30 fill gaps in the
  [compatibility matrix](docs/compatibility.md).
- **Protocol fixes and findings**, with evidence: a capture, a measurement, or a source you are
  allowed to cite. Label what you measured versus what you read elsewhere.
- **Bug fixes**, especially around reconnection, platform I/O and audio devices.
- **Haptic effects** for `haptics::effects`, when they are general (not tied to one game) and
  tested on a controller.
- **Documentation** corrections.

## Out of scope

- Code copied from GPL-licensed drivers or from projects whose license does not allow it. The
  crate is MIT OR Apache-2.0; reimplement from documented facts and credit the source.
- Other controllers (DualShock 4, Xbox, Switch). This crate is DualSense-only.
- Features that need a background service, kernel module or companion application.
- New runtime dependencies for the library, unless they replace a lot of code or are needed
  for a platform. `ds5-diag` may use dependencies more freely, but it currently has none.

## Setup

You need Rust 1.85 or later (CI uses 1.100.0). There are no native build dependencies for the
library. The bindings need a C compiler, the .NET 8 SDK and Node 24 respectively.

```sh
git clone https://github.com/iamkaf/ds5-native
cd ds5-native
cargo test --workspace
```

On Linux, if `cargo run -p ds5-diag -- list` cannot open the controller, install
`udev/70-ds5-native.rules` as described in the README.

## Checks

CI runs these on Linux, Windows and macOS. Run them before opening a pull request:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo doc -p ds5-native --no-deps --locked   # with RUSTDOCFLAGS="-D warnings"
```

The bindings have their own checks, also run in CI:

```sh
# C (Linux and macOS)
cargo build -p ds5-native-ffi
cc -std=c99 -Wall -Wextra -Werror -pedantic bindings/c/example.c \
  -Icrates/ds5-native-ffi/include -Ltarget/debug -lds5native -o target/debug/c-example
LD_LIBRARY_PATH=target/debug ./target/debug/c-example --offline

# C# (.NET 8 SDK)
dotnet run --project bindings/csharp/Example -c Release -- --offline

# Web (Node 24, the wasm32-unknown-unknown Rust target)
cd web && npm ci && npm run build:wasm && npm run fmt:check && npm run lint && npm run typecheck && npm test
```

The C header `crates/ds5-native-ffi/include/ds5_native.h` is written by hand: change it together
with `crates/ds5-native-ffi/src`, and keep the C#, JavaScript and layout tests in step.

The docs site is built with mdBook from `docs/` (`mdbook build site`) and deployed by the
`pages` workflow.

The unit tests need no controller. Hardware checks are manual:

```sh
cargo run --release -p ds5-diag -- selftest   # controller resting on a table, about 15 s
cargo run --release -p ds5-diag -- demo       # every feature, by hand
```

`selftest` vibrates the controller and plays a tone through its speaker.

## Pull requests

- Keep each pull request to one change, with tests where the change is testable without
  hardware (protocol encoders and decoders, the mixer, effects rendered offline).
- Say what you tested on hardware: OS, transport, model, firmware, and the `selftest`
  result before and after if the change touches I/O or haptics.
- Update `docs/compatibility.md`, `docs/protocol.md` or `docs/limitations.md` when your
  change moves something between verified, untested and unsupported.
- `unsafe` code needs a `// SAFETY:` comment; clippy enforces it.

## Security

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md), not in an issue.
