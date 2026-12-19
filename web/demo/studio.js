// ds5-native Studio: a controller-driven tour of the engine. The 3D controller mirrors the one in
// your hands; everything is played with the controller.

import { Button, DualSense, VirtualDualSense, load } from "./lib/index.js";
import { Callouts } from "./callouts.js";
import { EXPERIENCES, resistance } from "./experiences.js";
import { art, glyph, hints } from "./glyphs.js";
import { Stage } from "./scene3d.js";
import { Fusion } from "./twin.js";

const $ = (s) => document.querySelector(s);
const app = $("#app");
const params = new URLSearchParams(location.search);

let engine;
let stage = null;
let pad = null;
let preview = false;
let screen = "welcome";
let focus = 0;
let active = null;
let ctx = null;
let prevButtons = 0;
const nav = { dir: 0, next: 0, count: 0 };
const block = new Float32Array(64);
const history = { l: new Float32Array(180), r: new Float32Array(180), at: 0 };
const fusion = new Fusion();
const callouts = new Callouts($("#callouts"), $("#labels"));

// What we last told the controller, so the twin can show it too.
const out = {
  lightbar: [47, 111, 235],
  playerLeds: 0b00100,
  mute: "off",
  triggers: { left: { mode: "off" }, right: { mode: "off" } },
};

// ---------------------------------------------------------------------------------------------
// Keyboard: mirrors the controller, for the preview and anyone who prefers it.
// Arrows = D-pad, Enter = Cross, Esc = Circle, WASD/IJKL = sticks, Z/C = L2/R2.

const keys = new Set();
const KEYMAP = {
  ArrowUp: Button.up,
  ArrowDown: Button.down,
  ArrowLeft: Button.left,
  ArrowRight: Button.right,
  Enter: Button.cross,
  Space: Button.cross,
  Escape: Button.circle,
  Backspace: Button.circle,
  KeyR: Button.square,
  KeyT: Button.triangle,
  KeyQ: Button.l1,
  KeyE: Button.r1,
  KeyO: Button.options,
};
addEventListener("keydown", (e) => {
  if (e.target instanceof HTMLButtonElement && screen === "welcome") return;
  keys.add(e.code);
  if (KEYMAP[e.code] || /^(Key[WASDIJKLZC])$/.test(e.code)) e.preventDefault();
});
addEventListener("keyup", (e) => keys.delete(e.code));
addEventListener("blur", () => keys.clear());

function keyboardInput() {
  let buttons = 0;
  for (const [code, bit] of Object.entries(KEYMAP)) if (keys.has(code)) buttons |= bit;
  const axis = (neg, pos) => (keys.has(pos) ? 1 : 0) - (keys.has(neg) ? 1 : 0);
  return {
    buttons,
    lx: axis("KeyA", "KeyD"),
    ly: axis("KeyW", "KeyS"),
    rx: axis("KeyJ", "KeyL"),
    ry: axis("KeyI", "KeyK"),
    l2: keys.has("KeyZ") ? 1 : 0,
    r2: keys.has("KeyC") ? 1 : 0,
  };
}

// In the preview, dragging on the visual paints a touch.
let mouseTouch = null;
$("#stage").addEventListener("pointermove", (e) => {
  if (!preview || !(e.buttons & 1)) return;
  const r = e.currentTarget.getBoundingClientRect();
  mouseTouch = {
    active: true,
    id: 1,
    x: ((e.clientX - r.left) / r.width) * 1919,
    y: ((e.clientY - r.top) / r.height) * 1079,
  };
});
$("#stage").addEventListener("pointerup", () => (mouseTouch = null));

