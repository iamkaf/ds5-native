# ds5-native (browser)

Sony DualSense HD haptics, adaptive triggers, lights and input in the browser. This is the
[ds5-native](https://github.com/iamkaf/ds5-native) Rust engine compiled to WebAssembly (about
124 KB, no imports) with a small WebHID driver.

- [Web guide](https://iamkaf.github.io/ds5-native/web.html)
- [Live demo](https://iamkaf.github.io/ds5-native/demo/) (Chrome or Edge, DualSense connected)

```js
import { load, DualSense } from "ds5-native";

const engine = await load();
button.onclick = async () => {
  const pad = await DualSense.request(engine); // device picker; needs a user gesture
  pad.setLightbar(255, 80, 0);
  pad.setTrigger("right", { mode: "weapon", start: 4, end: 6, strength: 6 });
  pad.haptics.play("explosion", [1]).release();
};
```

Requires a Chromium-based desktop browser (WebHID) and HTTPS or localhost. Over Bluetooth the
controller gets waveform HD haptics; over USB the browser cannot reach its audio channels, so
haptics play through rumble emulation.

MIT OR Apache-2.0. Not affiliated with Sony.
