// ds5-native for the browser: the ds5-native engine compiled to WebAssembly, driven over WebHID.
//
// Works in Chromium-based browsers (Chrome, Edge, Opera) on desktop. Over Bluetooth the
// controller gets waveform HD haptics; over USB the browser cannot reach the controller's audio
// channels, so haptics play through rumble emulation.

const VENDOR_SONY = 0x054c;
const PRODUCTS = [0x0ce6, 0x0df2];
const TICK_MS = 10.667;
const MAX_REPORT = 547;

/** Effect identifiers, in the order of the C `ds5_effect` enum. */
export const Effect = Object.freeze({
  footstep: 0,
  impact: 1,
  hit: 2,
  explosion: 3,
  gunshot: 4,
  automaticFire: 5,
  reload: 6,
  dryFire: 7,
  rain: 8,
  wind: 9,
  thunder: 10,
  earthquake: 11,
  engine: 12,
  road: 13,
  heartbeat: 14,
  uiTick: 15,
  uiConfirm: 16,
  uiError: 17,
  oscillator: 18,
});

export const Surface = Object.freeze({
  concrete: 0,
  wood: 1,
  metal: 2,
  grass: 3,
  gravel: 4,
  sand: 5,
  snow: 6,
  water: 7,
  mud: 8,
  ice: 9,
  glass: 10,
  leaves: 11,
  drySoil: 12,
});

export const Gun = Object.freeze({ pistol: 0, rifle: 1, shotgun: 2, smg: 3, sniper: 4 });

export const Wave = Object.freeze({ sine: 0, square: 1, triangle: 2, saw: 3, noise: 4 });

export const Button = Object.freeze({
  square: 1 << 0,
  cross: 1 << 1,
  circle: 1 << 2,
  triangle: 1 << 3,
  l1: 1 << 4,
  r1: 1 << 5,
  l2: 1 << 6,
  r2: 1 << 7,
  create: 1 << 8,
  options: 1 << 9,
  l3: 1 << 10,
  r3: 1 << 11,
  ps: 1 << 12,
  touchpad: 1 << 13,
  mute: 1 << 14,
  up: 1 << 15,
  right: 1 << 16,
  down: 1 << 17,
  left: 1 << 18,
  edgeFnLeft: 1 << 19,
  edgeFnRight: 1 << 20,
  edgePaddleLeft: 1 << 21,
  edgePaddleRight: 1 << 22,
});

const TRIGGER_MODES = {
  off: [0, []],
  feedback: [1, ["start", "strength"]],
  weapon: [2, ["start", "end", "strength"]],
  vibration: [3, ["start", "amplitude", "frequency"]],
  multiFeedback: [4, []],
  slope: [5, ["start", "end", "startStrength", "endStrength"]],
  multiVibration: [6, ["frequency"]],
  bow: [7, ["start", "end", "strength", "snap"]],
  galloping: [8, ["start", "end", "firstFoot", "secondFoot", "frequency"]],
  machine: [9, ["start", "end", "amplitudeA", "amplitudeB", "frequency", "period"]],
};

/** A loaded WebAssembly engine. Load once and share between controllers. */
export class Engine {
  /** @param {WebAssembly.Instance} instance */
  constructor(instance) {
    this.x = instance.exports;
    this.scratch = this.x.ds5_alloc(1024);
  }

  get memory() {
    return new Uint8Array(this.x.memory.buffer);
  }

  get view() {
    return new DataView(this.x.memory.buffer);
  }

  /** The library version as "major.minor.patch". */
  version() {
    const v = this.x.ds5_version();
    return `${v >> 16}.${(v >> 8) & 0xff}.${v & 0xff}`;
  }

  lastError() {
    const p = this.x.ds5_last_error();
    const m = this.memory;
    let end = p;
    while (m[end] !== 0) end++;
    return new TextDecoder().decode(m.subarray(p, end));
  }

  check(status, what) {
    if (status !== 0) throw new Error(`${what}: ${this.lastError() || `status ${status}`}`);
  }
}

/**
 * Loads the engine. By default the .wasm file next to this module is fetched.
 * @param {string | URL | BufferSource} [source]
 */
export async function load(source = new URL("./ds5native.wasm", import.meta.url)) {
  let module;
  if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) {
    module = await WebAssembly.compile(source);
  } else if (typeof fetch === "function") {
    const response = await fetch(source);
    module = await (WebAssembly.compileStreaming
      ? WebAssembly.compileStreaming(Promise.resolve(response))
      : WebAssembly.compile(await response.arrayBuffer()));
  } else {
    throw new Error("pass the .wasm bytes to load() where fetch is unavailable");
  }
  return new Engine(await WebAssembly.instantiate(module, {}));
}