function readInput() {
  const k = keyboardInput();
  const s = pad ? pad.input : null;
  const pick = (a, b) => (Math.abs(a) > Math.abs(b) ? a : b);
  const input = {
    buttons: (s?.buttons ?? 0) | k.buttons,
    lx: pick(s?.leftStick.x ?? 0, k.lx),
    ly: pick(s?.leftStick.y ?? 0, k.ly),
    rx: pick(s?.rightStick.x ?? 0, k.rx),
    ry: pick(s?.rightStick.y ?? 0, k.ry),
    l2: Math.max(s?.l2 ?? 0, k.l2),
    r2: Math.max(s?.r2 ?? 0, k.r2),
    touches: s && !preview ? s.touches : [mouseTouch ?? { active: false }, { active: false }],
    gyro: s?.gyro ?? [0, 0, 0],
    accel: s?.accel ?? [0, 1, 0],
    battery: s?.battery ?? 0,
    charging: s?.charging ?? "unknown",
  };
  // The twin shows raw stick positions; experiences get a dead zone.
  input.raw = { lx: input.lx, ly: input.ly, rx: input.rx, ry: input.ry };
  for (const a of ["lx", "ly", "rx", "ry"]) if (Math.abs(input[a]) < 0.12) input[a] = 0;
  input.pressed = input.buttons & ~prevButtons;
  prevButtons = input.buttons;
  return input;
}

// ---------------------------------------------------------------------------------------------
// Screens

function show(name) {
  screen = name;
  app.dataset.screen = name;
  for (const id of ["welcome", "home", "scene"]) $(`#${id}`).hidden = id !== name;
  syncStageLayout();
  renderLegend();
}

function syncStageLayout() {
  const showTriggers = controls().some(([key]) => key === "l2" || key === "r2");
  stage?.setLayout(screen === "scene" ? (active?.layout ?? "scene") : screen, showTriggers);
}

const HOME_CONTROLS = [
  ["dpadH", "Choose"],
  ["cross", "Start"],
  ["options", "Measure"],
];

function controls() {
  if (screen === "home") return HOME_CONTROLS;
  if (screen === "scene") return active.hints;
  return [];
}

// Going back is global, like the console's own hints: it lives in the corner, not on the model.
const isGlobal = ([g]) => g === "circle";

/** Callouts point at the controls an experience uses; the 3D model must be there to point at. */
function calloutList() {
  return stage?.twin ? controls().filter((c) => !isGlobal(c)) : [];
}

/** The corner legend: global actions, every control without a 3D stage, and keys in the preview. */
function renderLegend() {
  const list = stage?.twin ? controls().filter(isGlobal) : controls();
  const keyboard = preview
    ? `<span class="keys"><kbd>←→↑↓</kbd>D-pad<kbd>Enter</kbd>Cross<kbd>Esc</kbd>Circle<kbd>R</kbd>Square<kbd>T</kbd>Triangle<kbd>Q</kbd><kbd>E</kbd>L1 R1<kbd>Z</kbd><kbd>C</kbd>L2 R2<kbd>WASD</kbd><kbd>IJKL</kbd>Sticks</span>`
    : "";
  $("#legend").innerHTML = keyboard + hints(list);
  $("#legend").hidden = screen === "welcome" || (!list.length && !keyboard);
}

function buildTiles() {
  const row = $("#tiles");
  row.innerHTML = EXPERIENCES.map((x, k) => {
    const a = art[x.id];
    return `<button type="button" class="tile" role="option" id="tile-${x.id}" data-k="${k}" aria-selected="false" aria-label="${x.title}" style="--g1:${a.ground[0]};--g2:${a.ground[1]}">
        <span class="face">${a.svg}</span></button>`;
  }).join("");
  row.addEventListener("click", (e) => {
    const t = e.target.closest(".tile");
    if (!t || !pad) return;
    const k = Number(t.dataset.k);
    if (k === focus) start(EXPERIENCES[k]);
    else setFocus(k);
  });
}

