# Where each claim comes from

Notes for [How the PS5 controller plays a vibration](https://iamkaf.github.io/ds5-native/paper/).

`python3 scripts/check.py` recomputes every number marked **check** from `data/measurements.json` or from the byte layouts. It needs only Python and no controller.

"Dev log" is the log of the session on 30 November 2026 in which the library was written. Its readings are in `data/measurements.json`. With a controller, `ds5-diag selftest` and `ds5-diag latency 10` give the same kind of readings.

## Measured by this project

| Claim in the paper | Evidence | How to repeat it |
| -- | -- | -- |
| 30 ms Bluetooth, 96 ms USB Linux, 92 ms USB Windows | dev log; same figures in `docs/compatibility.md` | `ds5-diag latency 10`; method in `crates/ds5-diag/src/selftest.rs`, `onset_ms` |
| Bluetooth and Linux USB used the same controller, Windows another | hardware words `0x617` and `0x514` in the dev log | `ds5-diag info` |
| Default depth is 16 | `protocol/bt_audio.rs`, `BufferDepth::Low` | read it |
| Chrome 40 ms (39, 39, 40, 40, 41) | dev log; `docs/compatibility.md` | the repository's web demo |
| Depth table | dev log, a one-off script; three runs a value; threshold about 49 mg, not the 60 mg of `ds5-diag` | send `0x32` at each depth with the paper's Python function |
| 17 ms + 0.72 ms a step | **check**, 13 runs, worst miss 13.7 ms. Two runs at depth 32 (2.0 and 1.4 ms) left out as false starts | |
| Steady tone: 2/91 slices weak at 8, silent at 12 | dev log | same |
| 141-byte report gives 6.5% | **check**, 118.6 / 1835.8 mg, one run | send the report one byte short |
| 60 Hz 1,836 mg, 150 Hz 678 mg, 37% | **check**, first probe, amplitude 0.9, depth 255 | |
| Strength table, Bluetooth and USB | dev log, one self-test each; `docs/compatibility.md` gives the same or later values | `ds5-diag selftest` |
| Haptics silent after zeros with flags | dev log, one run each way, same script before and after the fix. This script never called `stop_all` | play a tone, send rumble, send zeros with flags, play a tone |
| Same over USB after the fix | self-test: 1,119 mg (Linux), 1,248 mg (Windows) after rumble | `ds5-diag selftest` |
| Test that passed at 38 mg; then 8 against 1,218; second bug in `stop_all` | dev log. The 38 mg reading had both bugs present | |
| Exclusive mode: 576 against 1,243 mg, 4 ms | dev log, one self-test, two bursts, ten latency runs | not in the released code |
| 251 and 776 reports a second; 1.000 to 1.012 g | dev log, `docs/protocol.md` | `ds5-diag selftest` |
| Trigger stays on when a page closes, 3 of 3; stays after a kill | commit `ce9956e` and `docs/web.md`. Bluetooth, Chrome on Linux | |
| Light bug after reconnection | commit `800e94d` | |
| One report per 10 ms | commit `4b3c74c` | |
| Trigger feel checked by hand | `docs/compatibility.md` (Linux, USB) | `ds5-diag demo` |
| 20 ms and 10 ms host buffers | `audio/alsa.rs`, `audio/wasapi.rs` | read them |
| Speaker cards, "device busy", name on Windows | `docs/limitations.md`, `docs/protocol.md` | |

## Worked out, not measured

| Claim | Evidence |
| -- | -- |
| Noise loses 4× amplitude at 48 kHz | theory (√16) and a simulation: 3.95, **check**. Fix in commit `8404021`, test `noise_effects_keep_their_actuator_band_energy_over_usb` |
| One noise signal for a panned footstep | commit `4becafb` |
| Checksum `96 0C E2 26`, trigger bytes, data rates, 24 minutes | **check**, and the Python function printed in the paper was run |
| A light-only report should end rumble | inferred from the all-zero report that does; the paper says it is untested |
| Linux stops rumble with zeros and flags on | read in `hid-playstation.c`, `dualsense_output_worker`; untested |
| Sending `0x32` over USB, delay of plain rumble | not tried |

## Other people's work, all opened and read

| Claim | Source |
| -- | -- |
| Input map, common block, checksum seeds, calibration, `0x0215` | Linux `drivers/hid/hid-playstation.c` |
| Haptics are voice coils that need PCM | Linux commit `51151098d7ab`, February 2021 |
| Trigger status halves, more field names | Controllers wiki, "Sony DualSense/Data Structures" |
| 10,200,000 ticks, "Leaving emulated rumble bits off…", `0x0224` | SDL `src/joystick/hidapi/SDL_hidapi_ps5.c` |
| Report sizes, 4 channels, 48 kHz, 1 ms and 4 ms intervals | `nondebug/dualsense`, `report-descriptor-*.txt`, `lsusb-descriptor-info.txt`, November 2020 |
| Actuators tuned for about 150 Hz | `nondebug/dualsense`, `web-haptics-polyfill/src`, October 2026 |
| Trigger encodings, warning about three modes | Nielk1, TriggerEffectGenerator gist |
| `0x32` layout, 3,000 Hz, depth always 255, size given as 141 | `egormanga/SAxense`, `SAxense.c` |
| Depth 255 and "about 200 ms" delay (in Chinese) | `awalol/dualsense-bt-haptics` README |
| "AudioBufferLength", 16 to 128 | `awalol/DS5Dongle`, `src/` |
| 45 kHz speaker clock, 478 reports a second | `forgerpl/dualsense-neo`, `SPEC.md` |
| Self-test with the motion sensor, peak near 60 Hz, about 450 reports a second | `Lelisvaldo/godot-dualsense-native`, `docs/PROTOCOL.md` |
