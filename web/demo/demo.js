import { Button, DualSense, load } from "./lib/index.js";

const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

const TRIGGER_PRESETS = {
  off: { mode: "off" },
  "Feedback from zone 3": { mode: "feedback", start: 3, strength: 6 },
  "Weapon (click at zone 6)": { mode: "weapon", start: 4, end: 6, strength: 6 },
  "Vibration 20 Hz": { mode: "vibration", start: 2, amplitude: 6, frequency: 20 },
  "Slope 1 → 8": { mode: "slope", start: 0, end: 9, startStrength: 1, endStrength: 8 },
  Bow: { mode: "bow", start: 1, end: 6, strength: 8, snap: 8 },
  Galloping: { mode: "galloping", start: 0, end: 9, firstFoot: 2, secondFoot: 5, frequency: 3 },
  Machine: {
    mode: "machine",
    start: 1,
    end: 9,
    amplitudeA: 2,
    amplitudeB: 7,
    frequency: 8,
    period: 4,
  },
  "Brake pedal": { mode: "slope", start: 1, end: 9, startStrength: 1, endStrength: 7 },
};

let engine;
let pad;
const loops = {};
let walking = 0;
let foot = 0;
let fired = false;
let autoVoice = null;
let samples = null;

function setStatus(text) {
  $("#status").textContent = text;
}

function enable(on) {
  $("#controls").setAttribute("aria-disabled", on ? "false" : "true");
}

function hex(color) {
  const n = parseInt(color.slice(1), 16);
  return [n >> 16, (n >> 8) & 255, n & 255];
}

async function attach(p) {
  pad = p;
  const fw = pad.firmware ? `, firmware ${pad.firmware}` : "";
  setStatus(`Connected over ${pad.transport === "bluetooth" ? "Bluetooth" : "USB"}${fw}`);
  enable(true);
  pad.setLightbar(...hex($("#color").value));
  pad.setPlayerLeds(0b00100);
  pad.addEventListener("input", onInput);
  pad.device.addEventListener?.("disconnect", () => {});
  pad.haptics.play("uiConfirm");
}

function onInput() {
  if (samples) {
    const s = pad.input;
    samples.push([performance.now(), s.accel]);
  }
  const r2 = pad.input.r2;
  if (!$("#r2fire").checked) return;
  const auto = $("#auto").checked;
  if (auto) {
    if (r2 > 0.66 && !autoVoice) {
      autoVoice = pad.haptics.play("automaticFire", [
        Number($("#gun").value),
        Number($("#rpm").value),
      ]);
    } else if (r2 < 0.66 && autoVoice) {
      autoVoice.stop();
      autoVoice.release();
      autoVoice = null;
    }
  } else if (r2 > 0.66 && !fired) {
    pad.haptics.play("gunshot", [Number($("#gun").value)]).release();
    fired = true;
  } else if (r2 < 0.3) {
    fired = false;
  }
}

function drawInput() {
  requestAnimationFrame(drawInput);
  if (!pad) return;
  const s = pad.input;
  $("#ls").setAttribute("cx", s.leftStick.x);
  $("#ls").setAttribute("cy", s.leftStick.y);
  $("#rs").setAttribute("cx", s.rightStick.x);
  $("#rs").setAttribute("cy", s.rightStick.y);
  $("#l2").value = s.l2;
  $("#r2").value = s.r2;
  const names = Object.entries(Button)
    .filter(([, bit]) => s.buttons & bit)
    .map(([name]) => name);
  $("#buttons").textContent = names.join(" ") || "-";
  $("#gyro").textContent = s.gyro.map((v) => v.toFixed(1).padStart(7)).join(" ");
  $("#accel").textContent = s.accel.map((v) => v.toFixed(2).padStart(6)).join(" ");
  $("#battery").textContent = `${s.battery}% ${s.charging}`;
  const c = $("#touchpad").getContext("2d");
  c.clearRect(0, 0, 384, 216);
  c.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--accent");
  for (const t of s.touches) {
    if (!t.active) continue;
    c.beginPath();
    c.arc((t.x / 1920) * 384, (t.y / 1080) * 216, 10, 0, Math.PI * 2);
    c.fill();
  }
}