function setFocus(k, haptic = true) {
  focus = Math.max(0, Math.min(EXPERIENCES.length - 1, k));
  const x = EXPERIENCES[focus];
  document.querySelectorAll(".tile").forEach((t, i) => {
    t.setAttribute("aria-selected", String(i === focus));
  });
  // Keep the focused tile in view: scroll the row once focus passes the third tile.
  const tile = $(`#tile-${x.id}`);
  const shift = Math.max(0, tile.offsetLeft - 4 * 132);
  $("#tiles").style.transform = `translateX(${-shift}px)`;
  const hero = $(".hero");
  hero.classList.remove("swap");
  void hero.offsetWidth;
  hero.classList.add("swap");
  $("#hero-kicker").textContent = x.kicker;
  $("#hero-title").textContent = x.title;
  $("#hero-text").textContent = x.text;
  setTint(x.tint, x.light);
  setLightbar(x.light);
  stage?.setAtmosphere({
    mode: "dust",
    grid: 0.22,
    beat: 0,
    wind: 0,
    speed: 0,
    flow: 0,
    density: 0.5,
  });
  stage?.setAtmosphere(x.atmosphere ?? {});
  if (haptic && pad) pad.haptics.play("uiTick").release();
}

function setTint(hex, accent) {
  const root = document.documentElement.style;
  root.setProperty("--tint", hex);
  // Accent: the experience's light, lifted toward white so it reads on dark glass.
  if (accent)
    root.setProperty(
      "--accent",
      `rgb(${accent.map((c) => Math.round(c + (255 - c) * 0.35)).join(" ")})`,
    );
  stage?.setTint(hex);
}

function setLightbar(rgb) {
  out.lightbar = rgb;
  pad?.setLightbar(...rgb);
  stage?.setLightbar(rgb);
}

// The mute button works everywhere, as on the console: it toggles the orange light.
let micMuted = false;
function setMute(on) {
  micMuted = on;
  out.mute = on ? "on" : "off";
  pad?.setMuteLed(out.mute);
}

function resetOutputs() {
  if (!pad) return;
  pad.setTrigger("left", { mode: "off" });
  pad.setTrigger("right", { mode: "off" });
  out.triggers = { left: { mode: "off" }, right: { mode: "off" } };
  setMute(micMuted);
  pad.setPlayerLeds(0b00100);
  out.playerLeds = 0b00100;
}

function start(x) {
  active = x;
  setTint(x.tint, x.light);
  ctx = {
    pad: proxyPad(),
    t: performance.now() / 1000,
    s: {},
    stage: stage ?? NO_STAGE,
    fusion,
    preview,
    run: (s) => runMeasure(s),
  };
  $("#scene-kicker").textContent = x.kicker;
  $("#scene-title").textContent = x.title;
  $("#scene-sub").textContent = x.text;
  history.l.fill(0);
  history.r.fill(0);
  $("#readout").innerHTML = "";
  $("#readout").dataset.html = "";
  stage?.setAtmosphere({
    mode: "dust",
    grid: 0.22,
    beat: 0,
    wind: 0,
    speed: 0,
    flow: 0,
    density: 0.5,
  });
  stage?.setAtmosphere(x.atmosphere ?? {});
  show("scene");
  x.enter(ctx);
  pad.haptics.play("uiConfirm").release();
}

function leave() {
  try {
    active.exit?.(ctx);
  } finally {
    resetOutputs();
    active = null;
    show("home");
    setFocus(focus, false);
    pad.haptics.play("uiTick").release();
  }
}

/** A stage stand-in when WebGL is unavailable, so experiences never need to check. */
const NO_STAGE = new Proxy({}, { get: () => () => {} });

/** Wraps the pad so what experiences send also reaches the twin. */
function proxyPad() {
  return new Proxy(pad, {
    get(target, prop) {
      if (prop === "setLightbar") return (r, g, b) => setLightbar([r, g, b]);
      if (prop === "setPlayerLeds")
        return (mask, instant) => {
          out.playerLeds = mask;
          target.setPlayerLeds(mask, instant);
        };
      if (prop === "setMuteLed")
        return (mode) => {
          out.mute = mode;
          target.setMuteLed(mode);
        };
      if (prop === "setTrigger")
        return (which, effect) => {
          target.setTrigger(which, effect);
          out.triggers[which] = effect;
        };
      const v = Reflect.get(target, prop, target);
      return typeof v === "function" ? v.bind(target) : v;
    },
  });
}

// ---------------------------------------------------------------------------------------------
// Main loop

