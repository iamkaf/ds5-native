// The studio's experiences. Each one is played with the controller: no on-screen controls.
//
// Interface: { id, kicker, title, text, tint, light, hints, atmosphere?, layout?, enter(ctx),
//              exit(ctx), update(ctx, input, dt), draw(g, w, h, ctx, input), readout(ctx) }
// `input` has sticks (lx, ly, rx, ry), triggers (l2, r2), buttons, `pressed` (new this frame),
// touches, gyro and accel. `ctx` has the pad, the time `t`, the 3D `stage`, the motion `fusion`,
// `preview` and a per-experience state object `s`.

import { Button } from "./lib/index.js";

const TAU = Math.PI * 2;
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const mix = (a, b, u) => a + (b - a) * u;
const ink = "#f5f7fb";
const ink2 = "rgba(232,238,250,0.62)";
const ink3 = "rgba(232,238,250,0.14)";
const rgb = (c, a = 1) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;

function stop(voice, fade = 0.25) {
  if (voice) {
    voice.stop(fade);
    voice.release();
  }
}

function font(g, size, weight = 600) {
  g.font = `${weight} ${size}px Inter, -apple-system, BlinkMacSystemFont, system-ui, sans-serif`;
  g.letterSpacing = size > 40 ? `${-size * 0.04}px` : "0px";
}

function caps(g, text, x, y, color = ink2) {
  font(g, 11, 650);
  g.letterSpacing = "1.4px";
  g.fillStyle = color;
  g.fillText(text.toUpperCase(), x, y);
  g.letterSpacing = "0px";
}

/**
 * Physical trigger travel (0..1) for an analog reading. The reading lags the mechanism by about one
 * of the ten effect zones: an effect that starts in zone 3 is felt at a reading of 0.2.
 */
export const travel = (analog) => (analog <= 0.005 ? 0 : clamp(analog + 0.1, 0, 1));

/** How hard an effect pushes back in zone `z` (0..9), as 0..1. */
function zoneResistance(e, z) {
  if (!e || e.mode === "off") return 0;
  const s = (v) => clamp((v ?? 0) / 8, 0, 1);
  switch (e.mode) {
    case "feedback":
      return z >= e.start ? s(e.strength) : 0;
    case "weapon":
      return z >= e.start && z <= e.end ? s(e.strength) : 0;
    case "bow":
      return z >= e.start && z <= e.end
        ? s(e.strength) * (0.4 + (0.6 * (z - e.start)) / Math.max(1, e.end - e.start))
        : 0;
    case "slope": {
      if (z < e.start) return 0;
      const u = clamp((z - e.start) / Math.max(1, e.end - e.start), 0, 1);
      return s(mix(e.startStrength, e.endStrength, u));
    }
    case "vibration":
      return z >= e.start ? s(e.amplitude) : 0;
    case "galloping":
      return z >= e.start && z <= e.end ? 0.5 : 0;
    case "machine":
      return z >= e.start && z <= e.end ? s((e.amplitudeA + e.amplitudeB) / 2) : 0;
    case "multiFeedback":
      return s(e.zones?.[z]);
    default:
      return 0;
  }
}

/**
 * How hard a trigger effect pushes back at an analog reading, as 0..1. Drives the glow on the 3D
 * triggers so you can see where the resistance is.
 */
export function resistance(e, analog) {
  return zoneResistance(e, Math.min(9, Math.floor(travel(analog) * 10)));
}

/** A trigger's travel as a horizontal track with its resistance profile and the current pull. */
function triggerTrack(g, x, y, w, effect, pos, color, label) {
  const segs = 10;
  const gap = 3;
  const sw = (w - gap * (segs - 1)) / segs;
  for (let z = 0; z < segs; z++) {
    const r = zoneResistance(effect, z);
    g.fillStyle = r > 0 ? rgb(color, 0.18 + 0.7 * r) : ink3;
    g.beginPath();
    g.roundRect(x + z * (sw + gap), y, sw, 8, 3);
    g.fill();
  }
  g.fillStyle = ink;
  g.shadowColor = "#fff";
  g.shadowBlur = 10;
  g.beginPath();
  g.roundRect(x + travel(pos) * w - 1.5, y - 7, 3, 22, 1.5);
  g.fill();
  g.shadowBlur = 0;
  caps(g, label, x, y - 14);
}

// ---------------------------------------------------------------------------------------------

const SURFACES = [
  ["Concrete", [170, 176, 186]],
  ["Wood", [200, 130, 72]],
  ["Metal", [130, 175, 230]],
  ["Grass", [90, 200, 110]],
  ["Gravel", [205, 185, 145]],
  ["Sand", [240, 210, 150]],
  ["Snow", [235, 242, 255]],
  ["Water", [60, 150, 240]],
  ["Mud", [140, 100, 64]],
  ["Ice", [145, 230, 255]],
  ["Glass", [180, 245, 220]],
  ["Leaves", [225, 150, 55]],
  ["Dry soil", [185, 140, 95]],
];

