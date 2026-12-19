// Runs the WebAssembly engine under Node, without WebHID.
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import assert from "node:assert/strict";

import { load, OfflineEngine, Effect, Surface, DualSense } from "ds5-native";

const wasm = await readFile(new URL(import.meta.resolve("ds5-native/ds5native.wasm")));
const engine = await load(wasm);

test("the packaged module preserves the source exports", async () => {
  const source = await import("../src/index.js");
  const pkg = await import("ds5-native");
  assert.deepEqual(Object.keys(pkg), Object.keys(source));
  for (const [key, value] of Object.entries(source)) {
    if (typeof value === "function") {
      assert.equal(pkg[key].name, value.name);
      assert.equal(pkg[key].length, value.length);
    } else {
      assert.deepEqual(pkg[key], value);
    }
  }
});

test("keeps the C header's documented WebAssembly exports", () => {
  // ds5_native.h promises the session and protocol functions on WebAssembly, and the C++
  // wrapper calls these three. The JS driver does not, so only this test notices if they go.
  const names = WebAssembly.Module.exports(new WebAssembly.Module(wasm)).map((e) => e.name);
  for (const name of ["ds5_audio_config_default", "ds5_session_set_audio", "ds5_trigger_encode"]) {
    assert.ok(names.includes(name), `${name} is exported`);
  }
});

test("reports its version", () => {
  assert.match(engine.version(), /^\d+\.\d+\.\d+$/);
});

test("renders every library effect", () => {
  for (const name of Object.keys(Effect)) {
    const off = new OfflineEngine(engine);
    const v = off.haptics.play(name);
    const frames = off.render(3000, 3000);
    const peak = frames.reduce((m, s) => Math.max(m, Math.abs(s)), 0);
    assert.ok(peak > 0.01, `${name} is silent`);
    v.stop();
    v.release();
    off.free();
  }
});

test("fire-and-forget footsteps reuse WebAssembly memory", async () => {
  const isolated = await load(wasm);
  const off = new OfflineEngine(isolated);
  function step() {
    off.haptics.play("footstep", [Surface.drySoil, 0, 0.8]).release();
    off.render(320, 3000);
  }
  for (let i = 0; i < 100; i++) step();
  const warm = isolated.memory.length;
  for (let i = 0; i < 20000; i++) step();
  assert.equal(isolated.memory.length, warm);
  off.free();
});

test("a right footstep is felt on the right", () => {
  const off = new OfflineEngine(engine);
  off.haptics.play("footstep", [4, 1, 1]).release();
  const f = off.render(3000, 3000);
  let l = 0;
  let r = 0;
  for (let i = 0; i < f.length; i += 2) {
    l += Math.abs(f[i]);
    r += Math.abs(f[i + 1]);
  }
  assert.ok(r > l * 1.2);
  off.free();
});

test("only glass still rings after 120 ms among the new surfaces", () => {
  const surfaces = [Surface.ice, Surface.glass, Surface.leaves, Surface.drySoil];
  assert.deepEqual(surfaces, [9, 10, 11, 12]);
  for (const surface of surfaces) {
    const off = new OfflineEngine(engine);
    off.haptics.play("footstep", [surface, 0, 1]).release();
    const frames = off.render(900, 3000);
    assert.ok(frames.some((v) => Math.abs(v) > 0.01));
    assert.equal(
      frames.slice(360 * 2).some((v) => v !== 0),
      surface === Surface.glass,
    );
    off.free();
  }
});

test("priorities must fit a signed 32-bit integer", () => {
  const off = new OfflineEngine(engine);
  const v = off.haptics.play("uiTick");
  assert.equal(v.setPriority(-2147483648).setPriority(2147483647), v);
  for (const value of [2147483648, -2147483649, 0.5, NaN, Infinity, "1"]) {
    assert.throws(() => v.setPriority(value), RangeError);
    assert.throws(() => off.haptics.withDucking(value, 0.5, 0, 0), RangeError);
  }
  v.release();
  off.free();
});

test("a kick ducks the bed and releases it", () => {
  const off = new OfflineEngine(engine);
  off.haptics.pcm(new Float32Array([0.5, 0]), 3000, true).release();
  off.haptics
    .pcm(new Float32Array([0, 0.25]), 3000)
    .setPriority(1)
    .setDucking(0.5, 0, 0)
    .release();
  assert.deepEqual([...off.render(2, 3000)], [0.25, 0.25, 0.5, 0]);
  off.free();
});