/** D-pad, L1/R1 or the stick move focus; holding repeats, faster the longer it is held. */
function navigate(i, now) {
  const held =
    i.buttons & (Button.right | Button.r1)
      ? 1
      : i.buttons & (Button.left | Button.l1)
        ? -1
        : Math.abs(i.lx) > 0.55
          ? Math.sign(i.lx)
          : 0;
  if (held !== nav.dir) {
    nav.dir = held;
    nav.count = 0;
    if (held) {
      setFocus(focus + held);
      nav.next = now + 0.38;
    }
    return;
  }
  if (held && now >= nav.next) {
    nav.count++;
    setFocus(focus + held);
    nav.next = now + Math.max(0.06, 0.16 - nav.count * 0.012);
  }
}

function drawMeter() {
  const canvas = $("#meter");
  const dpr = devicePixelRatio;
  const w = canvas.clientWidth * dpr;
  const h = canvas.clientHeight * dpr;
  if (!w || !h) return;
  if (canvas.width !== w) canvas.width = w;
  if (canvas.height !== h) canvas.height = h;
  const g = canvas.getContext("2d");
  g.clearRect(0, 0, w, h);
  const n = history.l.length;
  const mid = h / 2;
  const tint =
    getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#9fc0ff";
  for (const [data, dir] of [
    [history.l, -1],
    [history.r, 1],
  ]) {
    const grad = g.createLinearGradient(0, mid, 0, mid + dir * mid);
    grad.addColorStop(0, tint);
    grad.addColorStop(1, "rgba(255,255,255,0.05)");
    g.fillStyle = grad;
    g.beginPath();
    g.moveTo(0, mid);
    for (let k = 0; k < n; k++) {
      // Soft knee, so loud passages round off instead of flattening like clipping.
      const v = 1 - Math.exp(-2.4 * data[(history.at + k) % n]);
      g.lineTo((k / (n - 1)) * w, mid + dir * v * (mid - 2 * dpr));
    }
    g.lineTo(w, mid);
    g.closePath();
    g.fill();
  }
  g.fillStyle = "rgba(255,255,255,0.18)";
  g.fillRect(0, mid - dpr / 2, w, dpr);
}

function drawStage(i) {
  const c = $("#stage");
  const dpr = devicePixelRatio;
  const w = c.clientWidth;
  const h = c.clientHeight;
  if (!w || !h) return;
  if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) {
    c.width = Math.round(w * dpr);
    c.height = Math.round(h * dpr);
  }
  const g = c.getContext("2d");
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, h);
  active.draw(g, w, h, ctx, i);
}

function renderReadout() {
  // Numbers at display size, their units smaller: "140 steps/min" -> 140 + "steps/min".
  const value = (v) => {
    const m = /^([-+]?[\d.,]+°?)\s+(.+)$/.exec(v);
    return m ? `${m[1]}<small>${m[2]}</small>` : v;
  };
  const html = active
    .readout(ctx)
    .map(([k, v]) => `<div><span>${k}</span><b>${value(v)}</b></div>`)
    .join("");
  const el = $("#readout");
  if (el.dataset.html !== html) {
    el.innerHTML = html;
    el.dataset.html = html;
  }
}

function twinState(i) {
  const pos = { left: i.l2, right: i.r2 };
  return {
    buttons: i.buttons,
    lx: i.raw.lx,
    ly: i.raw.ly,
    rx: i.raw.rx,
    ry: i.raw.ry,
    l2: i.l2,
    r2: i.r2,
    touches: i.touches,
    playerLeds: out.playerLeds,
    mute: out.mute,
    resist: [resistance(out.triggers.left, pos.left), resistance(out.triggers.right, pos.right)],
  };
}