function checkPriority(priority) {
  if (!Number.isInteger(priority) || priority < -2147483648 || priority > 2147483647) {
    throw new RangeError("priority must be a signed 32-bit integer");
  }
}

/** A playing sound or effect. */
export class Voice {
  constructor(engine, ptr) {
    this.e = engine;
    this.ptr = ptr;
  }
  setGain(gain) {
    this.e.x.ds5_voice_set_gain(this.ptr, gain);
    return this;
  }
  /** -1 left grip only, 0 both, 1 right grip only. */
  setPan(pan) {
    this.e.x.ds5_voice_set_pan(this.ptr, pan);
    return this;
  }
  /** Higher priorities duck lower ones. Integer from -2147483648 to 2147483647, default 0. */
  setPriority(priority) {
    checkPriority(priority);
    this.e.x.ds5_voice_set_priority(this.ptr, priority);
    return this;
  }
  /** Reduce lower-priority voices by amount (0 off, 1 mute). Ramp times in seconds. */
  setDucking(amount, attack, release) {
    this.e.x.ds5_voice_set_ducking(this.ptr, amount, attack, release);
    return this;
  }
  /** Live parameter 0..3 read by continuous effects (rain intensity, engine rpm...). */
  setParam(index, value) {
    this.e.x.ds5_voice_set_param(this.ptr, index, value);
    return this;
  }
  stop(fadeSeconds = 0.01) {
    this.e.x.ds5_voice_stop(this.ptr, fadeSeconds);
  }
  get playing() {
    return this.e.x.ds5_voice_is_playing(this.ptr) === 1;
  }
  /** Releases the handle (the sound keeps playing). */
  release() {
    if (this.ptr) this.e.x.ds5_voice_free(this.ptr);
    this.ptr = 0;
  }
}

/** Plays haptics into a session or an offline engine. */
export class Haptics {
  constructor(engine, ptr, ducking = null) {
    this.e = engine;
    this.ptr = ptr;
    this.ducking = ducking;
  }

  /** Plays through the same mixer with these settings from the first frame. */
  withDucking(priority, amount, attack, release) {
    checkPriority(priority);
    return new Haptics(this.e, this.ptr, [priority, amount, attack, release]);
  }

  #voice(start, what) {
    const { x, scratch } = this.e;
    // Keep only JS settings between calls so the caller has no extra handle to release.
    const h = this.ducking ? x.ds5_haptics_with_ducking(this.ptr, ...this.ducking) : this.ptr;
    try {
      this.e.check(start(h), what);
      return new Voice(this.e, this.e.view.getUint32(scratch, true));
    } finally {
      if (this.ducking) x.ds5_haptics_free(h);
    }
  }

  /**
   * Plays a library effect.
   * @param {keyof typeof Effect | number} effect
   * @param {number[]} [args] effect arguments, see the README
   */
  play(effect, args = []) {
    const id = typeof effect === "number" ? effect : Effect[effect];
    if (id === undefined) throw new Error(`unknown effect ${effect}`);
    const { x, scratch } = this.e;
    const argsPtr = scratch + 16;
    const v = this.e.view;
    args.slice(0, 8).forEach((a, i) => v.setFloat32(argsPtr + i * 4, a, true));
    return this.#voice(
      (h) => x.ds5_haptics_play_effect(h, id, argsPtr, Math.min(args.length, 8), scratch),
      `play ${effect}`,
    );
  }

  /** A tone: { wave, freq, freqEnd, attack, hold, decay, gain, pan } (seconds, Hz). */
  tone({
    wave = "sine",
    freq = 60,
    freqEnd = freq,
    attack = 0.005,
    hold = 0,
    decay = 0.2,
    gain = 0.8,
    pan = 0,
  } = {}) {
    const { x, scratch } = this.e;
    const t = scratch + 64;
    const v = this.e.view;
    v.setUint32(t, typeof wave === "number" ? wave : Wave[wave], true);
    [freq, freqEnd, attack, hold, decay, gain, pan].forEach((n, i) =>
      v.setFloat32(t + 4 + i * 4, n, true),
    );
    return this.#voice((h) => x.ds5_haptics_play_tone(h, t, scratch), "tone");
  }

  /** Interleaved stereo float frames (left, right) at `rate` Hz. */
  pcm(frames, rate, loop = false) {
    const { x, scratch } = this.e;
    const bytes = frames.length * 4;
    const p = x.ds5_alloc(bytes);
    new Float32Array(x.memory.buffer, p, frames.length).set(frames);
    try {
      return this.#voice(
        (h) => x.ds5_haptics_play_pcm(h, p, frames.length >> 1, rate, loop ? 1 : 0, scratch),
        "pcm",
      );
    } finally {
      x.ds5_dealloc(p, bytes);
    }
  }

  /** A WAV file (ArrayBuffer or Uint8Array). */
  wav(data, loop = false) {
    const { x, scratch } = this.e;
    const src = data instanceof Uint8Array ? data : new Uint8Array(data);
    const p = x.ds5_alloc(src.length);
    new Uint8Array(x.memory.buffer, p, src.length).set(src);
    try {
      return this.#voice(
        (h) => x.ds5_haptics_play_wav(h, p, src.length, loop ? 1 : 0, scratch),
        "wav",
      );
    } finally {
      x.ds5_dealloc(p, src.length);
    }
  }

  stopAll() {
    this.e.x.ds5_haptics_stop_all(this.ptr);
  }

  set masterGain(gain) {
    this.e.x.ds5_haptics_set_master_gain(this.ptr, gain);
  }

  get activeVoices() {
    return this.e.x.ds5_haptics_active_voices(this.ptr);
  }
}