test("playback defaults apply on the first frame and leave the original handle alone", () => {
  const off = new OfflineEngine(engine);
  const kicks = off.haptics.withDucking(1, 0.5, 0, 0);
  off.haptics.pcm(new Float32Array([0.5, 0]), 3000, true).release();
  kicks.pcm(new Float32Array([0, 0.25]), 3000).release();
  assert.deepEqual([...off.render(2, 3000)], [0.25, 0.25, 0.5, 0]);
  off.haptics.pcm(new Float32Array([0, 0.25]), 3000).release();
  assert.deepEqual([...off.render(1, 3000)], [0.5, 0.25]);
  off.free();
});

test("tone, pcm and errors", () => {
  const off = new OfflineEngine(engine);
  off.haptics.tone({ freq: 60, hold: 0.05, decay: 0, pan: 1 }).release();
  off.haptics.pcm(new Float32Array([0.5, 0.5, 0.5, 0.5]), 1000).release();
  const f = off.render(300, 3000);
  assert.ok(f.some((s) => s > 0.4));
  assert.throws(() => off.haptics.play(99), /unknown effect/);
  assert.throws(() => off.haptics.tone({ decay: Number.NaN }), /finite/);
  off.free();
});

test("session builds Bluetooth reports", () => {
  const x = engine.x;
  const s = x.ds5_session_new(1);
  const buf = x.ds5_alloc(547);
  assert.equal(x.ds5_session_poll(s, buf, 547), 78);
  assert.equal(engine.memory[buf], 0x31);
  assert.equal(x.ds5_session_poll(s, buf, 547), 0);
  const h = x.ds5_session_haptics(s);
  x.ds5_haptics_play_effect(h, Effect.uiTick, 0, 0, 0);
  assert.equal(x.ds5_session_tick(s), 1);
  assert.equal(x.ds5_session_poll(s, buf, 547), 142);
  assert.equal(engine.memory[buf], 0x32);
  x.ds5_haptics_free(h);
  x.ds5_session_free(s);
  x.ds5_dealloc(buf, 547);
});

test("a virtual controller renders haptics it can show", async (t) => {
  const { VirtualDualSense } = await import("ds5-native");
  const pad = new VirtualDualSense(engine);
  t.after(() => pad.close());
  assert.deepEqual(pad.input.accel, [0, 1, 0]);
  assert.deepEqual(pad.input.accelRaw, [0, 8192, 0]);
  pad.haptics.tone({ freq: 60, attack: 0, hold: 0.2, decay: 0 }).release();
  await new Promise((r) => setTimeout(r, 60));
  const block = pad.lastBlock();
  assert.ok(block.some((s) => Math.abs(s) > 0.3));
  const reuse = new Float32Array(64);
  assert.equal(pad.lastBlock(reuse), reuse);
  assert.deepEqual(reuse, block);
  pad.setLightbar(1, 2, 3);
  pad.setPlayerLeds(0b00100);
  pad.setMuteLed("pulse");
  pad.setRumble(0, 0);
  pad.setTrigger("right", { mode: "weapon", start: 4, end: 6, strength: 6 });
  assert.throws(() => pad.setTrigger("right", { mode: "weapon", start: 1, end: 6, strength: 6 }));
  let fired = 0;
  pad.addEventListener("input", () => fired++);
  pad.setInput({ r2: 1 });
  assert.equal(pad.input.r2, 1);
  assert.equal(fired, 1);
});

test("virtual controller setters work when called through a Proxy", async (t) => {
  const { VirtualDualSense } = await import("ds5-native");
  const pad = new VirtualDualSense(engine);
  t.after(() => pad.close());
  const wrapped = new Proxy(pad, {});
  wrapped.setLightbar(1, 2, 3);
  wrapped.setPlayerLeds(0b00100);
  wrapped.setMuteLed("on");
  wrapped.setRumble(100, 63);
  wrapped.setTrigger("left", { mode: "off" });
});