let last = performance.now();
let clockAt = 0;
const idle = { buttons: 0, lx: 0, ly: 0, rx: 0, ry: 0, l2: 0, r2: 0, touches: [] };
function loop(now) {
  requestAnimationFrame(loop);
  const dt = Math.min(0.1, (now - last) / 1000);
  last = now;
  const t = now / 1000;

  let i = null;
  if (pad) {
    i = readInput();
    pad.lastBlock(block);
    let l = 0;
    let r = 0;
    for (let k = 0; k < 64; k += 2) {
      l = Math.max(l, Math.abs(block[k]));
      r = Math.max(r, Math.abs(block[k + 1]));
    }
    history.l[history.at] = l;
    history.r[history.at] = r;
    history.at = (history.at + 1) % history.l.length;
    stage?.setHaptics(block);
    stage?.setState(twinState(i));
    stage?.setOrientation(!preview && fusion.ready ? fusion.q : null);

    if (i.pressed & Button.mute) {
      setMute(!micMuted);
      toast(micMuted ? "Microphone muted" : "Microphone on", "", MIC_ICON);
    }

    if (screen === "home") {
      navigate(i, t);
      if (i.pressed & Button.cross) start(EXPERIENCES[focus]);
      else if (i.pressed & Button.options) start(EXPERIENCES[EXPERIENCES.length - 1]);
    } else if (screen === "scene") {
      if (i.pressed & (Button.circle | Button.ps)) leave();
      else {
        ctx.t = t;
        active.update(ctx, i, dt);
        drawStage(i);
        renderReadout();
        drawMeter();
      }
    }
  } else {
    stage?.setState(idle);
    stage?.setOrientation(null);
  }
  // Project against the pose and camera used to draw this frame.
  stage?.frame(dt);
  callouts.set(calloutList());
  callouts.update(stage, i ?? idle, Boolean(stage?.twin) && screen !== "welcome", dt);
  if (t - clockAt > 1) {
    clockAt = t;
    renderStatus();
  }
}

function battery(level, charging) {
  const w = Math.max(1.5, (Math.min(100, level) / 100) * 17);
  const color = level <= 15 && charging !== "charging" ? "#ff6b6b" : "currentColor";
  const bolt =
    charging === "charging"
      ? `<path d="M12.5 3.2L9 9.5h3l-1.2 5.3L15 8h-3z" fill="#0a0d14" stroke="#0a0d14" stroke-width="0.6"/>`
      : "";
  return `<svg viewBox="0 0 26 18" width="26" height="18" aria-hidden="true"><rect x="0.75" y="2.75" width="21.5" height="12.5" rx="3.5" fill="none" stroke="currentColor" stroke-opacity="0.55" stroke-width="1.3"/><rect x="23.3" y="6.8" width="1.9" height="4.4" rx="0.9" fill="currentColor" fill-opacity="0.55"/><rect x="2.8" y="4.8" width="${w.toFixed(1)}" height="8.4" rx="2" fill="${color}"/>${bolt}</svg>`;
}

const PAD_ICON = `<svg viewBox="0 0 28 18" width="28" height="18" aria-hidden="true"><path d="M7.5 2.5h13c3 0 4.6 2 5.3 5.2l1 5.3c.4 2.4-1.9 3.9-3.6 2.4L20.5 12.8h-13L4.8 15.4c-1.7 1.5-4-.0-3.6-2.4l1-5.3C2.9 4.5 4.5 2.5 7.5 2.5z" fill="none" stroke="currentColor" stroke-width="1.3"/><circle cx="20" cy="7.6" r="1.1" fill="currentColor"/><path d="M6 7.6h3.4M7.7 5.9v3.4" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/></svg>`;

function renderStatus() {
  const time = new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  let parts = `<span class="time">${time}</span>`;
  if (pad) {
    if (preview) parts = `<span class="chip">Preview</span>${parts}`;
    else {
      const s = pad.input;
      const transport = pad.transport === "bluetooth" ? "Bluetooth" : "USB";
      parts = `<span class="pad" title="DualSense over ${transport}">${PAD_ICON}${transport}</span><span class="battery" title="${s.battery}%">${battery(s.battery, s.charging)}${s.battery}%</span>${parts}`;
    }
  }
  $("#status").innerHTML = parts;
}