function decodeInput(v, p) {
  const u8 = (o) => v.getUint8(p + o);
  const touch = (o) => ({
    active: u8(o) === 1,
    id: u8(o + 1),
    x: v.getUint16(p + o + 2, true),
    y: v.getUint16(p + o + 4, true),
  });
  const f3 = (o) => [0, 1, 2].map((i) => v.getFloat32(p + o + i * 4, true));
  const norm = (b) => Math.max(-1, Math.min(1, (b - 127.5) / 127.5));
  return {
    leftStick: { x: norm(u8(0)), y: norm(u8(1)) },
    rightStick: { x: norm(u8(2)), y: norm(u8(3)) },
    l2: u8(4) / 255,
    r2: u8(5) / 255,
    full: u8(7) === 1,
    buttons: v.getUint32(p + 8, true),
    gyro: f3(24),
    accel: f3(36),
    accelRaw: [0, 1, 2].map((i) => v.getInt16(p + 18 + i * 2, true)),
    sensorTimestamp: v.getUint32(p + 48, true),
    touches: [touch(52), touch(58)],
    battery: u8(64),
    charging: ["discharging", "charging", "full", "error", "unknown"][u8(65)] ?? "unknown",
    headphones: u8(66) === 1,
    externalMic: u8(67) === 1,
    micMuted: u8(68) === 1,
  };
}

function writeTrigger(engine, p, effect) {
  const spec = TRIGGER_MODES[effect.mode];
  if (!spec) throw new Error(`unknown trigger mode ${effect.mode}`);
  const [mode, names] = spec;
  const v = engine.view;
  engine.memory.fill(0, p, p + 32);
  v.setUint32(p, mode, true);
  names.forEach((name, i) => v.setUint8(p + 4 + i, effect[name] ?? 0));
  (effect.zones ?? []).slice(0, 10).forEach((z, i) => v.setUint8(p + 10 + i, z));
}

function withTimeout(promise, ms) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error("timed out")), ms);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

// WebHID can report a disconnect before HIDDevice.opened changes.
function watchDisconnects() {
  const hid = globalThis.navigator?.hid;
  const lost = new Set();
  const onDisconnect = (event) => lost.add(event.device);
  hid?.addEventListener?.("disconnect", onDisconnect);
  return {
    lost,
    stop: () => hid?.removeEventListener?.("disconnect", onDisconnect),
  };
}

// Both controllers drive the same WASM session. Only WebHID needs a wakeup on changes.
// A symbol, not a private field, so setters still work when called through a Proxy.
const changed = Symbol("changed");

class ControllerSession extends EventTarget {
  constructor(engine, transport, onChange) {
    super();
    this.e = engine;
    this.transport = transport;
    this[changed] = onChange;
    this.session = engine.x.ds5_session_new(transport === "usb" ? 0 : 1);
    this.haptics = new Haptics(engine, engine.x.ds5_session_haptics(this.session));
    this.trigBuf = engine.x.ds5_alloc(32);
    this.stats = { inputReports: 0, outputReports: 0, hapticBlocks: 0, lateTicks: 0, errors: 0 };
    this.closed = false;
    this.next = 0;
  }

