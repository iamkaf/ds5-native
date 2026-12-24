# Web (JavaScript)

```sh
npm install ds5-native
```

The npm package is the ds5-native engine compiled to WebAssembly (about 124 KB, no imports)
plus a small WebHID driver. It needs a Chromium-based browser (Chrome, Edge, Opera) on a
desktop: Firefox and Safari do not implement WebHID. Pages must be served over HTTPS or from
`localhost`.

The [web demo](demo/) shows every feature.

## Connect and play

```js
import { load, DualSense, Surface } from "ds5-native";

const engine = await load(); // fetches ds5native.wasm next to the module

button.onclick = async () => {
  const pad = await DualSense.request(engine); // shows the browser's device picker
  if (!pad) return;
  pad.setLightbar(255, 80, 0);
  pad.setTrigger("right", { mode: "weapon", start: 4, end: 6, strength: 6 });
  pad.haptics.play("footstep", [Surface.drySoil, 0 /* left */, 0.8]).release();

  pad.addEventListener("input", () => {
    const { r2, buttons, gyro } = pad.input;
  });
};
```

`DualSense.request` must run from a user gesture. Afterwards `DualSense.known(engine)` reopens
controllers the site was already given, without a prompt.

Bundlers: import the `.wasm` as an asset URL and pass it to `load`, for example
`load(new URL("ds5-native/ds5native.wasm", import.meta.url))`.

## Leaving the page

Setters queue a change, and a timer sends it within about 10 ms. A page that is closing may
not get that far, so the controller can keep a stiff trigger or the game's light. Reset what
you changed and call `flush()`, which sends it before it returns:

```js
addEventListener("pagehide", () => {
  pad.setTrigger("left", { mode: "off" });
  pad.setTrigger("right", { mode: "off" });
  pad.setLightbar(0, 0, 0);
  pad.flush();
});
```

The same works in an error handler, so a game that stops on an error doesn't leave the
triggers stiff. `close()` also sends what is queued, and closes the device only after those
reports are sent.

Measured in Chrome on Linux over Bluetooth: with `flush()`, the trigger let go when the page
navigated away, reloaded or closed its tab. Without it, navigating away left the trigger stiff
every time. Nothing runs if the browser's process is killed, and the controller then keeps its
last trigger effect until something else changes it. USB is not measured yet.

## Haptics

```js
const rain = pad.haptics.play("rain", [1]);
rain.setParam(0, 0.4);          // intensity, live
rain.stop(0.5);                 // fade out
rain.release();

pad.haptics.tone({ freq: 60, attack: 0.005, decay: 0.25, pan: -0.5 }).release();
pad.haptics.wav(await (await fetch("door.wav")).arrayBuffer()).release();
const kicks = pad.haptics.withDucking(1, 0.6, 0.005, 0.15); // priority, amount, attack, release
kicks.play("impact").release(); // settings apply from the first frame
pad.haptics.masterGain = 0.8;   // player setting
```

Call `.release()` when you finish using a voice handle. Playback continues, so you can
release a one-shot immediately. Stopping a voice still leaves its handle to release.

Effects and their arguments are listed in the package's type definitions and in the
[Haptics guide](haptics.md); the effect library is the same as in every other language.

## Transports

- **Bluetooth**: waveform HD haptics, streamed by the page about every 10.7 ms. Measured onset
  is about 40 ms in a foreground tab. Browsers slow timers in background tabs, which makes
  haptics stutter there.
- **USB**: lights, triggers, rumble and input work. The browser cannot reach the controller's
  USB audio channels, so haptics play through rumble emulation.

## Platform notes

- Linux: Chrome uses `/dev/hidraw*`; most desktops allow it. Otherwise install the
  [udev rule](https://github.com/iamkaf/ds5-native/blob/main/udev/70-ds5-native.rules).
- Close Steam or other software that takes the controller over.

## Without a controller

`OfflineEngine` renders effects to sample buffers, for previews, visualizations or tests:

```js
import { load, OfflineEngine } from "ds5-native";
const off = new OfflineEngine(await load());
off.haptics.play("explosion", [1]).release();
const frames = off.render(6000, 3000); // 2 s at 3 kHz, interleaved left/right
off.free();
```