test("a WebHID controller sends every kind of output", async () => {
  const sent = [];
  const device = {
    opened: false,
    productId: 0x0ce6,
    collections: [{ outputReports: [{ reportId: 0x31 }, { reportId: 0x32 }] }],
    async open() {
      this.opened = true;
    },
    async close() {
      this.opened = false;
    },
    async receiveFeatureReport() {
      throw new Error("not supported");
    },
    async sendReport(id, data) {
      sent.push(Uint8Array.of(id, ...data));
    },
    addEventListener() {},
    removeEventListener() {},
  };
  const pad = await DualSense.open(engine, device);
  try {
    assert.equal(pad.transport, "bluetooth");
    pad.setLightbar(1, 2, 3);
    pad.setPlayerLeds(0b00100);
    pad.setMuteLed("pulse");
    pad.setRumble(0, 0);
    pad.setTrigger("right", { mode: "weapon", start: 4, end: 6, strength: 6 });
    pad.setTrigger("left", { mode: "off" });
    await new Promise((r) => setTimeout(r, 30));
    const reports = sent.filter((r) => r[0] === 0x31);
    assert.ok(reports.length > 0);
    // Right trigger block starts at byte 11 of the common payload (BT offset +2), mode 0x25 = weapon.
    assert.ok(
      reports.some((r) => r[13] === 0x25),
      "weapon effect reached the controller",
    );
  } finally {
    await pad.close();
  }
});

test("flush sends queued changes without waiting for the pump", async () => {
  const device = hidDevice();
  device.collections = [{ outputReports: [{ reportId: 0x31 }, { reportId: 0x32 }] }];
  const sent = [];
  const pending = [];
  device.sendReport = (id, data) => {
    sent.push(Uint8Array.of(id, ...data));
    const send = Promise.withResolvers();
    pending.push(send);
    return send.promise;
  };
  const pad = await DualSense.open(engine, device);
  try {
    // Let the first pump send its initial state, so only the next change is queued.
    await new Promise((r) => setTimeout(r, 20));
    for (const send of pending.splice(0)) send.resolve();
    sent.length = 0;
    pad.setTrigger("right", { mode: "weapon", start: 4, end: 6, strength: 6 });
    let done = false;
    const flushed = pad.flush().then(() => (done = true));
    assert.ok(
      sent.some((r) => r[0] === 0x31 && r[13] === 0x25),
      "the trigger change went out before flush returned",
    );
    await Promise.resolve();
    assert.equal(done, false, "flush waits for the controller to take the report");
    for (const send of pending.splice(0)) send.reject(new Error("unplugged"));
    await flushed;
    assert.equal(pad.stats.errors, 1);
  } finally {
    await pad.close();
  }
});

test("close sends what is queued before it frees the session and closes the device", async (t) => {
  const device = hidDevice();
  const e = Object.create(engine);
  e.x = { ...engine.x };
  const free = t.mock.method(e.x, "ds5_session_free");
  const events = [];
  const send = Promise.withResolvers();
  device.sendReport = (id) => {
    events.push(`send ${id.toString(16)} (session freed: ${free.mock.callCount() > 0})`);
    return send.promise;
  };
  const close = device.close;
  device.close = async function () {
    events.push("device closed");
    return close.call(this);
  };
  const pad = await DualSense.open(e, device);
  await new Promise((r) => setTimeout(r, 20));
  send.resolve();
  events.length = 0;
  const later = Promise.withResolvers();
  device.sendReport = (id) => {
    events.push(`send ${id.toString(16)} (session freed: ${free.mock.callCount() > 0})`);
    return later.promise;
  };
  pad.setLightbar(0, 0, 0);
  pad.setTrigger("left", { mode: "off" });
  const closing = pad.close();
  assert.deepEqual(events, ["send 2 (session freed: false)"]);
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(device.opened, true, "the device stays open until the report is sent");
  later.resolve();
  await closing;
  assert.deepEqual(events, ["send 2 (session freed: false)", "device closed"]);
  assert.equal(free.mock.callCount(), 1);
  await pad.flush();
  assert.equal(events.length, 2, "a closed session sends nothing");
});

test("a virtual controller takes queued changes on flush and closes once", async (t) => {
  const { VirtualDualSense } = await import("ds5-native");
  const e = Object.create(engine);
  e.x = { ...engine.x };
  const free = t.mock.method(e.x, "ds5_session_free");
  const pad = new VirtualDualSense(e);
  pad.setLightbar(1, 2, 3);
  await pad.flush();
  assert.equal(pad.stats.outputReports, 1);
  pad.setTrigger("left", { mode: "off" });
  await pad.close();
  await pad.close();
  assert.equal(free.mock.callCount(), 1);
});