const MIC_ICON = `<svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><rect x="9" y="3.5" width="6" height="11" rx="3" fill="none" stroke="#ff9a4d" stroke-width="1.6"/><path d="M6 11.5a6 6 0 0 0 12 0M12 17.5v3" fill="none" stroke="#ff9a4d" stroke-width="1.6" stroke-linecap="round"/></svg>`;

/** A notification in the top-right corner, the way the console shows them. */
function toast(title, detail = "", icon = PAD_ICON) {
  const el = document.createElement("div");
  el.className = "toast";
  el.setAttribute("role", "status");
  el.innerHTML = `${icon}<div><b>${title}</b>${detail ? `<span>${detail}</span>` : ""}</div>`;
  $("#toasts").append(el);
  setTimeout(() => el.classList.add("out"), 3600);
  setTimeout(() => el.remove(), 4200);
}

// ---------------------------------------------------------------------------------------------
// Measurement (needs a real controller)

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function collect(ms) {
  const list = [];
  const on = () => list.push(pad.input.accel.slice());
  pad.addEventListener("input", on);
  await sleep(ms);
  pad.removeEventListener("input", on);
  return list;
}

function tremor(list) {
  if (!list.length) return 0;
  const m = [0, 1, 2].map((i) => list.reduce((a, s) => a + s[i], 0) / list.length);
  return (
    Math.sqrt(
      list.reduce((a, s) => a + (s[0] - m[0]) ** 2 + (s[1] - m[1]) ** 2 + (s[2] - m[2]) ** 2, 0) /
        list.length,
    ) * 1000
  );
}

async function runMeasure(s) {
  if (preview) {
    s.lines = [["Preview", "Needs a real controller"]];
    return;
  }
  s.running = true;
  s.phase = "rest";
  s.lines = [["Status", "Keep still"]];
  const rest = await collect(800);
  const restMg = tremor(rest);
  s.phase = "hd";
  pad.haptics.tone({ freq: 60, attack: 0, hold: 1.1, decay: 0, gain: 0.8 }).release();
  await sleep(200);
  const hd = tremor(await collect(800));
  await sleep(500);
  const onsets = [];
  s.phase = "latency";
  for (let k = 0; k < 5; k++) {
    s.lines = [["Status", `Latency ${k + 1} of 5`]];
    const base = await collect(250);
    const m = [0, 1, 2].map((i) => base.reduce((a, v) => a + v[i], 0) / base.length);
    const threshold = Math.max(restMg * 8, 60) / 1000;
    let hit = null;
    const t0 = performance.now();
    const on = () => {
      const a = pad.input.accel;
      if (hit === null && Math.hypot(a[0] - m[0], a[1] - m[1], a[2] - m[2]) > threshold)
        hit = performance.now() - t0;
    };
    pad.addEventListener("input", on);
    pad.haptics.tone({ freq: 60, attack: 0, hold: 0.35, decay: 0, gain: 0.8 }).release();
    await sleep(500);
    pad.removeEventListener("input", on);
    if (hit !== null) onsets.push(hit);
    await sleep(250);
  }
  onsets.sort((a, b) => a - b);
  const median = onsets.length ? `${Math.round(onsets[onsets.length >> 1])} ms` : "n/a";
  const ok = hd > restMg * 10 && hd > 100;
  s.result = { restMg, hd, median, ok };
  s.lines = [
    ["At rest", `${restMg.toFixed(1)} mg`],
    ["HD haptics", `${Math.round(hd)} mg`],
    ["Latency", median],
    ["Verdict", ok ? "Working" : "No clear vibration"],
  ];
  s.phase = "done";
  s.running = false;
}

// ---------------------------------------------------------------------------------------------
// Startup

let imuAt = 0;
function onImu() {
  const now = performance.now();
  const dt = imuAt ? (now - imuAt) / 1000 : 0;
  imuAt = now;
  const s = pad.input;
  fusion.update(s.gyro, s.accel, dt);
}