const footsteps = {
  id: "footsteps",
  kicker: "Texture",
  title: "Footsteps",
  text: "Walk across thirteen surfaces. Each foot lands on its own grip, and the ground tells you what it is.",
  tint: "#3a2a14",
  light: [205, 185, 145],
  atmosphere: { mode: "dust", grid: 0.32 },
  hints: [
    ["lstick", "Walk"],
    ["dpadV", "Surface"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = { surface: 4, shown: 4, foot: 0, next: 0, prints: [], steps: [], dist: 0 };
    ctx.pad.setLightbar(...SURFACES[4][1]);
  },
  update(ctx, i, dt) {
    const s = ctx.s;
    if (i.pressed & (Button.up | Button.down)) {
      s.surface = clamp(s.surface + (i.pressed & Button.down ? 1 : -1), 0, SURFACES.length - 1);
      ctx.pad.setLightbar(...SURFACES[s.surface][1]);
      ctx.pad.haptics.play("uiTick").release();
    }
    s.shown += (s.surface - s.shown) * Math.min(1, dt * 12);
    const speed = Math.hypot(i.lx, i.ly);
    s.dist += speed * dt;
    if (speed > 0.2 && ctx.t >= s.next) {
      ctx.pad.haptics.play("footstep", [s.surface, s.foot, 0.35 + 0.65 * speed]).release();
      s.prints.push({ t: ctx.t, foot: s.foot, surface: s.surface, d: s.dist });
      s.steps.push(ctx.t);
      ctx.stage.ripple({
        x: s.foot ? 0.55 : -0.55,
        z: 0.6,
        size: 0.45 + speed * 0.45,
        life: 0.9,
        color: `rgb(${SURFACES[s.surface][1].join(",")})`,
        strength: 0.4 + speed * 0.6,
      });
      s.foot ^= 1;
      s.next = ctx.t + 0.64 - 0.34 * speed;
    }
    s.prints = s.prints.filter((p) => ctx.t - p.t < 5);
    s.steps = s.steps.filter((t) => ctx.t - t < 3);
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    // Surface picker, like a wheel: the current one large, neighbours fading away.
    g.textBaseline = "middle";
    g.textAlign = "left";
    for (let k = 0; k < SURFACES.length; k++) {
      const d = k - s.shown;
      if (Math.abs(d) > 3.2) continue;
      const y = h / 2 + d * 46;
      const near = 1 - Math.min(1, Math.abs(d));
      font(g, mix(20, 40, near), mix(500, 700, near));
      g.fillStyle = rgb([245, 247, 251], mix(0.18, 1, near) * (1 - Math.abs(d) / 3.6));
      g.fillText(SURFACES[k][0], 0, y);
    }
    // Footprints walking up the page: the newest at the top, older ones sliding away below.
    const xc = w * 0.72;
    for (const p of s.prints) {
      const age = ctx.t - p.t;
      const y = h * 0.22 + (s.dist - p.d) * 210;
      const fade = clamp(1 - age / 5, 0, 1) * clamp((h - y) / (h * 0.3), 0, 1);
      if (fade <= 0) continue;
      const c = SURFACES[p.surface][1];
      const side = p.foot ? 1 : -1;
      g.save();
      g.translate(xc + side * 18, y);
      g.rotate(side * 0.1);
      g.scale(side, 1);
      g.globalAlpha = fade;
      g.fillStyle = rgb(c);
      g.shadowColor = rgb(c, 0.8);
      g.shadowBlur = 18 * clamp(1 - age * 2, 0, 1);
      g.beginPath();
      // Forefoot, a little wider on the outside, then the heel.
      g.ellipse(1.2, -8, 9, 14, 0.08, 0, TAU);
      g.ellipse(0, 15.5, 6.6, 7.6, 0, 0, TAU);
      g.fill();
      g.restore();
    }
  },
  readout(ctx) {
    return [["Pace", `${Math.round((ctx.s.steps.length / 3) * 60)} steps/min`]];
  },
};

// ---------------------------------------------------------------------------------------------

function bolt(seed, x0, y0, len) {
  let r = seed;
  const rand = () => (r = (r * 9301 + 49297) % 233280) / 233280;
  const pts = [[x0, y0]];
  let x = x0;
  let y = y0;
  while (y < y0 + len) {
    y += 14 + rand() * 26;
    x += (rand() - 0.5) * 46;
    pts.push([x, y]);
  }
  return pts;
}

const rain = {
  id: "rain",
  kicker: "Weather",
  title: "Rain",
  text: "Every drop lands somewhere on the grips. Squeeze L2 for a downpour, R2 for wind, and call thunder.",
  tint: "#0d3a6b",
  light: [60, 130, 230],
  atmosphere: { mode: "rain", density: 0.3, grid: 0.12 },
  hints: [
    ["l2", "Downpour"],
    ["r2", "Wind"],
    ["cross", "Thunder"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    const rainV = ctx.pad.haptics.play("rain", [1]);
    const wind = ctx.pad.haptics.play("wind", [1]);
    wind.setParam(0, 0.0001);
    ctx.s = { rain: rainV, wind, intensity: 0.3, windAmt: 0, flash: -9, strike: -9, seed: 1 };
    ctx.pad.setLightbar(60, 130, 230);
    // The heavier the rain, the harder L2 pushes back.
    ctx.pad.setTrigger("left", {
      mode: "slope",
      start: 1,
      end: 9,
      startStrength: 1,
      endStrength: 5,
    });
    ctx.pad.setTrigger("right", { mode: "feedback", start: 2, strength: 1 });
  },
  exit(ctx) {
    stop(ctx.s.rain, 0.6);
    stop(ctx.s.wind, 0.6);
  },
  update(ctx, i, dt) {
    const s = ctx.s;
    s.intensity += (Math.max(0.25, i.l2) - s.intensity) * Math.min(1, dt * 4);
    s.windAmt += (i.r2 - s.windAmt) * Math.min(1, dt * 3);
    s.rain.setParam(0, s.intensity);
    s.wind.setParam(0, Math.max(0.0001, s.windAmt));
    ctx.stage.setAtmosphere({ density: s.intensity, wind: s.windAmt * 0.9 });
    if (i.pressed & Button.cross) {
      const delay = 0.3 + Math.random() * 1.2;
      s.flash = ctx.t;
      s.seed = Math.floor(Math.random() * 10000);
      ctx.stage.flash("#c8d8ff", 1.6);
      setTimeout(() => {
        ctx.pad.haptics.play("thunder").release();
        ctx.stage.flash("#9fb6ff", 0.6);
        ctx.stage.ripple({ size: 5, life: 2.2, color: "#9fb6ff", strength: 0.6 });
      }, delay * 1000);
    }
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const flash = clamp(1 - (ctx.t - s.flash) / 0.4, 0, 1);
    if (flash > 0) {
      const pts = bolt(s.seed, w * 0.55, 0, h * 0.8);
      g.strokeStyle = `rgba(220,232,255,${flash})`;
      g.shadowColor = "#bcd0ff";
      g.shadowBlur = 24;
      g.lineWidth = 2.5;
      g.lineJoin = "round";
      g.beginPath();
      pts.forEach(([x, y], k) => (k ? g.lineTo(x, y) : g.moveTo(x, y)));
      g.stroke();
      g.shadowBlur = 0;
    }
    // Two gauges: rain and wind, as soft arcs.
    const R = Math.min(w * 0.17, h * 0.3);
    for (const [k, v, label] of [
      [0, s.intensity, "Rain"],
      [1, s.windAmt, "Wind"],
    ]) {
      const cx = R + 10 + k * (R * 2 + 48);
      const cy = h * 0.55;
      g.lineCap = "round";
      g.lineWidth = 8;
      g.strokeStyle = ink3;
      g.beginPath();
      g.arc(cx, cy, R, Math.PI * 0.75, Math.PI * 2.25);
      g.stroke();
      g.strokeStyle = k ? "#bfe0ff" : "#6fa8ff";
      g.shadowColor = g.strokeStyle;
      g.shadowBlur = 14;
      g.beginPath();
      g.arc(cx, cy, R, Math.PI * 0.75, Math.PI * 0.75 + Math.PI * 1.5 * clamp(v, 0, 1));
      g.stroke();
      g.shadowBlur = 0;
      font(g, R * 0.5, 650);
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillStyle = ink;
      g.fillText(`${Math.round(v * 100)}`, cx, cy);
      g.textBaseline = "alphabetic";
      caps(g, label, cx - 18, cy + R * 0.95);
    }
    g.textAlign = "left";
  },
  readout() {
    return [];
  },
};

// ---------------------------------------------------------------------------------------------

const GUNS = [
  { name: "Pistol", gun: 0, mag: 12, strength: 6, auto: 0, start: 4, end: 6 },
  { name: "Rifle", gun: 1, mag: 30, strength: 8, auto: 600, start: 3, end: 5 },
  { name: "Shotgun", gun: 2, mag: 8, strength: 8, auto: 0, start: 5, end: 8 },
  { name: "SMG", gun: 3, mag: 32, strength: 5, auto: 900, start: 2, end: 4 },
  { name: "Sniper", gun: 4, mag: 5, strength: 8, auto: 0, start: 6, end: 8 },
];

const firearms = {
  id: "firearms",
  kicker: "Adaptive triggers",
  title: "Firearms",
  text: "R2 resists, then breaks with a click, and the shot lands exactly on the break. Switch to full auto and the trigger rattles at the fire rate.",
  tint: "#401418",
  light: [235, 80, 70],
  atmosphere: { mode: "calm", grid: 0.2 },
  hints: [
    ["r2", "Fire"],
    ["l1", "Previous"],
    ["r1", "Next"],
    ["triangle", "Auto"],
    ["square", "Reload"],
    ["circle", "Back"],
  ],
  arm(ctx) {
    const s = ctx.s;
    const g = GUNS[s.index];
    const auto = s.auto && g.auto > 0;
    s.effect = auto
      ? { mode: "vibration", start: 3, amplitude: 6, frequency: Math.round(g.auto / 60) }
      : { mode: "weapon", start: g.start, end: g.end, strength: g.strength };
    ctx.pad.setTrigger("right", s.effect);
  },
  enter(ctx) {
    ctx.s = {
      index: 0,
      shown: 0,
      ammo: GUNS[0].mag,
      auto: false,
      fired: false,
      kick: -9,
      reloadUntil: 0,
      voice: null,
      r2: 0,
      shots: 0,
    };
    ctx.pad.setLightbar(235, 80, 70);
    this.arm(ctx);
  },
  exit(ctx) {
    stop(ctx.s.voice, 0.01);
  },
  shot(ctx) {
    ctx.s.kick = ctx.t;
    ctx.s.shots++;
    ctx.stage.flash("#ffd7a8", 0.3);
    ctx.stage.ripple({ x: 0.7, z: -0.2, size: 1.6, life: 0.5, color: "#ffb38a", strength: 0.7 });
  },
  update(ctx, i, dt) {
    const s = ctx.s;
    s.r2 = i.r2;
    const g = GUNS[s.index];
    s.shown += (s.index - s.shown) * Math.min(1, dt * 14);
    if (i.pressed & (Button.l1 | Button.r1)) {
      s.index = (s.index + (i.pressed & Button.r1 ? 1 : GUNS.length - 1)) % GUNS.length;
      s.ammo = GUNS[s.index].mag;
      s.auto = s.auto && GUNS[s.index].auto > 0;
      stop(s.voice, 0.01);
      s.voice = null;
      this.arm(ctx);
      ctx.pad.haptics.play("uiTick").release();
    }
    if (i.pressed & Button.triangle && g.auto > 0) {
      s.auto = !s.auto;
      this.arm(ctx);
      ctx.pad.haptics.play("uiConfirm").release();
    }
    if (i.pressed & Button.square && ctx.t >= s.reloadUntil) {
      ctx.pad.haptics.play("reload").release();
      s.reloadUntil = ctx.t + 1.1;
      setTimeout(() => (s.ammo = GUNS[s.index].mag), 1000);
    }
    const reloading = ctx.t < s.reloadUntil;
    const brk = (g.end + 0.6) / 10;
    const pulled = s.auto ? i.r2 > 0.4 : travel(i.r2) > brk;
    if (s.auto && g.auto > 0) {
      const firing = pulled && s.ammo > 0 && !reloading;
      if (firing && !s.voice) s.voice = ctx.pad.haptics.play("automaticFire", [g.gun, g.auto]);
      if (!firing && s.voice) {
        stop(s.voice, 0.01);
        s.voice = null;
      }
      if (firing) {
        const before = Math.ceil(s.ammo);
        s.ammo = Math.max(0, s.ammo - (g.auto / 60) * dt);
        if (Math.ceil(s.ammo) !== before) this.shot(ctx);
      }
    } else if (pulled && !s.fired) {
      s.fired = true;
      if (s.ammo >= 1 && !reloading) {
        ctx.pad.haptics.play("gunshot", [g.gun]).release();
        s.ammo -= 1;
        this.shot(ctx);
      } else {
        ctx.pad.haptics.play("dryFire").release();
      }
    } else if (i.r2 < 0.3) {
      s.fired = false;
    }
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const gun = GUNS[s.index];
    const kick = clamp(1 - (ctx.t - s.kick) / 0.12, 0, 1);
    // Weapon selector, between the shoulder buttons that move it.
    g.textBaseline = "alphabetic";
    const keycap = (label, x) => {
      g.strokeStyle = "rgba(255,255,255,0.35)";
      g.lineWidth = 1.2;
      g.beginPath();
      g.roundRect(x, 6, 28, 22, 6);
      g.stroke();
      font(g, 11, 650);
      g.fillStyle = ink2;
      g.textAlign = "center";
      g.fillText(label, x + 14, 21);
      g.textAlign = "left";
    };
    keycap("L1", 0);
    let x = 42;
    GUNS.forEach((gu, k) => {
      const on = k === s.index;
      font(g, 15, on ? 650 : 500);
      g.fillStyle = on ? ink : ink2;
      g.fillText(gu.name, x, 22);
      if (on) {
        g.fillStyle = "#ff6a5c";
        g.fillRect(x, 32, g.measureText(gu.name).width, 2);
      }
      x += g.measureText(gu.name).width + 26;
    });
    keycap("R1", x - 12);
    // Ammo, big.
    font(g, Math.min(180, h * 0.42), 700);
    g.textAlign = "left";
    g.fillStyle = ink;
    if (kick > 0) {
      g.shadowColor = "#ffb38a";
      g.shadowBlur = 40 * kick;
    }
    const ammo = String(Math.ceil(s.ammo));
    g.fillText(ammo, -4 + kick * 3, h * 0.6 - kick * 10);
    g.shadowBlur = 0;
    const aw = g.measureText(ammo).width;
    font(g, 22, 500);
    g.fillStyle = ink2;
    g.fillText(`/ ${gun.mag}`, aw + 10, h * 0.6);
    // Magazine.
    const n = gun.mag;
    const pw = Math.min(14, (w * 0.9) / n - 4);
    for (let k = 0; k < n; k++) {
      g.fillStyle = k < Math.ceil(s.ammo) ? ink : ink3;
      g.beginPath();
      g.roundRect(k * (pw + 4), h * 0.66, pw, 5, 2.5);
      g.fill();
    }
    // The trigger: where it resists and where your finger is.
    triggerTrack(g, 0, h * 0.86, Math.min(w, 420), s.effect, s.r2, [255, 106, 92], "R2 travel");
  },
  readout(ctx) {
    const s = ctx.s;
    const g = GUNS[s.index];
    return [
      ["Mode", s.auto && g.auto ? `Auto ${g.auto} rpm` : "Semi"],
      ["Status", ctx.t < s.reloadUntil ? "Reloading" : s.ammo < 1 ? "Empty" : "Ready"],
    ];
  },
};

// ---------------------------------------------------------------------------------------------

const explosions = {
  id: "explosions",
  kicker: "Spatial",
  title: "Explosions",
  text: "Aim with the right stick, set the distance with L2, and squeeze R2 through its break to detonate. Far blasts arrive late and soft; near ones hit hard on one side.",
  tint: "#4a2208",
  light: [255, 140, 40],
  atmosphere: { mode: "embers", density: 0.3, grid: 0.18 },
  hints: [
    ["rstick", "Direction"],
    ["l2", "Distance"],
    ["r2", "Detonate"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = { az: 0.6, dist: 20, blasts: [], armed: true };
    ctx.pad.setLightbar(255, 140, 40);
    ctx.pad.setTrigger("right", { mode: "weapon", start: 3, end: 6, strength: 7 });
    ctx.pad.setTrigger("left", { mode: "feedback", start: 0, strength: 2 });
  },
  detonate(ctx) {
    const s = ctx.s;
    const near = 8;
    const far = 160;
    const gain = s.dist <= near ? 1 : clamp((near / s.dist - near / far) / (1 - near / far), 0, 1);
    const delay = s.dist / 343;
    const az = s.az;
    const dist = s.dist;
    const b = { t: ctx.t, az, dist, arrive: ctx.t + delay, felt: false };
    s.blasts.push(b);
    setTimeout(() => {
      const v = ctx.pad.haptics.play("explosion", [1]);
      v.setPan(Math.sin(az));
      v.setGain(0.25 + 0.75 * gain);
      v.release();
      b.felt = true;
      ctx.stage.flash("#ff9a40", Math.max(0.3, 1.3 - dist / 110));
      const r = 0.4 + (dist / 120) * 4;
      ctx.stage.ripple({
        x: Math.sin(az) * r,
        z: -Math.cos(az) * r,
        size: 2.5 + gain * 3,
        life: 1.6,
        color: "#ffae5c",
        strength: 0.5 + gain * 0.5,
      });
      ctx.stage.setAtmosphere({ density: 1 });
      setTimeout(() => ctx.stage.setAtmosphere({ density: 0.3 }), 900);
    }, delay * 1000);
  },
  update(ctx, i) {
    const s = ctx.s;
    if (Math.hypot(i.rx, i.ry) > 0.35) s.az = Math.atan2(i.rx, -i.ry);
    s.dist = 6 + i.l2 * 114;
    const pulled = travel(i.r2) > 0.66;
    if ((pulled && s.armed) || i.pressed & Button.cross) this.detonate(ctx);
    if (pulled) s.armed = false;
    if (i.r2 < 0.3) s.armed = true;
    s.blasts = s.blasts.filter((b) => ctx.t - b.t < 3);
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const R = Math.min(w * 0.46, h * 0.46);
    const cx = R + 4;
    const cy = h / 2;
    // Range rings and bearing ticks.
    g.lineWidth = 1;
    for (const [f, label] of [
      [0.33, "40 m"],
      [0.66, "80 m"],
      [1, "120 m"],
    ]) {
      g.strokeStyle = ink3;
      g.beginPath();
      g.arc(cx, cy, R * f, 0, TAU);
      g.stroke();
      font(g, 11, 550);
      g.fillStyle = ink2;
      g.fillText(label, cx + 6, cy - R * f + 14);
    }
    for (let k = 0; k < 36; k++) {
      const a = (k / 36) * TAU;
      const r0 = k % 9 === 0 ? R - 10 : R - 5;
      g.strokeStyle = k % 9 === 0 ? ink2 : ink3;
      g.beginPath();
      g.moveTo(cx + Math.sin(a) * r0, cy - Math.cos(a) * r0);
      g.lineTo(cx + Math.sin(a) * R, cy - Math.cos(a) * R);
      g.stroke();
    }
    // You.
    g.fillStyle = ink;
    g.beginPath();
    g.arc(cx, cy, 4.5, 0, TAU);
    g.fill();
    // Aim line and marker.
    const r = (s.dist / 120) * R;
    const mx = cx + Math.sin(s.az) * r;
    const my = cy - Math.cos(s.az) * r;
    const grad = g.createLinearGradient(cx, cy, mx, my);
    grad.addColorStop(0, "rgba(255,170,90,0)");
    grad.addColorStop(1, "rgba(255,170,90,0.8)");
    g.strokeStyle = grad;
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(cx, cy);
    g.lineTo(mx, my);
    g.stroke();
    g.strokeStyle = "#ffb070";
    g.shadowColor = "#ff9a40";
    g.shadowBlur = 16;
    g.beginPath();
    g.arc(mx, my, 11, 0, TAU);
    g.stroke();
    g.shadowBlur = 0;
    // Blasts: the sound front travels toward you; the hit lands when it arrives.
    for (const b of s.blasts) {
      const br = (b.dist / 120) * R;
      const bx = cx + Math.sin(b.az) * br;
      const by = cy - Math.cos(b.az) * br;
      const age = ctx.t - b.t;
      const fade = clamp(1 - age / 3, 0, 1);
      g.fillStyle = `rgba(255,200,120,${fade})`;
      g.shadowColor = "#ff9a40";
      g.shadowBlur = 30 * fade;
      g.beginPath();
      g.arc(bx, by, 6 + 10 * fade, 0, TAU);
      g.fill();
      g.shadowBlur = 0;
      g.strokeStyle = `rgba(255,170,90,${fade * 0.8})`;
      g.lineWidth = 2;
      g.beginPath();
      g.arc(bx, by, age * 343 * (R / 120), 0, TAU);
      g.stroke();
    }
  },
  readout(ctx) {
    const s = ctx.s;
    const deg = Math.round((s.az * 180) / Math.PI);
    return [
      ["Bearing", `${deg > 0 ? "+" : ""}${deg}°`],
      ["Distance", `${Math.round(s.dist)} m`],
      ["Arrives", `${Math.round((s.dist / 343) * 1000)} ms`],
    ];
  },
};

// ---------------------------------------------------------------------------------------------

const vehicle = {
  id: "vehicle",
  kicker: "Simulation",
  title: "Vehicle",
  text: "R2 is the accelerator and L2 a brake pedal that firms up as you press. Feel the engine climb through the gears and the road go by underneath.",
  tint: "#0d3d3a",
  light: [60, 220, 200],
  atmosphere: { mode: "speed", speed: 0, grid: 0.4 },
  hints: [
    ["r2", "Throttle"],
    ["l2", "Brake"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    const engine = ctx.pad.haptics.play("engine", [900]);
    const road = ctx.pad.haptics.play("road", [0.1, 3.5]);
    road.setGain(0.7);
    ctx.s = { engine, road, speed: 0, rpm: 900, gear: 1, abs: false, l2: 0, r2: 0, shift: -9 };
    ctx.pad.setTrigger("right", { mode: "feedback", start: 0, strength: 2 });
    ctx.pad.setTrigger("left", {
      mode: "slope",
      start: 1,
      end: 9,
      startStrength: 1,
      endStrength: 6,
    });
    ctx.pad.setLightbar(60, 220, 200);
  },
  exit(ctx) {
    ctx.s.exited = true;
    clearTimeout(ctx.s.kick);
    stop(ctx.s.engine, 0.4);
    stop(ctx.s.road, 0.4);
    ctx.stage.setAtmosphere({ speed: 0, flow: 0 });
  },
  update(ctx, i, dt) {
    const s = ctx.s;
    s.l2 = i.l2;
    s.r2 = i.r2;
    const a = i.r2 * 7 - i.l2 * 14 - 0.4 - s.speed * 0.015;
    s.speed = clamp(s.speed + a * dt, 0, 62);
    const gear = Math.min(6, Math.floor(s.speed / 10) + 1);
    if (gear !== s.gear) {
      const up = gear > s.gear;
      s.gear = gear;
      s.shift = ctx.t;
      // The shift lands in both hands and kicks the throttle trigger, like a clutch engaging.
      ctx.pad.haptics.play("impact", [up ? 0.85 : 0.5]).release();
      if (up) {
        ctx.pad.setTrigger("right", { mode: "vibration", start: 0, amplitude: 8, frequency: 45 });
        clearTimeout(s.kick);
        s.kick = setTimeout(() => {
          if (!s.exited) ctx.pad.setTrigger("right", { mode: "feedback", start: 0, strength: 2 });
        }, 110);
      }
    }
    const inGear = (s.speed - (s.gear - 1) * 10) / 10;
    const target = 900 + inGear * 5200 + i.r2 * 500 + (s.speed < 0.5 ? i.r2 * 2500 : 0);
    s.rpm += (target - s.rpm) * Math.min(1, dt * 6);
    s.engine.setParam(0, s.rpm);
    s.engine.setParam(1, i.r2);
    s.road.setParam(0, Math.max(0.05, s.speed));
    s.road.setGain(s.speed < 0.3 ? 0 : 0.7);
    ctx.stage.setAtmosphere({ speed: s.speed / 62, flow: s.speed * 0.5 });
    const abs = i.l2 > 0.85 && s.speed > 8;
    if (abs !== s.abs) {
      s.abs = abs;
      ctx.pad.setTrigger(
        "left",
        abs
          ? {
              mode: "machine",
              start: 1,
              end: 9,
              amplitudeA: 2,
              amplitudeB: 6,
              frequency: 30,
              period: 2,
            }
          : { mode: "slope", start: 1, end: 9, startStrength: 1, endStrength: 6 },
      );
    }
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const R = Math.min(w * 0.36, h * 0.44);
    const cx = R + 12;
    const cy = h * 0.52;
    const a0 = Math.PI * 0.75;
    const a1 = Math.PI * 2.25;
    // Ticks every 1000 rpm, red line at 6500.
    for (let k = 0; k <= 7; k++) {
      const a = a0 + ((a1 - a0) * k) / 7;
      g.strokeStyle = k >= 6.5 ? "#ff6b5b" : ink2;
      g.lineWidth = 2;
      g.beginPath();
      g.moveTo(cx + Math.cos(a) * (R - 22), cy + Math.sin(a) * (R - 22));
      g.lineTo(cx + Math.cos(a) * (R - 12), cy + Math.sin(a) * (R - 12));
      g.stroke();
      font(g, 12, 600);
      g.fillStyle = ink2;
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(String(k), cx + Math.cos(a) * (R - 36), cy + Math.sin(a) * (R - 36));
    }
    g.lineCap = "round";
    g.lineWidth = 9;
    g.strokeStyle = ink3;
    g.beginPath();
    g.arc(cx, cy, R, a0, a1);
    g.stroke();
    const f = clamp((s.rpm - 0) / 7000, 0, 1);
    const hot = s.rpm > 6000;
    g.strokeStyle = hot ? "#ff6b5b" : "rgb(70,230,210)";
    g.shadowColor = g.strokeStyle;
    g.shadowBlur = 18;
    g.beginPath();
    g.arc(cx, cy, R, a0, a0 + (a1 - a0) * f);
    g.stroke();
    g.shadowBlur = 0;
    // Speed and gear.
    const shift = clamp(1 - (ctx.t - s.shift) / 0.3, 0, 1);
    font(g, R * 0.62, 700);
    g.fillStyle = ink;
    g.fillText(String(Math.round(s.speed * 3.6)), cx, cy - R * 0.02);
    font(g, 14, 600);
    g.fillStyle = ink2;
    g.fillText("KM/H", cx, cy + R * 0.34);
    font(g, 30 + shift * 8, 700);
    g.fillStyle = shift > 0 ? "#7ff5e3" : ink;
    g.fillText(String(s.gear), cx, cy + R * 0.72);
    font(g, 10, 650);
    g.letterSpacing = "1.4px";
    g.fillStyle = ink2;
    g.fillText("GEAR", cx, cy + R * 0.72 + 24);
    g.letterSpacing = "0px";
    g.textAlign = "left";
    g.textBaseline = "alphabetic";
    // Pedals.
    const px = cx + R + 48;
    const ph = R * 1.4;
    for (const [k, v, label, color] of [
      [0, s.l2, "L2", "#ff8a7a"],
      [1, s.r2, "R2", "#7ff5e3"],
    ]) {
      const x = px + k * 40;
      if (x + 16 > w) break;
      g.fillStyle = ink3;
      g.beginPath();
      g.roundRect(x, cy - ph / 2, 14, ph, 7);
      g.fill();
      g.fillStyle = color;
      g.beginPath();
      g.roundRect(x, cy + ph / 2 - ph * v, 14, Math.max(0, ph * v), 7);
      g.fill();
      font(g, 11, 650);
      g.textAlign = "center";
      g.fillStyle = ink2;
      g.fillText(label, x + 7, cy + ph / 2 + 20);
      g.textAlign = "left";
    }
  },
  readout(ctx) {
    const s = ctx.s;
    return [
      ["Engine", `${Math.round(s.rpm / 50) * 50} rpm`],
      ["Brakes", s.abs ? "ABS" : s.l2 > 0.05 ? "On" : "Off"],
    ];
  },
};

// ---------------------------------------------------------------------------------------------

const heartbeat = {
  id: "heartbeat",
  kicker: "Tension",
  title: "Heartbeat",
  text: "A slow lub-dub in both hands. Squeeze L2 and feel it race; the trigger tightens as it does.",
  tint: "#46101f",
  light: [230, 50, 80],
  atmosphere: { mode: "calm", grid: 0.08 },
  hints: [
    ["l2", "Adrenaline"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = {
      voice: ctx.pad.haptics.play("heartbeat", [62]),
      bpm: 62,
      phase: 0,
      trace: new Float32Array(480),
      at: 0,
      beat: 0,
    };
    ctx.pad.setLightbar(230, 50, 80);
    ctx.pad.setTrigger("left", {
      mode: "slope",
      start: 0,
      end: 9,
      startStrength: 1,
      endStrength: 7,
    });
  },
  exit(ctx) {
    stop(ctx.s.voice, 0.2);
    ctx.stage.setAtmosphere({ beat: 0 });
  },
  update(ctx, i, dt) {
    const s = ctx.s;
    s.bpm += (62 + i.l2 * 110 - s.bpm) * Math.min(1, dt * 1.5);
    s.voice.setParam(0, s.bpm);
    const before = s.phase;
    s.phase = (s.phase + (s.bpm / 60) * dt) % 1;
    if (s.phase < before) {
      ctx.stage.ripple({ size: 2.2, life: 1.1, color: "#ff5c7f", strength: 0.6 });
    }
    const p = s.phase;
    const beat =
      Math.exp(-(((p - 0.02) / 0.025) ** 2)) -
      0.35 * Math.exp(-(((p - 0.08) / 0.02) ** 2)) +
      0.5 * Math.exp(-(((p - 0.2) / 0.03) ** 2));
    s.beat = beat;
    // Two samples per frame keeps the trace speed steady at 60 fps.
    for (let k = 0; k < 2; k++) {
      s.trace[s.at] = beat;
      s.at = (s.at + 1) % s.trace.length;
    }
    ctx.stage.setAtmosphere({ beat: Math.max(0, beat) * 0.8 });
    ctx.pad.setLightbar(200 + Math.round(55 * Math.max(0, beat)), Math.round(40 + 30 * beat), 72);
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const n = s.trace.length;
    const mid = h * 0.5;
    const amp = h * 0.3;
    g.lineWidth = 2.5;
    g.lineJoin = "round";
    g.strokeStyle = "rgb(255,95,125)";
    g.shadowColor = "#ff4f7d";
    g.shadowBlur = 16;
    g.beginPath();
    for (let k = 0; k < n; k++) {
      const v = s.trace[(s.at + k) % n];
      const x = (k / (n - 1)) * w;
      const y = mid - v * amp;
      if (k) g.lineTo(x, y);
      else g.moveTo(x, y);
    }
    g.stroke();
    g.shadowBlur = 0;
    // Leading dot.
    const lv = s.trace[(s.at + n - 1) % n];
    g.fillStyle = "#fff";
    g.shadowColor = "#ff4f7d";
    g.shadowBlur = 20;
    g.beginPath();
    g.arc(w - 2, mid - lv * amp, 5, 0, TAU);
    g.fill();
    g.shadowBlur = 0;
    // BPM.
    font(g, Math.min(120, h * 0.3), 700);
    g.fillStyle = ink;
    g.fillText(String(Math.round(s.bpm)), 0, h * 0.2);
    const bw = g.measureText(String(Math.round(s.bpm))).width;
    font(g, 18, 600);
    g.fillStyle = "#ff7a96";
    g.fillText("BPM", bw + 10, h * 0.2);
  },
  readout(ctx) {
    const b = ctx.s.bpm;
    return [["State", b > 140 ? "Panic" : b > 100 ? "Tense" : b > 75 ? "Alert" : "Calm"]];
  },
};

// ---------------------------------------------------------------------------------------------

const PRESETS = [
  ["Free", { mode: "off" }],
  ["Feedback", { mode: "feedback", start: 3, strength: 6 }],
  ["Weapon", { mode: "weapon", start: 4, end: 6, strength: 7 }],
  ["Bow", { mode: "bow", start: 1, end: 6, strength: 8, snap: 8 }],
  ["Slope", { mode: "slope", start: 0, end: 9, startStrength: 1, endStrength: 8 }],
  ["Vibration", { mode: "vibration", start: 2, amplitude: 6, frequency: 20 }],
  ["Galloping", { mode: "galloping", start: 0, end: 9, firstFoot: 2, secondFoot: 5, frequency: 3 }],
  [
    "Machine",
    { mode: "machine", start: 1, end: 9, amplitudeA: 2, amplitudeB: 7, frequency: 8, period: 4 },
  ],
  ["Detents", { mode: "multiFeedback", zones: [0, 6, 0, 6, 0, 6, 0, 6, 0, 6] }],
];

const triggers = {
  id: "triggers",
  kicker: "Adaptive triggers",
  title: "Trigger lab",
  text: "Each trigger has ten zones of travel and a motor that pushes back. Cycle through the effects and squeeze.",
  tint: "#2a2160",
  light: [150, 130, 255],
  atmosphere: { mode: "dust", grid: 0.25 },
  hints: [
    ["l1", "Left effect"],
    ["r1", "Right effect"],
    ["l2", "Squeeze"],
    ["r2", "Squeeze"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = { left: 1, right: 2, l2: 0, r2: 0 };
    ctx.pad.setTrigger("left", PRESETS[1][1]);
    ctx.pad.setTrigger("right", PRESETS[2][1]);
    ctx.pad.setLightbar(150, 130, 255);
  },
  update(ctx, i) {
    const s = ctx.s;
    s.l2 = i.l2;
    s.r2 = i.r2;
    for (const [btn, side] of [
      [Button.l1, "left"],
      [Button.r1, "right"],
    ]) {
      if (i.pressed & btn) {
        s[side] = (s[side] + 1) % PRESETS.length;
        ctx.pad.setTrigger(side, PRESETS[s[side]][1]);
        ctx.pad.haptics.play("uiTick").release();
      }
    }
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const col = Math.min(260, (w - 40) / 2);
    for (const [k, side, pos, label] of [
      [0, "left", s.l2, "L2"],
      [1, "right", s.r2, "R2"],
    ]) {
      const x = k * (col + 40);
      const effect = PRESETS[s[side]][1];
      font(g, 13, 650);
      g.fillStyle = "#b9adff";
      g.fillText(label, x, 18);
      font(g, 34, 700);
      g.fillStyle = ink;
      g.fillText(PRESETS[s[side]][0], x, 56);
      // Ten zones, stacked like the travel of the trigger: top is rest, bottom fully pulled.
      const top = 86;
      const zh = (h - top - 30) / 10;
      for (let z = 0; z < 10; z++) {
        const r = zoneResistance(effect, z);
        const y = top + z * zh;
        g.fillStyle = r > 0 ? `rgba(160,140,255,${0.15 + 0.75 * r})` : ink3;
        g.beginPath();
        g.roundRect(x, y + 2, col * (0.25 + 0.75 * r), zh - 4, 5);
        g.fill();
      }
      const py = top + travel(pos) * zh * 10;
      g.fillStyle = "#fff";
      g.shadowColor = "#b9adff";
      g.shadowBlur = 14;
      g.beginPath();
      g.roundRect(x - 6, py - 1.5, col + 12, 3, 1.5);
      g.fill();
      g.shadowBlur = 0;
      font(g, 13, 600);
      g.fillStyle = ink2;
      g.fillText(`${Math.round(travel(pos) * 100)}%`, x, h - 6);
    }
  },
  readout() {
    return [];
  },
};

// ---------------------------------------------------------------------------------------------

function hsv(h, sat, v) {
  const f = (n) => {
    const k = (n + h * 6) % 6;
    return v - v * sat * Math.max(0, Math.min(k, 4 - k, 1));
  };
  return [f(5), f(3), f(1)].map((c) => Math.round(c * 255));
}

const hex = (c) => `#${c.map((v) => v.toString(16).padStart(2, "0")).join("")}`;

const light = {
  id: "light",
  kicker: "Lightbar",
  title: "Light",
  text: "Slide a finger across the touchpad to paint the lightbar; up and down sets the brightness. The room takes the colour too.",
  tint: "#2e2e36",
  light: [255, 255, 255],
  atmosphere: { mode: "calm", grid: 0.14 },
  hints: [
    ["touchpad", "Colour"],
    ["cross", "Player lights"],
    ["square", "Mute light"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = { hue: 0.58, val: 1, player: 1, mute: 0, last: -1 };
    this.apply(ctx);
  },
  apply(ctx) {
    const s = ctx.s;
    const c = hsv(s.hue, 0.85, s.val);
    ctx.pad.setLightbar(...c);
    ctx.stage.setTint(hex(hsv(s.hue, 0.8, 0.28 * s.val + 0.04)));
  },
  exit(ctx) {
    ctx.pad.setMuteLed("off");
  },
  update(ctx, i) {
    const s = ctx.s;
    const t = i.touches.find((p) => p.active);
    if (t) {
      s.hue = clamp(t.x / 1920, 0, 1);
      s.val = clamp(1 - t.y / 1080, 0.08, 1);
      const step = Math.round(s.hue * 24);
      if (step !== s.last) {
        s.last = step;
        ctx.pad.haptics.tone({ freq: 220, attack: 0, hold: 0, decay: 0.012, gain: 0.35 }).release();
      }
      this.apply(ctx);
    }
    if (i.pressed & Button.cross) {
      s.player = (s.player % 4) + 1;
      ctx.pad.setPlayerLeds([0, 0b00100, 0b01010, 0b10101, 0b11011][s.player]);
      ctx.pad.haptics.play("uiTick").release();
    }
    if (i.pressed & Button.square) {
      s.mute = (s.mute + 1) % 3;
      ctx.pad.setMuteLed(["off", "on", "pulse"][s.mute]);
      ctx.pad.haptics.play("uiTick").release();
    }
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    // The touchpad as a canvas: hue across, brightness up and down.
    const pw = Math.min(w, h * 1.9);
    const ph = pw / 1.78;
    const y0 = (h - ph) / 2;
    const r = 22;
    g.save();
    g.beginPath();
    g.roundRect(0, y0, pw, ph, r);
    g.clip();
    const hueGrad = g.createLinearGradient(0, 0, pw, 0);
    for (let k = 0; k <= 12; k++) hueGrad.addColorStop(k / 12, rgb(hsv(k / 12, 0.85, 1)));
    g.fillStyle = hueGrad;
    g.fillRect(0, y0, pw, ph);
    const dark = g.createLinearGradient(0, y0, 0, y0 + ph);
    dark.addColorStop(0, "rgba(0,0,0,0)");
    dark.addColorStop(1, "rgba(0,0,0,0.92)");
    g.fillStyle = dark;
    g.fillRect(0, y0, pw, ph);
    g.restore();
    g.strokeStyle = "rgba(255,255,255,0.18)";
    g.lineWidth = 1;
    g.beginPath();
    g.roundRect(0.5, y0 + 0.5, pw - 1, ph - 1, r);
    g.stroke();
    // The finger.
    const fx = s.hue * pw;
    const fy = y0 + (1 - s.val) * ph;
    g.fillStyle = rgb(hsv(s.hue, 0.85, s.val));
    g.strokeStyle = "#fff";
    g.lineWidth = 3;
    g.shadowColor = "rgba(0,0,0,0.5)";
    g.shadowBlur = 12;
    g.beginPath();
    g.arc(fx, fy, 14, 0, TAU);
    g.fill();
    g.stroke();
    g.shadowBlur = 0;
  },
  readout(ctx) {
    return [
      ["Colour", hex(hsv(ctx.s.hue, 0.85, ctx.s.val)).toUpperCase()],
      ["Player", String(ctx.s.player)],
      ["Mute light", ["Off", "On", "Pulse"][ctx.s.mute]],
    ];
  },
};

// ---------------------------------------------------------------------------------------------

const motion = {
  id: "motion",
  kicker: "Gyroscope",
  title: "Motion",
  text: "The controller on screen is yours: tilt it, turn it, and every fifteen degrees of turn clicks like a dial.",
  tint: "#0b3a58",
  light: [90, 200, 255],
  layout: "motion",
  atmosphere: { mode: "dust", grid: 0.6 },
  hints: [
    ["cross", "Recenter"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = { pitch: 0, roll: 0, yaw: 0, detent: 0 };
    ctx.pad.setLightbar(90, 200, 255);
    ctx.fusion.headingRate = 0.01;
  },
  exit(ctx) {
    ctx.fusion.headingRate = 0.12;
  },
  update(ctx, i) {
    const s = ctx.s;
    const a = ctx.preview
      ? { pitch: 0, roll: 0, yaw: 0 }
      : ctx.fusion.ready
        ? ctx.fusion.angles()
        : { pitch: 0, roll: 0, yaw: 0 };
    s.pitch = a.pitch;
    s.roll = a.roll;
    s.yaw = a.yaw;
    if (i.pressed & Button.cross) {
      ctx.fusion.recenter();
      ctx.pad.haptics.play("uiConfirm").release();
    }
    const d = Math.round(s.yaw / ((15 * Math.PI) / 180));
    if (d !== s.detent) {
      s.detent = d;
      ctx.pad.haptics
        .tone({ freq: 160, attack: 0, hold: 0, decay: 0.02, gain: 0.6, pan: clamp(-s.roll, -1, 1) })
        .release();
    }
    const hue = (((((s.yaw / TAU) % 1) + 1) % 1) + 0.55) % 1;
    ctx.pad.setLightbar(...hsv(hue, 0.6, 1));
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    if (ctx.preview) {
      font(g, 17, 500);
      g.fillStyle = ink2;
      g.fillText("Motion needs a real controller. Drag the model to turn it.", 0, 24);
      return;
    }
    // Attitude indicator: the horizon tilts with roll and slides with pitch.
    const R = Math.min(w * 0.3, h * 0.36);
    const cx = R + 8;
    const cy = h * 0.44;
    g.save();
    g.beginPath();
    g.arc(cx, cy, R, 0, TAU);
    g.clip();
    g.translate(cx, cy);
    g.rotate(-s.roll);
    const off = clamp(s.pitch / (Math.PI / 2), -1, 1) * R;
    g.fillStyle = "rgba(90,170,255,0.32)";
    g.fillRect(-R * 2, -R * 2 + off, R * 4, R * 2);
    g.fillStyle = "rgba(255,255,255,0.05)";
    g.fillRect(-R * 2, off, R * 4, R * 2);
    g.strokeStyle = "#fff";
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(-R * 2, off);
    g.lineTo(R * 2, off);
    g.stroke();
    for (const deg of [-20, -10, 10, 20]) {
      const y = off - (deg / 90) * R;
      g.strokeStyle = ink2;
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(-R * 0.18, y);
      g.lineTo(R * 0.18, y);
      g.stroke();
    }
    g.restore();
    g.strokeStyle = "rgba(255,255,255,0.25)";
    g.lineWidth = 1.5;
    g.beginPath();
    g.arc(cx, cy, R, 0, TAU);
    g.stroke();
    // Fixed aircraft symbol.
    g.strokeStyle = "#ffd36b";
    g.lineWidth = 3;
    g.lineCap = "round";
    g.beginPath();
    g.moveTo(cx - R * 0.45, cy);
    g.lineTo(cx - R * 0.15, cy);
    g.lineTo(cx, cy + R * 0.1);
    g.lineTo(cx + R * 0.15, cy);
    g.lineTo(cx + R * 0.45, cy);
    g.stroke();
    // Heading tape with a detent every 15 degrees.
    const ty = cy + R + 44;
    const tw = Math.min(w - 8, R * 2.6);
    const deg = (s.yaw * 180) / Math.PI;
    g.save();
    g.beginPath();
    g.rect(0, ty - 30, tw, 60);
    g.clip();
    for (let d = Math.floor(deg / 5) * 5 - 60; d <= deg + 60; d += 5) {
      const x = tw / 2 + (d - deg) * (tw / 120);
      const major = d % 15 === 0;
      g.strokeStyle = major ? ink : ink3;
      g.lineWidth = major ? 2 : 1;
      g.beginPath();
      g.moveTo(x, ty - (major ? 12 : 6));
      g.lineTo(x, ty + (major ? 12 : 6));
      g.stroke();
      if (d % 45 === 0) {
        font(g, 12, 600);
        g.fillStyle = ink2;
        g.textAlign = "center";
        g.fillText(`${-d}°`, x, ty + 28);
      }
    }
    g.restore();
    g.textAlign = "left";
    g.fillStyle = "#ffd36b";
    g.beginPath();
    g.moveTo(tw / 2 - 6, ty - 20);
    g.lineTo(tw / 2 + 6, ty - 20);
    g.lineTo(tw / 2, ty - 12);
    g.fill();
  },
  readout(ctx) {
    const deg = (r) => `${Math.round((r * 180) / Math.PI)}°`;
    return [
      ["Pitch", deg(ctx.s.pitch)],
      ["Roll", deg(ctx.s.roll)],
      ["Turn", deg(-ctx.s.yaw)],
    ];
  },
};

// ---------------------------------------------------------------------------------------------

const WAVES = ["Sine", "Square", "Triangle", "Saw"];

const tones = {
  id: "tones",
  kicker: "Haptic design",
  title: "Tone lab",
  text: "The grips are tiny speakers you feel. Sweep the right stick from 20 to 400 Hz and squeeze R2 to play; the trigger hums along. Around 60 Hz is where they sing.",
  tint: "#16246a",
  light: [90, 150, 255],
  atmosphere: { mode: "calm", grid: 0.22 },
  hints: [
    ["rstick", "Frequency"],
    ["r2", "Play"],
    ["triangle", "Wave"],
    ["lstick", "Balance"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    const voice = ctx.pad.haptics.play("oscillator", [0, 60]);
    voice.setParam(1, 0.0001);
    ctx.s = { voice, wave: 0, freq: 60, level: 0, pan: 0, hum: 0 };
    ctx.pad.setLightbar(90, 150, 255);
    this.hum(ctx);
  },
  hum(ctx) {
    const f = clamp(Math.round(ctx.s.freq), 1, 255);
    ctx.s.hum = f;
    ctx.pad.setTrigger("right", { mode: "vibration", start: 1, amplitude: 4, frequency: f });
  },
  exit(ctx) {
    stop(ctx.s.voice, 0.05);
  },
  update(ctx, i, dt) {
    const s = ctx.s;
    if (Math.abs(i.rx) > 0.08) s.freq = clamp(s.freq * Math.exp(i.rx * dt * 1.6), 20, 400);
    s.level = i.r2;
    s.pan = Math.abs(i.lx) > 0.15 ? i.lx : 0;
    s.voice.setParam(0, s.freq);
    s.voice.setParam(1, Math.max(0.0001, s.level));
    s.voice.setPan(s.pan);
    // Retune the trigger when the tone moves by more than a few percent.
    if (Math.abs(Math.min(255, s.freq) - s.hum) / s.hum > 0.04) this.hum(ctx);
    if (i.pressed & Button.triangle) {
      s.wave = (s.wave + 1) % WAVES.length;
      stop(s.voice, 0.02);
      s.voice = ctx.pad.haptics.play("oscillator", [s.wave, s.freq]);
      s.voice.setParam(1, Math.max(0.0001, s.level));
    }
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const shape = [
      (p) => Math.sin(p * TAU),
      (p) => (p < 0.5 ? 1 : -1),
      (p) => 1 - 4 * Math.abs(p - 0.5),
      (p) => 2 * p - 1,
    ][s.wave];
    // Oscilloscope.
    const cycles = s.freq / 25;
    const mid = h * 0.38;
    const amp = h * 0.22 * Math.max(0.12, s.level);
    const playing = s.level > 0.02;
    g.strokeStyle = playing ? "rgb(140,180,255)" : "rgba(140,180,255,0.35)";
    g.shadowColor = "#6f9dff";
    g.shadowBlur = playing ? 16 : 0;
    g.lineWidth = 2.5;
    g.beginPath();
    const phase = (ctx.t * 0.6) % 1;
    for (let x = 0; x <= w; x += 2) {
      const p = ((((x / w) * cycles + phase) % 1) + 1) % 1;
      const y = mid - shape(p) * amp * (1 - s.pan * (x / w - 0.5));
      if (x) g.lineTo(x, y);
      else g.moveTo(x, y);
    }
    g.stroke();
    g.shadowBlur = 0;
    // Frequency scale, logarithmic, with the sweet spot marked.
    const sy = h * 0.82;
    const fx = (f) => (Math.log(f / 20) / Math.log(400 / 20)) * w;
    g.fillStyle = "rgba(111,157,255,0.18)";
    g.beginPath();
    g.roundRect(fx(45), sy - 10, fx(85) - fx(45), 20, 10);
    g.fill();
    g.strokeStyle = ink3;
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(0, sy);
    g.lineTo(w, sy);
    g.stroke();
    for (const f of [20, 50, 100, 200, 400]) {
      g.strokeStyle = ink2;
      g.beginPath();
      g.moveTo(fx(f), sy - 5);
      g.lineTo(fx(f), sy + 5);
      g.stroke();
      font(g, 11, 600);
      g.fillStyle = ink2;
      g.textAlign = f === 400 ? "right" : f === 20 ? "left" : "center";
      g.fillText(`${f}`, fx(f), sy + 24);
    }
    g.textAlign = "left";
    g.fillStyle = "#fff";
    g.shadowColor = "#6f9dff";
    g.shadowBlur = 14;
    g.beginPath();
    g.arc(fx(s.freq), sy, 7, 0, TAU);
    g.fill();
    g.shadowBlur = 0;
  },
  readout(ctx) {
    const s = ctx.s;
    return [
      ["Frequency", `${Math.round(s.freq)} Hz`],
      ["Wave", WAVES[s.wave]],
      ["Level", `${Math.round(s.level * 100)}%`],
    ];
  },
};

// ---------------------------------------------------------------------------------------------

const measure = {
  id: "measure",
  kicker: "Diagnostics",
  title: "Measure",
  text: "Put the controller down on a table. Its own accelerometer then measures the actuators: how strongly they move and how quickly they respond.",
  tint: "#1f262e",
  light: [255, 255, 255],
  atmosphere: { mode: "calm", grid: 0.3 },
  hints: [
    ["cross", "Start"],
    ["circle", "Back"],
  ],
  enter(ctx) {
    ctx.s = { lines: [["Ready", "Press Cross"]], running: false, phase: "idle" };
  },
  update(ctx, i) {
    if (i.pressed & Button.cross && !ctx.s.running) ctx.run(ctx.s);
  },
  draw(g, w, h, ctx) {
    const s = ctx.s;
    const steps = [
      ["rest", "Stillness", "The sensor's own noise floor"],
      ["hd", "Strength", "A 60 Hz tone through both grips"],
      ["latency", "Latency", "Five pulses, timed to the first movement"],
    ];
    const order = ["idle", "rest", "hd", "latency", "done"];
    const at = order.indexOf(s.phase);
    steps.forEach(([, title, sub], k) => {
      const y = 30 + k * 76;
      const done = at > k + 1;
      const now = at === k + 1;
      g.strokeStyle = done ? "#7ff5c4" : now ? "#fff" : ink3;
      g.lineWidth = 2;
      g.beginPath();
      g.arc(14, y, 12, 0, TAU);
      g.stroke();
      if (done) {
        g.beginPath();
        g.moveTo(8, y);
        g.lineTo(12.5, y + 4.5);
        g.lineTo(20, y - 4);
        g.stroke();
      } else if (now) {
        g.beginPath();
        g.arc(14, y, 12, -Math.PI / 2, -Math.PI / 2 + ((ctx.t * 3) % 1) * TAU);
        g.strokeStyle = "#fff";
        g.lineWidth = 3;
        g.stroke();
      }
      font(g, 20, 650);
      g.fillStyle = now || done ? ink : ink2;
      g.fillText(title, 42, y + 2);
      font(g, 14, 450);
      g.fillStyle = ink2;
      g.fillText(sub, 42, y + 24);
    });
    if (s.result) {
      font(g, 46, 700);
      g.fillStyle = s.result.ok ? "#7ff5c4" : "#ff8a7a";
      g.fillText(s.result.ok ? "Working" : "No clear vibration", 0, 30 + 3 * 76 + 30);
    } else if (s.phase === "idle") {
      font(g, 17, 500);
      g.fillStyle = ink2;
      g.fillText("Set the controller down, then press Cross.", 0, 30 + 3 * 76 + 10);
    }
  },
  readout(ctx) {
    return ctx.s.result ? ctx.s.lines.slice(0, 3) : [];
  },
};

export const EXPERIENCES = [
  footsteps,
  rain,
  firearms,
  explosions,
  vehicle,
  heartbeat,
  triggers,
  light,
  motion,
  tones,
  measure,
];