  /**
   * The haptics block (32 frames, about 10.7 ms) last sent to the grips, interleaved left/right,
   * for visualizers. Silent when nothing plays.
   */
  lastBlock(out = new Float32Array(64)) {
    const x = this.e.x;
    const p = this.e.scratch + 256;
    const n = x.ds5_session_last_block(this.session, p, 32);
    out.set(new Float32Array(x.memory.buffer, p, n * 2));
    out.fill(0, n * 2);
    return out;
  }

  setLightbar(r, g, b) {
    this.e.x.ds5_session_set_lightbar(this.session, r, g, b);
    this[changed]?.();
  }

  /** mask: bits 0..4, left to right. */
  setPlayerLeds(mask, instant = false) {
    this.e.x.ds5_session_set_player_leds(this.session, mask, instant ? 1 : 0);
    this[changed]?.();
  }

  /** "off" | "on" | "pulse" */
  setMuteLed(mode) {
    this.e.x.ds5_session_set_mute_led(this.session, { off: 0, on: 1, pulse: 2 }[mode] ?? 0);
    this[changed]?.();
  }

  /** Classic rumble, 0..255 each. While non-zero, HD haptics are muted by the controller. */
  setRumble(low, high) {
    this.e.x.ds5_session_set_rumble(this.session, low, high);
    this[changed]?.();
  }

  /**
   * Sets an adaptive trigger effect.
   * @param {"left" | "right"} which
   * @param {{ mode: string, [k: string]: any }} effect e.g. { mode: "weapon", start: 4, end: 6, strength: 6 }
   */
  setTrigger(which, effect) {
    writeTrigger(this.e, this.trigBuf, effect);
    this.e.check(
      this.e.x.ds5_session_set_trigger(this.session, which === "left" ? 0 : 1, this.trigBuf),
      "set trigger",
    );
    this[changed]?.();
  }
}

/** A DualSense connected over WebHID. */
export class DualSense extends ControllerSession {
  /** WebHID filters matching every supported controller, for `navigator.hid.requestDevice`. */
  static get filters() {
    return PRODUCTS.map((productId) => ({ vendorId: VENDOR_SONY, productId }));
  }

  /**
   * Shows the browser's device picker. Must be called from a user gesture (a click).
   * @param {Engine} engine
   */
  static async request(engine) {
    if (!("hid" in navigator)) throw new Error("WebHID is not available in this browser");
    const devices = await navigator.hid.requestDevice({ filters: DualSense.filters });
    return devices.length ? DualSense.open(engine, devices[0]) : null;
  }

  /** Previously authorized controllers that opened successfully. */
  static async known(engine) {
    if (!("hid" in navigator)) return [];
    const watch = watchDisconnects();
    try {
      const devices = (await navigator.hid.getDevices()).filter(
        (d) => d.vendorId === VENDOR_SONY && PRODUCTS.includes(d.productId) && !watch.lost.has(d),
      );
      const results = await Promise.allSettled(
        devices.map((d) => DualSense.#open(engine, d, watch.lost)),
      );
      const pads = [];
      for (const result of results) {
        if (result.status !== "fulfilled") continue;
        const pad = result.value;
        // A fast device can disappear while a slower one is still opening.
        if (watch.lost.has(pad.device) || !pad.device.opened) pad.#discard().catch(() => {});
        else {
          pad.#schedule(0);
          pads.push(pad);
        }
      }
      return pads;
    } finally {
      watch.stop();
    }
  }

  /** @param {Engine} engine @param {HIDDevice} device */
  static async open(engine, device) {
    const watch = watchDisconnects();
    try {
      const pad = await DualSense.#open(engine, device, watch.lost);
      pad.#schedule(0);
      return pad;
    } finally {
      watch.stop();
    }
  }

  static async #open(engine, device, lost) {
    const alreadyOpen = device.opened;
    if (!alreadyOpen) await device.open();
    let pad;
    try {
      pad = new DualSense(engine, device, !alreadyOpen);
      await pad.#init(lost);
      return pad;
    } catch (error) {
      if (pad) await pad.#discard().catch(() => {});
      else if (!alreadyOpen && device.opened) await device.close().catch(() => {});
      throw error;
    }
  }

  #ownsDevice;