function hidDevice() {
  return Object.assign(new EventTarget(), {
    ...DualSense.filters[0],
    opened: false,
    collections: [],
    async open() {
      this.opened = true;
    },
    async close() {
      this.opened = false;
    },
    async receiveFeatureReport() {
      throw new Error("not supported");
    },
    async sendReport() {},
  });
}

function mockHid(t, devices) {
  const hid = Object.assign(new EventTarget(), { getDevices: async () => devices });
  Object.defineProperty(navigator, "hid", { configurable: true, value: hid });
  t.after(() => delete navigator.hid);
  return (device) => hid.dispatchEvent(Object.assign(new Event("disconnect"), { device }));
}

test("known keeps working controllers when another one can't open", async (t) => {
  const first = hidDevice();
  const blocked = hidDevice();
  blocked.open = async () => {
    throw new Error("access denied");
  };
  const invalid = hidDevice();
  invalid.collections = null;
  const last = hidDevice();
  const unrelated = { ...hidDevice(), vendorId: 0 };
  mockHid(t, [first, blocked, invalid, unrelated, last]);

  const pads = await DualSense.known(engine);
  try {
    assert.equal(pads.length, 2);
    assert.equal(pads[0].device, first);
    assert.equal(pads[1].device, last);
    assert.equal(invalid.opened, false);
    assert.equal(unrelated.opened, false);
  } finally {
    for (const pad of pads) await pad.close();
  }
  assert.equal(first.opened, false);
  assert.equal(last.opened, false);
});

test("known drops disconnects during a read and while waiting for another device", async (t) => {
  const during = hidDevice();
  const early = hidDevice();
  const slow = hidDevice();
  const disconnect = mockHid(t, [during, early, slow]);
  during.receiveFeatureReport = async () => {
    disconnect(during);
    throw new Error("unplugged");
  };
  const ready = Promise.withResolvers();
  const listen = early.addEventListener.bind(early);
  early.addEventListener = (...args) => {
    listen(...args);
    ready.resolve();
  };
  slow.receiveFeatureReport = async () => {
    await ready.promise;
    disconnect(early);
    throw new Error("not supported");
  };
  const pads = await DualSense.known(engine);
  t.after(() => Promise.all(pads.map((p) => p.close())));
  assert.equal(pads.length, 1);
  assert.equal(pads[0].device, slow);
  assert.equal(during.opened, false);
  assert.equal(early.opened, false);
});

test("open rejects a device that closes during feature reads", async (t) => {
  const device = hidDevice();
  device.receiveFeatureReport = async () => {
    device.opened = false;
    throw new Error("gone");
  };
  const opening = DualSense.open(engine, device);
  t.after(() =>
    opening.then(
      (pad) => pad.close(),
      () => {},
    ),
  );
  await assert.rejects(opening, /disconnected/);
});

test("failed initialization only closes a device this call opened", async () => {
  for (const alreadyOpen of [false, true]) {
    const device = hidDevice();
    device.opened = alreadyOpen;
    device.addEventListener = () => {
      throw new Error("listener failed");
    };
    await assert.rejects(DualSense.open(engine, device), /listener failed/);
    assert.equal(device.opened, alreadyOpen);
  }
});

test("a redundant session can close without disconnecting the winner", async (t) => {
  const device = hidDevice();
  const first = await DualSense.open(engine, device);
  t.after(() => first.close());
  const extra = await DualSense.open(engine, device);
  await extra.close({ keepDeviceOpen: true });
  assert.equal(device.opened, true);
  assert.equal(extra.closed, true);
  assert.equal(first.closed, false);
});

test("a broken input listener cannot prevent session cleanup", async (t) => {
  const device = hidDevice();
  const e = Object.create(engine);
  e.x = { ...engine.x };
  const free = t.mock.method(e.x, "ds5_session_free");
  const hapticsFree = t.mock.method(e.x, "ds5_haptics_free");
  const dealloc = t.mock.method(e.x, "ds5_dealloc");
  const pad = await DualSense.open(e, device);
  device.removeEventListener = () => {
    throw new Error("cannot remove listener");
  };
  await assert.rejects(pad.close(), /cannot remove listener/);
  assert.equal(device.opened, false);
  assert.equal(free.mock.callCount(), 1);
  assert.equal(hapticsFree.mock.callCount(), 1);
  assert.equal(dealloc.mock.callCount(), 4);
  await pad.close();
  assert.equal(free.mock.callCount(), 1);
});