function wire() {
  for (const b of $$("[data-effect]")) {
    b.addEventListener("click", () => {
      const args = (b.dataset.args ?? "").split(",").filter(Boolean).map(Number);
      pad.haptics.play(b.dataset.effect, args).release();
    });
  }
  for (const b of $$("[data-step]")) {
    b.addEventListener("click", () =>
      pad.haptics
        .play("footstep", [Number($("#surface").value), Number(b.dataset.step), 0.9])
        .release(),
    );
  }
  $("#walk").addEventListener("click", (e) => {
    const on = e.currentTarget.getAttribute("aria-pressed") !== "true";
    e.currentTarget.setAttribute("aria-pressed", String(on));
    clearInterval(walking);
    if (on) {
      walking = setInterval(() => {
        pad.haptics.play("footstep", [Number($("#surface").value), foot, 0.8]).release();
        foot ^= 1;
      }, 480);
    }
  });
  $("#dir").addEventListener("input", (e) => ($("#dir-out").textContent = `${e.target.value}°`));
  $("#explode").addEventListener("click", () => {
    const v = pad.haptics.play("explosion", [1]);
    v.setPan(Math.sin((Number($("#dir").value) * Math.PI) / 180));
    v.release();
  });
  $("#fire").addEventListener("click", () =>
    pad.haptics.play("gunshot", [Number($("#gun").value)]).release(),
  );
  $("#rpm").addEventListener("input", (e) => {
    $("#rpm-out").textContent = e.target.value;
    autoVoice?.setParam(0, Number(e.target.value));
  });
  const syncTrigger = () => {
    if (!pad || !$("#r2fire").checked) return;
    const sel = $('[data-trigger="right"]');
    const preset = $("#auto").checked ? "Vibration 20 Hz" : "Weapon (click at zone 6)";
    sel.value = preset;
    pad.setTrigger("right", TRIGGER_PRESETS[preset]);
  };
  $("#r2fire").addEventListener("change", syncTrigger);
  $("#auto").addEventListener("change", syncTrigger);
  for (const b of $$("[data-loop]")) {
    b.addEventListener("click", () => {
      const name = b.dataset.loop;
      if (loops[name]) {
        loops[name].stop(0.3);
        loops[name].release();
        delete loops[name];
        b.setAttribute("aria-pressed", "false");
        return;
      }
      const slider = $(`[data-param="${name}"]`);
      const value = slider ? Number(slider.value) : undefined;
      const args = name === "earthquake" ? [] : name === "rain" || name === "wind" ? [1] : [value];
      loops[name] = pad.haptics.play(name, args);
      if (name === "rain" || name === "wind") loops[name].setParam(0, value);
      if (name === "engine") loops[name].setParam(1, 0.3);
      b.setAttribute("aria-pressed", "true");
    });
  }
  for (const s of $$("[data-param]")) {
    s.addEventListener("input", () => {
      const v = loops[s.dataset.param];
      if (!v) return;
      v.setParam(0, Number(s.value));
      if (s.dataset.param === "engine") v.setParam(1, (Number(s.value) - 800) / 6200);
    });
  }
  $("#freq").addEventListener("input", (e) => ($("#freq-out").textContent = e.target.value));
  $("#pan").addEventListener("input", (e) => ($("#pan-out").textContent = e.target.value));
  $("#tone").addEventListener("click", () =>
    pad.haptics
      .tone({
        freq: Number($("#freq").value),
        hold: 0.25,
        decay: 0.15,
        gain: 0.8,
        pan: Number($("#pan").value),
      })
      .release(),
  );
  $("#sweep").addEventListener("click", () =>
    pad.haptics
      .tone({ freq: 30, freqEnd: 300, attack: 0.02, hold: 1.2, decay: 0.05, gain: 0.8 })
      .release(),
  );
  for (const sel of $$("[data-trigger]")) {
    for (const name of Object.keys(TRIGGER_PRESETS)) sel.add(new Option(name, name));
    sel.addEventListener("change", () =>
      pad.setTrigger(sel.dataset.trigger, TRIGGER_PRESETS[sel.value]),
    );
  }
  $("#color").addEventListener("input", (e) => pad.setLightbar(...hex(e.target.value)));
  const patterns = { 1: 0b00100, 2: 0b01010, 3: 0b10101, 4: 0b11011 };
  for (const b of $$("[data-player]")) {
    b.addEventListener("click", () => pad.setPlayerLeds(patterns[b.dataset.player]));
  }
  $("#mute").addEventListener("change", (e) => pad.setMuteLed(e.target.value));
  $("#measure").addEventListener("click", measure);
}