  constructor(engine, device, ownsDevice) {
    const outIds = device.collections.flatMap((c) => c.outputReports.map((r) => r.reportId));
    super(engine, outIds.includes(0x32) ? "bluetooth" : "usb", () => {
      // Wake the pump after a change while idle.
      if (!this.next) this.#schedule(0);
    });
    this.device = device;
    this.#ownsDevice = ownsDevice;
    this.inBuf = engine.x.ds5_alloc(128);
    this.outBuf = engine.x.ds5_alloc(MAX_REPORT);
    this.inputBuf = engine.x.ds5_alloc(72);
    this.timer = 0;
    this.onInput = (event) => this.#handleInput(event);
  }

  async #init(lost) {
    const x = this.e.x;
    for (const [id, size] of [
      [0x05, 41],
      [0x20, 64],
      [0x09, 20],
    ]) {
      try {
        const dv = await withTimeout(this.device.receiveFeatureReport(id), 1000);
        let bytes = new Uint8Array(dv.buffer, dv.byteOffset, dv.byteLength);
        if (bytes[0] !== id || bytes.length < size) bytes = Uint8Array.of(id, ...bytes);
        this.e.memory.set(bytes.subarray(0, 128), this.inBuf);
        x.ds5_session_handle_feature(this.session, this.inBuf, Math.min(bytes.length, 128));
        if (id === 0x20 && bytes.length >= 46) {
          const v = bytes[44] | (bytes[45] << 8);
          this.firmware = `${(v >> 8).toString(16).padStart(2, "0")}.${(v & 0xff).toString(16).padStart(2, "0")}`;
        }
      } catch {
        // Feature reads are best effort; input still works without them.
      }
      if (lost.has(this.device) || !this.device.opened) throw new Error("controller disconnected");
    }
    this.device.addEventListener("inputreport", this.onInput);
  }

  #handleInput(event) {
    if (this.closed) return;
    const data = new Uint8Array(event.data.buffer, event.data.byteOffset, event.data.byteLength);
    const m = this.e.memory;
    m[this.inBuf] = event.reportId;
    m.set(data.subarray(0, 127), this.inBuf + 1);
    if (this.e.x.ds5_session_handle_input(this.session, this.inBuf, data.length + 1) === 0) {
      this.stats.inputReports++;
      this.dispatchEvent(new Event("input"));
    }
  }

  /** The latest input: sticks (-1..1), triggers (0..1), buttons (Button bits), motion, touch. */
  get input() {
    this.e.x.ds5_session_input(this.session, this.inputBuf);
    return decodeInput(this.e.view, this.inputBuf);
  }

  /**
   * Sends every queued change now instead of on the next timer, for `pagehide` and error
   * handlers. Resolves when the controller has the reports; failed sends count in
   * `stats.errors`.
   */
  flush() {
    if (this.closed) return Promise.resolve();
    const sends = [];
    this.#send(sends);
    return Promise.all(sends).then(() => {});
  }

  // Collects the sends' promises only when asked, so the pump allocates nothing for them.
  #send(sends) {
    const x = this.e.x;
    for (;;) {
      const n = x.ds5_session_poll(this.session, this.outBuf, MAX_REPORT);
      if (n === 0) return;
      const report = this.e.memory.slice(this.outBuf, this.outBuf + n);
      if (report[0] === 0x32) this.stats.hapticBlocks++;
      else this.stats.outputReports++;
      const sent = this.device.sendReport(report[0], report.subarray(1)).catch(() => {
        this.stats.errors++;
      });
      sends?.push(sent);
    }
  }

  #schedule(delay) {
    if (this.closed) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.#pump(), Math.max(0, delay));
  }

  #pump() {
    if (this.closed) return;
    const x = this.e.x;
    const now = performance.now();
    if (x.ds5_session_wants_tick(this.session)) {
      if (!this.next || now - this.next > TICK_MS * 4) {
        if (this.next) this.stats.lateTicks++;
        this.next = now;
      }
      // Catch up if the timer fired late, so the controller's buffer stays fed.
      while (this.next <= now + 1) {
        x.ds5_session_tick(this.session);
        this.#send();
        this.next += TICK_MS;
      }
      this.#schedule(this.next - performance.now());
    } else {
      this.next = 0;
      this.#send();
      this.#schedule(10);
    }
  }

  // Failed or interrupted discovery must not close a device opened by someone else.
  #discard() {
    return this.#dispose(this.#ownsDevice);
  }

  /**
   * Sends what is still queued, then stops the pump and frees the session. Keep a shared HID
   * device open if another session still uses it.
   */
  async close({ keepDeviceOpen = false } = {}) {
    await this.#dispose(!keepDeviceOpen, this.flush());
  }

  async #dispose(closeDevice, sent) {
    if (this.closed) return;
    this.closed = true;
    clearTimeout(this.timer);
    try {
      this.device.removeEventListener("inputreport", this.onInput);
    } finally {
      const x = this.e.x;
      x.ds5_haptics_free(this.haptics.ptr);
      x.ds5_session_free(this.session);
      for (const [p, n] of [
        [this.inBuf, 128],
        [this.outBuf, MAX_REPORT],
        [this.inputBuf, 72],
        [this.trigBuf, 32],
      ])
        x.ds5_dealloc(p, n);
      // The reports are copied out already; only the device has to wait for them.
      await sent;
      if (closeDevice && this.device.opened) await this.device.close();
    }
  }
}

