# Protocol notes

What ds5-native sends and expects, with the evidence behind it. Offsets count from the report
ID at byte 0. Multi-byte values are little-endian. The encoders live in
`crates/ds5-native/src/protocol/` and each has unit tests with fixed byte vectors.

Labels: **measured** means observed on our hardware (DualSense CFI-ZCT1, firmware 06.30). **Sourced**
means taken from a cited implementation or capture and not contradicted by our measurements.
**Uncertain** means believed but not verified.

## Identification

| | Value |
| -- | -- |
| Vendor | `054C` |
| DualSense | `0CE6` |
| DualSense Edge | `0DF2` (sourced; no Edge tested) |

Over USB the controller is a composite device: HID on interface 3, and a USB Audio Class 1
device with 4-channel 48 kHz 16-bit playback and 2-channel capture.

## Reports by transport

| Report | USB | Bluetooth |
| -- | -- | -- |
| Input | `0x01`, 64 bytes | `0x31`, 78 bytes (reduced `0x01`, 10 bytes, until a feature report is read) |
| Main output | `0x02`, 48 bytes | `0x31`, 78 bytes |
| Haptics / audio | USB audio interface | `0x32`..`0x39`, 142..547 bytes |
| Calibration | feature `0x05`, 41 bytes | same, CRC in the last 4 bytes |
| Pairing info (address) | feature `0x09`, 20 bytes | same |
| Firmware | feature `0x20`, 64 bytes | same |

Bluetooth report sizes were read from the controller's HID descriptor (measured):
`0x31` 78, `0x32` 142, `0x33` 206, `0x34` 270, `0x35` 334, `0x36` 398, `0x37` 462,
`0x38` 526, `0x39` 547.

## Bluetooth CRC

CRC-32 (reflected, polynomial `0xEDB88320`, init and final XOR `0xFFFFFFFF`, as zlib) over one
seed byte followed by the report without its last four bytes, stored in those four bytes.
Seeds: `0xA1` input, `0xA2` output, `0xA3` feature. Test vector: an all-silent `0x32` report
with sequence 0, counter 0 and depth `0xFF` ends in `96 0C E2 26`.

## Input payload

USB carries it at byte 1, Bluetooth at byte 2 (byte 1 is a sequence/tag byte). Offsets below
are within the payload.

| Offset | Field |
| -- | -- |
| 0-3 | left X, left Y, right X, right Y (0..255, 128 centre, Y down) |
| 4, 5 | L2, R2 analog |
| 6 | report counter |
| 7 | low nibble: D-pad (0 = up, clockwise, 8 = released); bits 4-7: square, cross, circle, triangle |
| 8 | L1, R1, L2, R2 (digital), create, options, L3, R3 |
| 9 | bit 0 PS, bit 1 touchpad click, bit 2 mute; Edge: bits 4-7 Fn left, Fn right, left paddle, right paddle |
| 15-20 | gyro pitch, yaw, roll (i16) |
| 21-26 | accelerometer X, Y, Z (i16) |
| 27-30 | sensor clock, 3 ticks per microsecond, wraps |
| 32-35, 36-39 | touch points: bit 7 of byte 0 = not touching, bits 0-6 = id; X 12 bits, Y 12 bits (1920 × 1080) |
| 41, 42 | right, left trigger status (sourced; high nibble = effect state, low nibble = stop position) |
| 52 | low nibble battery level (tenths), high nibble state (0 discharging, 1 charging, 2 full, A/B/F error) |
| 53 | bit 0 headphones, bit 1 headset mic, bit 2 mic muted |

Over Bluetooth, while the microphone streams, report `0x31` also carries microphone audio:
bit 1 of byte 1 marks those reports, which hold one mono 48 kHz Opus frame from byte 3
(sourced from dualsense-neo). The input parser rejects them as gamepad state.

## Calibration

Following Linux `hid-playstation` (sourced): for gyro axis *i*, degrees per second =
raw × (speed₊ + speed₋) / (|plus − bias| + |minus − bias|). For accelerometer axis *i*,
g = 2 × (raw − (plus − range/2)) / range with range = plus − minus. Axes whose calibration is
zero fall back to nominal scales: 2048 / 32767 °/s per unit (about 16 units per °/s) and 8192
units per g. Measured at rest: |a| = 1.000 to 1.012 g.

## Main output (47-byte common block)

USB: `[0x02, common]`. Bluetooth: `[0x31, seq << 4, 0x10, common, 24 zero bytes, CRC]`.

| Offset | Field |
| -- | -- |
| 0 | flags: 0 rumble (v1), 1 rumble/haptics select, 2 right trigger, 3 left trigger, 4 headphone volume, 5 speaker volume, 6 mic volume, 7 audio routing |
| 1 | flags: 0 mute LED, 1 power save / mic mute, 2 lightbar, 3 release LEDs, 4 player LEDs, 6 motor power, 7 audio control 2 |
| 2, 3 | rumble: high-frequency (right), low-frequency (left) |
| 4, 5, 6 | headphone (≤ 0x7F), speaker, mic (≤ 0x40) volume |
| 7 | bits 0-1 mic select; bits 4-5 output path (0 headphones, 1 left to both, 2 headphones + right to speaker, 3 speaker) |
| 8 | mute LED: 0 off, 1 on, 2 pulse |
| 9 | bit 4 mic mute |
| 10-20 | right trigger effect |
| 21-31 | left trigger effect |
| 36 | motor power reduction: low nibble grips, high nibble triggers, 12.5 % steps |
| 37 | speaker preamp gain (bits 0-2) |
| 38 | flags: 0 LED brightness, 1 lightbar setup, 2 rumble v2 (firmware ≥ 2.21, version word `0x0215`) |
| 42 | player LED brightness |
| 43 | player LEDs (bits 0-4), bit 5 instant |
| 44-46 | lightbar R, G, B |

