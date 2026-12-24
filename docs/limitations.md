# Known limitations

Open problems, what is known about each, and how it could be solved. Measurements are from a
DualSense (CFI-ZCT1) with firmware 06.30.

## USB haptics latency is about 90 ms

**Status.** Measured with `ds5-diag latency`: median 92-96 ms from `play()` to motion over USB,
on both Windows (WASAPI shared mode) and Linux (ALSA, opened directly with a 20 ms buffer).
Bluetooth measures 30 ms.

**Cause.** Not known. Our own buffer accounts for up to 20 ms on Linux and 10 ms on Windows.
Linux (without a sound server) and Windows (through its audio engine) measure about the same,
which suggests that part of the delay is inside the controller, but that has not been shown.
WASAPI exclusive mode at the device's minimum period produced chopped, stretched output on
firmware 06.30, so it is not used.

**Workarounds and possible fixes.** Start strong, predictable events a few frames early
when the game knows them in advance (a reload, a scripted explosion). Over USB, investigate
smaller isochronous buffering on Linux (`nrpacks`-style driver parameters) and
`IAudioClient3` on Windows. Whether the controller accepts the Bluetooth haptics report over
USB HID is untested; if it does, it would offer Bluetooth's latency over a cable.

## Linux USB audio needs the sound card to be free

**Status.** USB haptics and the speaker open the controller's ALSA card directly (`hw:N,0`) for
the lowest latency. If PipeWire or PulseAudio is playing through that card at that moment,
opening fails with "device busy". The library then falls back to rumble emulation and
reports the reason in `Controller::audio_status`. Sound servers release idle cards after a
few seconds, so this mostly happens when something else is using the controller's speaker.

**Possible fixes.** A PipeWire client backend targeting the controller's node in its 4-channel
profile. Or the ALSA `pipewire` plugin with `NODE=` set to that node. Both need the sound
server to expose the card as 4 channels (an "Analog Surround 4.0" or "Pro Audio" profile)
instead of stereo.

## Output state is not read back

**Status.** Input bytes that other projects describe as echoing the output state (a host
timestamp, the active trigger effect family) did not change in response to our reports on
firmware 06.30. Lights and trigger effects are therefore confirmed by hand (`ds5-diag demo`).
Haptics, rumble and audio are confirmed automatically by `ds5-diag selftest`.

## Other software can write to the controller too

On Linux, the kernel's `hid-playstation` driver sends its own output reports: player LEDs at
connect time, audio routing when headphones are plugged in, and rumble for programs using the
force-feedback API. Steam Input does the same on every platform. ds5-native only sends a field
group when it changes, so a later write from someone else wins until the game changes that
group again. Set `Options::grab_os_input` on Linux to stop desktop programs from *reading* the
controller. Nothing stops other programs from *writing* to it.

## Bluetooth speaker and microphone are experimental

**Status.** Both are implemented following dualsense-neo's measurements, and need the system's
libopus at runtime. `ds5-diag selftest` checks the speaker-to-microphone loop on a
Bluetooth-connected controller under Linux.

**Known issues.**
- The speaker runs open-loop against the controller's 45 kHz clock. A crystal offset of about
  200 ppm drifts the controller's buffer over minutes, which can cause glitches in long
  continuous playback. A closed loop would fix it, but the controller exposes no buffer-level
  signal.
- Bluetooth audio packets share the link with input reports. The speaker stream uses about
  250 kbit/s.
- On Windows, ship `opus.dll` next to the game to enable it.

## Buffer depth semantics are partly unknown

The Bluetooth haptics config byte trades latency for robustness, but its values are not
linear: `0x04` and `0x0C` produced no output at all, while `0x08`, `0x10`, `0x20`, `0x40`
and `0xFF` worked. `BufferDepth` exposes the measured presets and a raw escape hatch.

## DualSense Edge is untested

The Edge's product ID, four extra buttons and its reports are handled as documented elsewhere,
but no Edge has been tested. The Edge's profile reports, stick and trigger-stop readouts and
its 64-byte USB output extension are not implemented.

## macOS is untested with a controller

The crate compiles and its unit tests pass on macOS. HID goes through IOHIDManager (via
`hidapi`), opened twice without exclusive access. Whether macOS delivers the 142-byte
Bluetooth haptics reports at the needed rate is unknown. USB audio is not implemented on
macOS. A CoreAudio backend would be needed for USB HD haptics, and until then USB haptics
use rumble emulation.

## Several wired controllers on Windows

The WASAPI backend picks the first audio endpoint named like a DualSense. With two wired
controllers, both send haptics to the same one. Matching the endpoint's container ID against
the HID device's would fix it. Linux matches by USB device and is not affected.

## Adaptive trigger frequencies

Trigger vibration frequencies are passed through as bytes. How closely the motors follow
them across the full 1-255 Hz range has not been measured.