/** Renders haptics without a controller, for previews and tests. */
export class OfflineEngine {
  constructor(engine) {
    this.e = engine;
    this.ptr = engine.x.ds5_engine_new();
    this.haptics = new Haptics(engine, engine.x.ds5_engine_haptics(this.ptr));
  }

  /** Renders `frames` stereo frames at `rate` Hz into a new Float32Array (interleaved). */
  render(frames, rate) {
    const x = this.e.x;
    const bytes = frames * 8;
    const p = x.ds5_alloc(bytes);
    x.ds5_engine_render(this.ptr, p, frames, rate);
    const out = new Float32Array(x.memory.buffer, p, frames * 2).slice();
    x.ds5_dealloc(p, bytes);
    return out;
  }

  free() {
    this.e.x.ds5_haptics_free(this.haptics.ptr);
    this.e.x.ds5_engine_free(this.ptr);
  }
}

const NEUTRAL_INPUT = Object.freeze({
  leftStick: { x: 0, y: 0 },
  rightStick: { x: 0, y: 0 },
  l2: 0,
  r2: 0,
  full: true,
  buttons: 0,
  gyro: [0, 0, 0],
  accel: [0, 1, 0],
  accelRaw: [0, 8192, 0],
  sensorTimestamp: 0,
  touches: [
    { active: false, id: 0, x: 0, y: 0 },
    { active: false, id: 0, x: 0, y: 0 },
  ],
  battery: 100,
  charging: "full",
  headphones: false,
  externalMic: false,
  micMuted: false,
});

/**
 * A stand-in controller with the same API as `DualSense` and no hardware: haptics run through
 * the real engine and can be watched with `lastBlock()`, and input is whatever the page sets with
 * `setInput()`. For prototyping, previews and tests.
 */
export class VirtualDualSense extends ControllerSession {
  /** @param {Engine} engine */
  constructor(engine) {
    super(engine, "virtual");
    this.buf = engine.x.ds5_alloc(MAX_REPORT);
    this.state = structuredClone(NEUTRAL_INPUT);
    this.timer = setInterval(() => this.#pump(), 5);
  }

  #pump() {
    const now = performance.now();
    if (!this.next || now - this.next > TICK_MS * 4) this.next = now;
    while (this.next <= now) {
      this.e.x.ds5_session_tick(this.session);
      this.#drain();
      this.next += TICK_MS;
    }
  }

  #drain() {
    for (;;) {
      const n = this.e.x.ds5_session_poll(this.session, this.buf, MAX_REPORT);
      if (n === 0) return;
      if (this.e.memory[this.buf] === 0x32) this.stats.hapticBlocks++;
      else this.stats.outputReports++;
    }
  }

  /** Takes every queued change now, as `DualSense.flush` sends them. */
  flush() {
    if (!this.closed) this.#drain();
    return Promise.resolve();
  }

  /** Merges `partial` into the current input and dispatches an "input" event. */
  setInput(partial) {
    Object.assign(this.state, partial);
    this.stats.inputReports++;
    this.dispatchEvent(new Event("input"));
  }

  get input() {
    return this.state;
  }

  async close() {
    if (this.closed) return;
    this.flush();
    this.closed = true;
    clearInterval(this.timer);
    const x = this.e.x;
    x.ds5_haptics_free(this.haptics.ptr);
    x.ds5_session_free(this.session);
    x.ds5_dealloc(this.buf, MAX_REPORT);
    x.ds5_dealloc(this.trigBuf, 32);
  }
}
