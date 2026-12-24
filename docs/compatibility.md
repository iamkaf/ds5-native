# Compatibility matrix

What works where, and how we know.

| Mark | Meaning |
| -- | -- |
| ✅ | Verified on hardware: measured by `ds5-diag selftest` or confirmed by hand. |
| ☑️ | Implemented and tested without a controller (unit tests, CI build), not yet on hardware. |
| 🧪 | Experimental: works in testing but has known open issues (see [limitations](limitations.md)). |
| ❌ | Not supported. |

Hardware used: DualSense CFI-ZCT1, firmware 06.30 (two units). Linux: Fedora 44, kernel 7.2,
BlueZ via uhid, `hid-playstation` loaded. Windows: Windows 11 (build 26200), Steam running. macOS: no
hardware tested.

## By platform and transport

| Feature | Linux USB | Linux BT | Windows USB | Windows BT | macOS USB | macOS BT |
| -- | :-: | :-: | :-: | :-: | :-: | :-: |
| Discovery, open, firmware, address | ✅ | ✅ | ✅ | ☑️ | ☑️ | ☑️ |
| Input reports (rate, CRC, full mode) | ✅ | ✅ | ✅ | ☑️ | ☑️ | ☑️ |
| Buttons, sticks, triggers | ✅ | ☑️ | ☑️ | ☑️ | ☑️ | ☑️ |
| Gyroscope, accelerometer (calibrated) | ✅ | ✅ | ✅ | ☑️ | ☑️ | ☑️ |
| Touchpad, two points | ✅ | ☑️ | ☑️ | ☑️ | ☑️ | ☑️ |
| Battery | ✅ | ✅ | ✅ | ☑️ | ☑️ | ☑️ |
| Lightbar, player LEDs, mute LED | ✅ | ☑️ | ☑️ | ☑️ | ☑️ | ☑️ |
| Adaptive triggers | ✅ | ☑️ | ☑️ | ☑️ | ☑️ | ☑️ |
| Classic rumble | ✅ | ✅ | ✅ | ☑️ | ☑️ | ☑️ |
| HD haptics, both actuators | ✅ ALSA | ✅ report `0x32` | ✅ WASAPI | ☑️ | ❌ rumble fallback | ☑️ |
| HD haptics onset latency | 92-96 ms 🧪 | 29-35 ms | 88-96 ms 🧪 | | | |
| Speaker / headphones | ✅ | ✅ 🧪 Opus | ✅ | ☑️ 🧪 | ❌ | ☑️ 🧪 |
| Microphone | ✅ | ✅ 🧪 Opus | ✅ | ☑️ 🧪 | ❌ | ☑️ 🧪 |
| Hotplug and reconnection (`Hub`) | ✅ | ✅ | ☑️ | ☑️ | ☑️ | ☑️ |
| USB → Bluetooth switch keeps the handle | ✅ | ✅ | ☑️ | ☑️ | ☑️ | ☑️ |
| Hide input from the desktop | ✅ evdev grab | ✅ evdev grab | ❌ | ❌ | ❌ | ❌ |

Rows confirmed by hand (buttons, touchpad, lights, triggers, the haptic effect library) were
checked with `ds5-diag demo` on Linux over USB; the self-test covers the rest. The speaker and
microphone are verified together: the microphone hears a tone played through the speaker.

## Measurements

From `ds5-diag selftest` with the controller resting on a table. Vibration is accelerometer RMS
around its mean in milli-g.

| | Linux BT | Linux USB | Windows USB |
| -- | -- | -- | -- |
| Input rate | 776 reports/s | 251 reports/s | 251 reports/s |
| Rest | 2.2-4 mg | 1.6 mg | 2.2 mg |
| HD 60 Hz, gain 0.8 | 1160-1220 mg | 1082 mg | 1243 mg |
| HD left only / right only | 657 / 914 mg | 490 / 966 mg | 565 / 1053 mg |
| HD 150 Hz | 355 mg | 199 mg | 261-302 mg |
| Classic rumble, full | 455 mg | 427 mg | 500 mg |
| HD after rumble stops | 1198 mg | 1119 mg | 1248 mg |
| Onset latency, median of 10 | 30 ms (29-35) | 96 ms (92-96) | 92 ms (88-96) |
| Speaker → microphone, 1 kHz | -5.9 dBFS vs -120 dBFS quiet | -2.7 vs -17.6 dBFS | -16.9 vs -86 dBFS |

The left and right figures differ because the accelerometer sits nearer the right grip.

## In the browser

The npm package drives the controller over WebHID with the same engine. Measured with the
web demo's measurement in Chrome on Linux, controller on Bluetooth:

| | Chrome (WebHID), Linux BT |
| -- | -- |
| Input rate | 765 reports/s |
| Rest | 2.7 mg |
| HD 60 Hz, gain 0.8 | 1119 mg |
| Onset latency, median of 5 | 40 ms (39-41) |
| Haptic blocks / late ticks / send errors | 441 / 0 / 0 |

That is about 10 ms more than native, probably the browser's timer and IPC. Over USB the browser
cannot open the controller's audio channels, so haptics use rumble emulation there; Windows
and macOS browsers are untested.

## Models

| Model | Status |
| -- | -- |
| DualSense (CFI-ZCT1), firmware 06.30 | ✅ |
| DualSense, other firmware | ☑️ the rumble v2 flag is chosen from the firmware version |
| DualSense Edge (CFI-ZCP1) | ☑️ IDs and extra buttons handled; profiles and Edge-only output not implemented |

## Not supported

- DualShock 4 and other controllers.
- PlayStation-specific features with no host-side protocol, such as the controller's
  firmware update.
- Edge profile editing and back-button remapping.

Reports that fill blank cells are welcome; see [CONTRIBUTING.md](https://github.com/iamkaf/ds5-native/blob/main/CONTRIBUTING.md).