function tremor(list) {
  if (!list.length) return 0;
  const mean = [0, 1, 2].map((i) => list.reduce((a, [, s]) => a + s[i], 0) / list.length);
  const v = list.reduce(
    (a, [, s]) => a + (s[0] - mean[0]) ** 2 + (s[1] - mean[1]) ** 2 + (s[2] - mean[2]) ** 2,
    0,
  );
  return Math.sqrt(v / list.length) * 1000;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function collect(ms) {
  samples = [];
  await sleep(ms);
  const s = samples;
  samples = null;
  return s;
}

async function onset(rest) {
  const base = await collect(300);
  const mean = [0, 1, 2].map((i) => base.reduce((a, [, s]) => a + s[i], 0) / base.length);
  const threshold = Math.max(rest * 8, 60) / 1000;
  samples = [];
  const t0 = performance.now();
  pad.haptics.tone({ freq: 60, attack: 0, hold: 0.4, decay: 0, gain: 0.8 }).release();
  await sleep(500);
  const s = samples;
  samples = null;
  const hit = s.find(
    ([, a]) => Math.hypot(a[0] - mean[0], a[1] - mean[1], a[2] - mean[2]) > threshold,
  );
  await sleep(300);
  return hit ? hit[0] - t0 : null;
}

async function measure() {
  const out = $("#results");
  out.textContent = "Measuring; keep the controller still…";
  const before = { ...pad.stats };
  const restSamples = await collect(800);
  const rate = Math.round(restSamples.length / 0.8);
  const rest = tremor(restSamples);
  pad.haptics.tone({ freq: 60, attack: 0, hold: 1.2, decay: 0, gain: 0.8 }).release();
  await sleep(200);
  const hd = tremor(await collect(800));
  await sleep(400);
  const latencies = [];
  for (let i = 0; i < 5; i++) {
    const ms = await onset(rest);
    if (ms !== null) latencies.push(ms);
  }
  latencies.sort((a, b) => a - b);
  const after = pad.stats;
  const median = latencies.length ? latencies[latencies.length >> 1].toFixed(0) : "n/a";
  out.textContent = [
    `transport        ${pad.transport}`,
    `input rate       ${rate} reports/s`,
    `at rest          ${rest.toFixed(1)} mg`,
    `HD 60 Hz         ${hd.toFixed(0)} mg`,
    `onset latency    median ${median} ms (${latencies.map((l) => l.toFixed(0)).join(", ")})`,
    `haptic blocks    ${after.hapticBlocks - before.hapticBlocks}, late ticks ${after.lateTicks - before.lateTicks}, send errors ${after.errors - before.errors}`,
    `verdict          ${hd > rest * 10 && hd > 100 ? "haptics work" : "no clear vibration measured"}`,
  ].join("\n");
  window.ds5Measurement = { rate, rest, hd, latencies, stats: after };
}

async function main() {
  wire();
  requestAnimationFrame(drawInput);
  if (!("hid" in navigator)) {
    $("#support").textContent =
      "This browser has no WebHID. Use Chrome or Edge on a desktop computer to connect a controller.";
    $("#connect").disabled = true;
    return;
  }
  try {
    engine = await load(new URL("./lib/ds5native.wasm", import.meta.url));
  } catch (e) {
    setStatus(`Could not load the engine: ${e.message}`);
    return;
  }
  $("#support").textContent = `Engine ${engine.version()} loaded.`;
  const known = await DualSense.known(engine).catch(() => []);
  if (known.length) await attach(known[0]);
  $("#connect").addEventListener("click", async () => {
    try {
      const p = await DualSense.request(engine);
      if (p) await attach(p);
    } catch (e) {
      setStatus(`Could not connect: ${e.message}`);
    }
  });
  navigator.hid.addEventListener("disconnect", (e) => {
    if (pad && e.device === pad.device) {
      pad.close();
      pad = null;
      enable(false);
      setStatus("Disconnected");
    }
  });
}

main();