async function begin(p, isPreview) {
  // The picker, preview and auto-reconnect can all finish in the same startup.
  // Only the first session wins, even when two sessions share one HID device.
  if (pad) return p.close({ keepDeviceOpen: !!pad.device && pad.device === p.device });
  pad = p;
  preview = isPreview;
  prevButtons = pad.input.buttons;
  // Clear anything a previous visit left on the controller (a stiff trigger, a lit mute light).
  resetOutputs();
  show("home");
  setFocus(focus, false);
  pad.haptics.play("uiConfirm").release();
  if (!preview) {
    fusion.ready = false;
    imuAt = 0;
    pad.addEventListener("input", onImu);
    const transport = pad.transport === "bluetooth" ? "Bluetooth" : "USB";
    toast("DualSense connected", `${transport} · ${pad.input.battery}% battery`);
  }
  renderStatus();
}

function end() {
  if (!pad) return;
  try {
    if (active) active.exit?.(ctx);
  } catch (e) {
    console.warn(e);
  }
  pad.removeEventListener("input", onImu);
  pad.close().catch((e) => console.warn("disconnect cleanup failed", e));
  active = null;
  pad = null;
  show("welcome");
  renderStatus();
}

async function main() {
  buildTiles();
  renderLegend();
  renderStatus();
  // Start the 3D stage once the page has painted: compiling shaders blocks the main thread, and the
  // words should never wait for the pictures.
  requestAnimationFrame(() =>
    setTimeout(() => {
      try {
        stage = new Stage($("#three"));
        syncStageLayout();
        stage.setTint(getComputedStyle(document.documentElement).getPropertyValue("--tint").trim());
        stage.setLightbar(out.lightbar);
        if (screen === "home") setFocus(focus, false);
        if (screen === "scene") {
          ctx.stage = stage;
          stage.setAtmosphere(active.atmosphere ?? {});
        }
        stage
          .load(new URL("./assets/dualsense.glb?v=3", import.meta.url).href)
          .then(() => renderLegend())
          .catch((e) => console.warn(e));
      } catch (e) {
        console.warn("WebGL unavailable", e);
      }
    }),
  );
  requestAnimationFrame(loop);
  // Wire the buttons before anything async, so a slow load or a stuck device never leaves them dead.
  const ready = load(new URL("./lib/ds5native.wasm", import.meta.url)).then((e) => (engine = e));
  const say = (text) => ($("#support").textContent = text);
  if (!("hid" in navigator)) {
    $("#connect").disabled = true;
    say(
      "This browser cannot talk to controllers (no WebHID). Use Chrome or Edge on a computer, or try the preview.",
    );
  } else {
    navigator.hid.addEventListener("disconnect", (e) => {
      if (pad && !preview && e.device === pad.device) {
        end();
        toast("DualSense disconnected");
      }
    });
  }
  $("#connect").addEventListener("click", async () => {
    try {
      // The picker must open while the click still counts as a user gesture, so ask first.
      const [device] = await navigator.hid.requestDevice({ filters: DualSense.filters });
      if (!device) return say("No controller chosen. Is it switched on and paired?");
      say("Connecting…");
      await begin(await DualSense.open(await ready, device), false);
    } catch (e) {
      say(`Could not connect: ${e.message}`);
    }
  });
  $("#preview").addEventListener("click", async () =>
    begin(new VirtualDualSense(await ready), true),
  );
  // Leave the controller as we found it: triggers loose, lights back to normal.
  addEventListener("pagehide", () => {
    if (pad && !preview) {
      if (active) active.exit?.(ctx);
      resetOutputs();
      pad.setMuteLed("off");
      // The pump's timer may never fire again once the page is going away.
      pad.flush();
    }
  });
  await ready;
  if (params.has("preview")) begin(new VirtualDualSense(engine), true);
  else if ("hid" in navigator) {
    // Reconnect a controller this site was already given, without blocking the buttons.
    DualSense.known(engine)
      .then((known) => Promise.all(known.map((p) => begin(p, false))))
      .catch((e) => console.warn("reconnect failed", e));
  }
  window.studio = {
    get pad() {
      return pad;
    },
    get screen() {
      return screen;
    },
    start: (id) => start(EXPERIENCES.find((x) => x.id === id)),
    stage: () => stage,
    fusion,
    glyph,
  };
}

main();