ds5-native sets a group's flag only when that group changed, and never touches groups the game
has not set (`Option` fields in `OutputState`).

**Rumble and HD haptics (measured).** While rumble is non-zero, the report carries the rumble
flags and the actuators run the firmware's rumble emulation, which silences HD haptics.
Stopping rumble is a report *without* those flags. Sending zero motor speeds *with* the flags
keeps the actuators in rumble mode, and HD haptics stay silent (2 mg instead of 1100 mg).

**LEDs over Bluetooth (sourced from SDL).** The firmware owns the LEDs during its pairing
animation. ds5-native waits until the sensor clock passes 10.2 million ticks (3.4 s), sends
"release LEDs" once, then sends the colours. It does so again on every reconnection, reading the
clock only from input reports of the new connection.

## Adaptive triggers

Eleven bytes: a mode, then parameters over ten zones of travel. For per-zone modes, bytes 1-2
hold a mask of active zones and bytes 3-6 hold three bits per zone (strength − 1).
Encodings follow Nielk1's TriggerEffectGenerator (MIT): off `0x05`, feedback `0x21`, weapon
`0x25`, vibration `0x26` (frequency at byte 9), bow `0x22`, galloping `0x23`, machine `0x27`.
Slope and multi-position effects are per-zone encodings of `0x21` and `0x26`.

## Bluetooth haptics (`0x32`)

```text
[0]       0x32
[1]       sequence << 4          shared with output report 0x31
[2..11]   0x91 0x07 FE 00 00 00 00 depth counter     config sub-packet 0x11
[11..13]  0x92 0x40                                  haptics sub-packet 0x12, 64 bytes
[13..77]  32 frames of signed 8-bit PCM, L R L R ... at 3000 Hz
[77..138] zero
[138..142] CRC (seed 0xA2)
```

One report per 32/3000 s (10⅔ ms). Layout first published by SAxense. Measured on firmware
06.30 over Linux:

| Depth byte | Onset latency | Continuous playback |
| -- | -- | -- |
| `0x04` | no output | |
| `0x08` | ~20 ms | occasional dropouts |
| `0x0C` | no output | |
| `0x10` (default) | ~28-30 ms | clean |
| `0x20` | ~40 ms | clean |
| `0x40` | 50-75 ms | |
| `0xFF` | ~200 ms | |

The report must be the full 142 bytes. A 141-byte write (CRC at the wrong place) produced
only 6.5 % of the vibration (119 mg instead of 1836 mg).

## Bluetooth speaker (`0x35`)

```text
[0]          0x35
[1]          sequence << 4
[2..11]      0x91 0x07 mask 00 00 00 00 depth counter    mask FE, or FF to stream the microphone
[11..13]     0x93 0xC8 (speaker) or 0x96 0xC8 (headphones)
[13..213]    one 200-byte Opus frame
[213..215]   0x92 0x40
[215..279]   32 haptics frames
[279..330]   zero
[330..334]   CRC
```

Opus: 48 kHz nominal stereo, 480-sample frames, 160 kbit/s CBR (exactly 200 bytes). The
controller plays each frame over 10⅔ ms, so its audio clock is effectively 45 kHz.
ds5-native renders speaker audio at 45 kHz and encodes it as 48 kHz frames, which keeps
the pitch right (sourced from dualsense-neo's measurements). The speaker plays the right
channel.

## USB audio

Four channels at 48 kHz: 1-2 speaker and headphone jack, 3-4 left and right actuators. On
Linux ds5-native opens the card directly (`hw:N,0`, 4 channels S16, 20 ms buffer), matched to
the HID device through its USB parent in sysfs. On Windows the endpoint "Speakers (DualSense
Wireless Controller)" mixes at 4 channels by default, and ds5-native opens it in shared mode
with a 10 ms buffer. Both measured a median onset of 92-96 ms; where that time goes is not
known. WASAPI exclusive mode at the device's minimum period produced chopped, stretched output
on firmware 06.30, so it is not used.

`protocol::usb_audio` names the layout, and its `Upsampler` plays 3 kHz haptics, as Bluetooth's
blocks carry them, into the actuators' channels at whatever rate the device was opened at, by
straight lines between frames, for a host that makes its haptics at 3 kHz and has opened the
device itself (with `SessionHaptics::External`, so the session sends no rumble for them). The
freestanding C layer has the same, `ds5p_upsample`, with the session's `external`.

The microphone is 2-channel 48 kHz S16 capture on the same card. With ALSA, capture has to
be started explicitly (`snd_pcm_start`): `snd_pcm_set_params` sets the start threshold to the
whole buffer, which one-period reads never reach.
