// Runs the WebAssembly engine under Node, without WebHID.
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import assert from "node:assert/strict";

import { load, OfflineEngine, Effect } from "../src/index.js";

const wasm = await readFile(new URL("../src/ds5native.wasm", import.meta.url));
const engine = await load(wasm);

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

test("a right footstep is felt on the right", () => {
  const off = new OfflineEngine(engine);
  off.haptics.play("footstep", [4, 1, 1]);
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

test("tone, pcm and errors", () => {
  const off = new OfflineEngine(engine);
  off.haptics.tone({ freq: 60, hold: 0.05, decay: 0, pan: 1 });
  off.haptics.pcm(new Float32Array([0.5, 0.5, 0.5, 0.5]), 1000);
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
