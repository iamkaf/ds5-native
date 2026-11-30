// The digital twin: the controller model mirrors the real one, part by part.
//
// Model space (the GLB's own, before the stage scales it): X right, Y toward the top edge (the
// lightbar), Z out of the face. Every moving part below is found by its node name in
// assets/dualsense.glb (as GLTFLoader names them: spaces become _, dots go); parts that the artist merged (both sticks, the four shoulder buttons,
// Create and Options) are split by position.

import * as THREE from "three";
import { Button } from "./lib/index.js";

// Accent per face button, the colours PlayStation uses for the symbols.
const GLOW = {
  cross: "#6f9dff",
  circle: "#ff5f7a",
  square: "#f27fd6",
  triangle: "#43e0b5",
};
const WHITE_GLOW = "#cfe0ff";
// Luminance of anything lit (pressed buttons, LEDs). Meshes marked userData.glow bloom.
const GLOW_LEVEL = 3;

/**
 * Emissive intensity that gives `color` a luminance of `level`. Bloom picks pixels by luminance,
 * so a saturated blue needs far more intensity than white to glow the same.
 */
export function glow(color, level = GLOW_LEVEL) {
  const c = color.isColor ? color : new THREE.Color(color);
  const lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
  return level / Math.max(0.03, lum);
}

const NODES = {
  triangle: ["defaultMaterial107_30"],
  square: ["defaultMaterial108_31"],
  cross: ["defaultMaterial109_32"],
  circle: ["defaultMaterial110_33"],
  up: ["defaultMaterial111_34", "defaultMaterial112_35", "defaultMaterial113_36"],
  right: ["defaultMaterial114_37", "defaultMaterial115_38", "defaultMaterial116_39"],
  down: ["defaultMaterial117_40", "defaultMaterial118_41", "defaultMaterial119_42"],
  left: [
    "defaultMaterial120_43",
    "defaultMaterial121_44",
    "defaultMaterial122_45",
    "defaultMaterial123_46",
  ],
  ps: ["logo_27", "defaultMaterial018_19"],
  mute: ["defaultMaterial021_21"],
  touchpad: ["defaultMaterial019_20"],
};

/** Where callouts point, in model space. */
export const ANCHORS = {
  cross: [0.625, 0.13, 0.33],
  circle: [0.77, 0.275, 0.33],
  square: [0.475, 0.275, 0.33],
  triangle: [0.625, 0.425, 0.33],
  dpad: [-0.62, 0.28, 0.33],
  dpadV: [-0.62, 0.36, 0.33],
  dpadH: [-0.7, 0.28, 0.33],
  lstick: [-0.32, 0.0, 0.42],
  rstick: [0.32, 0.0, 0.42],
  l1: [-0.62, 0.62, 0.14],
  r1: [0.62, 0.62, 0.14],
  l2: [-0.61, 0.56, -0.18],
  r2: [0.61, 0.56, -0.18],
  touchpad: [0, 0.42, 0.32],
  create: [-0.47, 0.5, 0.31],
  options: [0.47, 0.5, 0.31],
  ps: [0, 0.02, 0.28],
  mute: [0, -0.105, 0.23],
  lightbar: [0, 0.2, 0.3],
  grips: [0, -0.4, 0.2],
  gripL: [-0.68, -0.28, 0.3],
  gripR: [0.68, -0.28, 0.3],
};

function glowSprite(color) {
  const c = document.createElement("canvas");
  c.width = c.height = 128;
  const g = c.getContext("2d");
  const grad = g.createRadialGradient(64, 64, 0, 64, 64, 64);
  grad.addColorStop(0, "rgba(255,255,255,1)");
  grad.addColorStop(0.25, "rgba(255,255,255,0.45)");
  grad.addColorStop(1, "rgba(255,255,255,0)");
  g.fillStyle = grad;
  g.fillRect(0, 0, 128, 128);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  const mat = new THREE.SpriteMaterial({
    map: tex,
    color: new THREE.Color(color),
    blending: THREE.AdditiveBlending,
    transparent: true,
    depthWrite: false,
    opacity: 0,
  });
  return new THREE.Sprite(mat);
}

/**
 * Flattens the GLB into one group in model space: every mesh gets its full transform baked into
 * its geometry, so moving a part is a plain translation or rotation in model units. Returns the
 * group and the meshes under each named node.
 */
function bake(scene) {
  scene.updateMatrixWorld(true);
  const body = scene.getObjectByName("Playstation_5_Dualsense_29");
  const unit = 1 / (body ? body.matrixWorld.getMaxScaleOnAxis() : 1);
  const root = new THREE.Group();
  const meshes = new Map();
  const toModel = new THREE.Matrix4().makeScale(unit, unit, unit);
  scene.traverse((o) => {
    if (!o.isMesh) return;
    const geo = o.geometry.clone();
    geo.applyMatrix4(toModel.clone().multiply(o.matrixWorld));
    const m = new THREE.Mesh(geo, o.material);
    m.name = o.name;
    meshes.set(o, m);
  });
  const byNode = new Map();
  scene.traverse((o) => {
    const list = [];
    o.traverse((c) => meshes.has(c) && list.push(meshes.get(c)));
    if (o.name) byNode.set(o.name, list);
  });
  for (const m of meshes.values()) root.add(m);
  return { root, byNode };
}

/** Splits a mesh's triangles into new meshes by a predicate on each triangle's centroid. */
function split(mesh, groups) {
  const geo = mesh.geometry;
  const pos = geo.attributes.position;
  const index = geo.index ? geo.index.array : Array.from({ length: pos.count }, (_, i) => i);
  const out = groups.map(() => []);
  const c = new THREE.Vector3();
  const v = new THREE.Vector3();
  for (let t = 0; t < index.length; t += 3) {
    c.set(0, 0, 0);
    for (let k = 0; k < 3; k++) c.add(v.fromBufferAttribute(pos, index[t + k]));
    c.multiplyScalar(1 / 3);
    const g = groups.findIndex((test) => test(c));
    if (g >= 0) out[g].push(index[t], index[t + 1], index[t + 2]);
  }
  mesh.visible = false;
  return out.map((idx) => {
    const part = geo.clone();
    part.setIndex(idx);
    part.computeBoundingBox();
    const m = new THREE.Mesh(part, mesh.material.clone());
    mesh.parent.add(m);
    return m;
  });
}

/** Puts `mesh` under a pivot at `at` (model space) so it can rotate about that point. */
function pivot(mesh, at) {
  const p = new THREE.Group();
  p.position.set(...at);
  mesh.parent.add(p);
  p.add(mesh);
  mesh.position.set(-at[0], -at[1], -at[2]);
  return p;
}

function ownMaterials(object) {
  const mats = [];
  object.traverse((o) => {
    if (!o.isMesh) return;
    o.material = o.material.clone();
    mats.push(o.material);
  });
  return mats;
}

const approach = (cur, target, rate, dt) => cur + (target - cur) * (1 - Math.exp(-rate * dt));

export class Twin {
  /** @param {THREE.Object3D} scene the loaded GLB scene */
  constructor(scene) {
    const { root, byNode } = bake(scene);
    const model = root;
    this.model = model;
    const mesh = (name) => byNode.get(name)?.[0] ?? null;

    // Buttons that press straight in.
    this.buttons = {};
    for (const [name, nodes] of Object.entries(NODES)) {
      const group = new THREE.Group();
      const objects = nodes.flatMap((n) => byNode.get(n) ?? []);
      if (!objects.length) continue;
      model.add(group);
      for (const o of objects) group.add(o);
      const mats = name === "touchpad" ? [] : ownMaterials(group);
      this.buttons[name] = { group, mats, press: 0, glow: 0, color: GLOW[name] ?? WHITE_GLOW };
    }

    // Sticks: one mesh for both caps; split left and right, pivot well below the surface.
    const caps = mesh("controlar_5");
    if (caps) {
      const [l, r] = split(caps, [(c) => c.x < 0, (c) => c.x >= 0]);
      this.sticks = [pivot(l, [-0.32, 0, 0.12]), pivot(r, [0.32, 0, 0.12])];
      this.stickMats = [l.material, r.material];
    }

    // Shoulders: L1/R1 sit on the face side (z > 0), L2/R2 behind them.
    const shoulders = mesh("front_switch_26");
    if (shoulders) {
      const [l1, r1, l2, r2] = split(shoulders, [
        (c) => c.x < 0 && c.z > 0,
        (c) => c.x >= 0 && c.z > 0,
        (c) => c.x < 0 && c.z <= 0,
        (c) => c.x >= 0 && c.z <= 0,
      ]);
      this.bumpers = [l1, r1];
      // Triggers hinge near their top edge; pulling swings the tip up into the body (negative X turn).
      this.triggers = [pivot(l2, [-0.61, 0.63, -0.02]), pivot(r2, [0.61, 0.63, -0.02])];
      this.triggerMats = [l2.material, r2.material];
      for (const m of [...this.triggerMats, l1.material, r1.material]) {
        m.emissive = new THREE.Color(0, 0, 0);
      }
    }

    const createOptions = mesh("defaultMaterial022_22");
    if (createOptions) {
      const [create, options] = split(createOptions, [(c) => c.x < 0, (c) => c.x >= 0]);
      this.small = { create, options };
    }

    for (const b of Object.values(this.buttons)) {
      for (const m of b.mats) m.emissive = new THREE.Color(0, 0, 0);
    }
    if (this.small) {
      for (const m of [this.small.create.material, this.small.options.material]) {
        m.emissive = new THREE.Color(0, 0, 0);
      }
    }

    // Touch points glow on the touchpad surface.
    this.touchpadMesh = mesh("defaultMaterial019_20");
    this.fingers = [glowSprite("#bcd4ff"), glowSprite("#bcd4ff")];
    for (const f of this.fingers) {
      f.scale.setScalar(0.16);
      f.renderOrder = 10;
      model.add(f);
    }

    // Lights around the touchpad. The model's frame wraps the pad on three sides, but on the
    // controller only the two side slits are the lightbar; the strip below the pad is the player
    // indicator, five lights in a row.
    const frame = (byNode.get("defaultMaterial019_20") ?? []).find(
      (m) => m.material.name === "Material.008",
    );
    this.lightbar = [];
    if (frame) {
      const [sides, bottom] = split(frame, [(c) => Math.abs(c.x) > 0.3 || c.y > 0.26, () => true]);
      sides.material.name = "lightbar";
      sides.material.color.set("#0b0c0f");
      bottom.material.name = "touchpad-trim";
      bottom.material.emissive?.set(0x000000);
      bottom.material.color.set("#1d1f24");
      this.lightbar.push(sides);
    }
    const bar = (byNode.get("defaultMaterial019_20") ?? []).find(
      (m) => m.material.name === "Material.010",
    );
    if (bar) {
      bar.material = bar.material.clone();
      bar.material.name = "player-bar";
      bar.material.emissive?.set(0x000000);
      bar.material.color.set("#1b1d22");
    }
    this.playerLeds = [];
    const ledGeo = new THREE.CapsuleGeometry(0.006, 0.026, 4, 8);
    ledGeo.rotateZ(Math.PI / 2);
    for (let k = 0; k < 5; k++) {
      const m = new THREE.MeshStandardMaterial({
        color: "#1b1d22",
        emissive: new THREE.Color("#f2f0ff"),
        emissiveIntensity: 0,
        roughness: 0.4,
      });
      const led = new THREE.Mesh(ledGeo, m);
      led.position.set((k - 2) * 0.05, 0.2, 0.297);
      model.add(led);
      this.playerLeds.push(led);
    }

    // Materials the scan gets wrong. The eight face buttons are clear plastic, close to glass; the
    // stick caps are a soft, grippy rubber rather than gloss.
    for (const name of ["cross", "circle", "square", "triangle", "up", "down", "left", "right"]) {
      const b = this.buttons[name];
      if (!b) continue;
      b.group.traverse((o) => {
        if (o.isMesh && o.material.name === "Material.002") {
          // A thin glossy shell over the printed symbols. Not physical transmission: three.js
          // leaves transparent layers (the symbols) out of what transmission can see through.
          o.material = new THREE.MeshPhysicalMaterial({
            name: "clear-cap",
            color: "#ffffff",
            metalness: 0,
            roughness: 0.04,
            transparent: true,
            opacity: 0.22,
            depthWrite: false,
            clearcoat: 1,
            clearcoatRoughness: 0.03,
            envMapIntensity: 1.5,
            emissive: new THREE.Color(0, 0, 0),
          });
          o.renderOrder = 5;
        }
      });
      b.mats = [];
      b.group.traverse((o) => o.isMesh && b.mats.push(o.material));
    }
    for (const m of this.stickMats ?? []) {
      m.color.set("#1c1e23");
      m.metalness = 0;
      m.roughness = 0.92;
      m.envMapIntensity = 0.25;
      if (m.normalMap) m.normalScale.setScalar(0.4);
    }

    // Everything that can light up takes part in the stage's bloom pass.
    const lit = [
      ...Object.values(this.buttons).map((b) => b.group),
      ...(this.sticks ?? []),
      ...(this.triggers ?? []),
      ...(this.bumpers ?? []),
      ...(this.small ? [this.small.create, this.small.options] : []),
      ...this.playerLeds,
    ];
    for (const g of lit) g.traverse((o) => o.isMesh && (o.userData.glow = true));

    // Haptic actuators: a glow on the surface of each grip, driven by the signal. Found by casting
    // down onto the body so it sits on the plastic, and depth-tested so the body clips it.
    const body = ["back_body_0", "body_2", "body001_3"].flatMap((n) => byNode.get(n) ?? []);
    const cast = new THREE.Raycaster();
    this.actuators = [glowSprite("#9fc0ff"), glowSprite("#9fc0ff")];
    this.actuators.forEach((sp, k) => {
      const [x, y] = k ? ANCHORS.gripR : ANCHORS.gripL;
      cast.set(new THREE.Vector3(x, y, 2), new THREE.Vector3(0, 0, -1));
      const hit = cast.intersectObjects(body, false)[0];
      sp.position.set(x, y, (hit ? hit.point.z : 0.25) + 0.015);
      sp.scale.setScalar(0.3);
      sp.renderOrder = 11;
      model.add(sp);
    });

    this.raycaster = new THREE.Raycaster();
    this.state = {
      sticks: [0, 0, 0, 0],
      triggers: [0, 0],
      haptics: [0, 0],
      resist: [0, 0],
      mute: 0,
    };
  }

  /** The point on the touchpad under normalised touch coordinates (0..1), in model space. */
  #touchPoint(u, v, out) {
    const x = -0.38 + u * 0.76;
    const y = 0.6 - v * 0.38;
    out.set(x, y, 0.31);
    if (this.touchpadMesh) {
      // Raycasting works in world space; the stage scales and turns the model.
      const from = this.model.localToWorld(new THREE.Vector3(x, y, 0.6));
      const to = this.model.localToWorld(new THREE.Vector3(x, y, 0));
      this.raycaster.set(from, to.sub(from).normalize());
      const hit = this.raycaster.intersectObject(this.touchpadMesh, false)[0];
      if (hit) out.z = this.model.worldToLocal(hit.point.clone()).z;
    }
    return out;
  }

  /**
   * Mirrors one frame of controller state.
   * @param {object} s { buttons, lx, ly, rx, ry, l2, r2, touches, haptics: [l, r],
   *   resist: [l, r] (0..1 trigger push-back at the current travel), playerLeds, mute }
   */
  update(s, dt) {
    const st = this.state;
    const pressed = (bit) => (s.buttons & bit ? 1 : 0);
    const bits = {
      cross: Button.cross,
      circle: Button.circle,
      square: Button.square,
      triangle: Button.triangle,
      up: Button.up,
      down: Button.down,
      left: Button.left,
      right: Button.right,
      ps: Button.ps,
      mute: Button.mute,
      touchpad: Button.touchpad,
    };
    for (const [name, b] of Object.entries(this.buttons)) {
      const on = pressed(bits[name]);
      b.press = approach(b.press, on, 40, dt);
      b.glow = on ? 1 : approach(b.glow, 0, 16, dt);
      b.group.position.z = -0.012 * b.press;
      const color = new THREE.Color(b.color);
      for (const m of b.mats) {
        m.emissive.copy(color);
        m.emissiveIntensity = b.glow * glow(color);
      }
    }

    if (this.small) {
      for (const [name, bit] of [
        ["create", Button.create],
        ["options", Button.options],
      ]) {
        const part = this.small[name];
        const on = pressed(bit);
        part.position.z = approach(part.position.z, -0.008 * on, 40, dt);
        part.material.emissive.set(WHITE_GLOW);
        const level = glow(WHITE_GLOW);
        part.material.emissiveIntensity = approach(
          part.material.emissiveIntensity,
          on * level,
          on ? 60 : 16,
          dt,
        );
      }
    }

    if (this.sticks) {
      const max = 0.36;
      const target = [s.lx, s.ly, s.rx, s.ry];
      for (let k = 0; k < 4; k++) st.sticks[k] = approach(st.sticks[k], target[k], 45, dt);
      const press = [pressed(Button.l3), pressed(Button.r3)];
      this.sticks.forEach((p, k) => {
        p.rotation.set(st.sticks[k * 2 + 1] * max, st.sticks[k * 2] * max, 0);
        p.position.z = 0.12 - 0.014 * press[k];
        this.stickMats[k].emissive ??= new THREE.Color();
        this.stickMats[k].emissive.set(WHITE_GLOW);
        this.stickMats[k].emissiveIntensity = press[k] * glow(WHITE_GLOW) * 0.6;
      });
    }

    if (this.triggers) {
      const travel = 0.42;
      [s.l2, s.r2].forEach((v, k) => {
        st.triggers[k] = approach(st.triggers[k], v, 45, dt);
        this.triggers[k].rotation.x = -st.triggers[k] * travel;
        st.resist[k] = approach(st.resist[k], s.resist?.[k] ?? 0, 18, dt);
        const m = this.triggerMats[k];
        m.emissive.set("#8f7dff");
        m.emissiveIntensity = st.resist[k] * glow(m.emissive, 5.5);
      });
      [Button.l1, Button.r1].forEach((bit, k) => {
        const m = this.bumpers[k];
        const on = pressed(bit);
        m.position.z = approach(m.position.z, -0.01 * on, 40, dt);
        m.material.emissive.set(WHITE_GLOW);
        const level = glow(WHITE_GLOW);
        m.material.emissiveIntensity = approach(
          m.material.emissiveIntensity,
          on * level,
          on ? 60 : 16,
          dt,
        );
      });
    }

    // Fingers on the touchpad.
    const touches = s.touches ?? [];
    this.fingers.forEach((f, k) => {
      const t = touches[k];
      const on = t?.active ? 1 : 0;
      if (on) this.#touchPoint(t.x / 1920, t.y / 1080, f.position).z += 0.012;
      f.material.opacity = approach(f.material.opacity, on * 0.95, on ? 30 : 8, dt);
    });

    // Player lights and the mute light.
    const mask = s.playerLeds ?? 0;
    this.playerLeds.forEach((led, k) => {
      led.material.emissiveIntensity = approach(
        led.material.emissiveIntensity,
        mask & (1 << k) ? GLOW_LEVEL : 0,
        12,
        dt,
      );
    });
    const mute = this.buttons.mute;
    if (mute) {
      const pulse = s.mute === "pulse" ? 0.5 + 0.5 * Math.sin(performance.now() / 260) : 1;
      const on = s.mute === "on" || s.mute === "pulse" ? pulse : 0;
      for (const m of mute.mats) {
        m.emissive.set("#ff8a3d");
        m.emissiveIntensity = Math.max(mute.glow, on) * glow(m.emissive);
      }
    }

    // Haptics: the actuators glow with the signal.
    const [hl, hr] = s.haptics ?? [0, 0];
    st.haptics[0] = Math.max(hl, approach(st.haptics[0], 0, 9, dt));
    st.haptics[1] = Math.max(hr, approach(st.haptics[1], 0, 9, dt));
    this.actuators.forEach((a, k) => {
      const e = st.haptics[k];
      a.material.opacity = Math.min(1, e * 1.2);
      a.scale.setScalar(0.26 + e * 0.22);
    });
  }

  setLightbarColor(color) {
    this.actuators.forEach((a) =>
      a.material.color.copy(color).lerp(new THREE.Color("#ffffff"), 0.4),
    );
  }
}

// ---------------------------------------------------------------------------------------------
// Orientation from the motion sensors.
//
// The DualSense IMU uses X right, Y out of the face and Z toward the player. We convert every
// sample into model space (X right, Y top, Z face) and fuse there with a Mahony filter: the gyro
// turns the estimate, gravity from the accelerometer corrects tilt. World space is X right, Y away
// from the player and Z up. Heading has no absolute reference, so it eases back to straight ahead.

const DEG = Math.PI / 180;

export class Fusion {
  constructor() {
    this.q = new THREE.Quaternion();
    this.bias = new THREE.Vector3();
    this.ready = false;
    this.still = 0;
    this.headingRate = 0.12; // how fast heading returns to centre, per second
  }

  /** Converts an IMU vector to model space. */
  static toModel([x, y, z], out) {
    return out.set(x, -z, y);
  }

  /**
   * @param {number[]} gyro deg/s
   * @param {number[]} accel g
   * @param {number} dt seconds
   */
  update(gyro, accel, dt) {
    if (!(dt > 0) || dt > 0.1) return;
    const a = Fusion.toModel(accel, new THREE.Vector3());
    const w = Fusion.toModel(gyro, new THREE.Vector3()).multiplyScalar(DEG);
    const g = a.length();
    if (g < 0.2) return;

    if (!this.ready) {
      this.#fromGravity(a);
      this.ready = true;
      return;
    }

    // Learn the gyro's resting offset whenever the controller is still.
    const moving = w.clone().sub(this.bias).length();
    const calm = moving < 3 * DEG && Math.abs(g - 1) < 0.04;
    this.still = calm ? this.still + dt : 0;
    if (this.still > 0.4) this.bias.lerp(w, Math.min(1, dt * 1.5));
    w.sub(this.bias);

    // Tilt correction: compare measured gravity with the estimate.
    const up = new THREE.Vector3(0, 0, 1).applyQuaternion(this.q.clone().invert());
    const err = new THREE.Vector3().crossVectors(a.normalize(), up);
    const trust = Math.abs(g - 1) < 0.25 ? 2.0 : 0.2;
    w.addScaledVector(err, trust);

    const dq = new THREE.Quaternion().setFromAxisAngle(
      w.lengthSq() > 0 ? w.clone().normalize() : new THREE.Vector3(1, 0, 0),
      w.length() * dt,
    );
    this.q.multiply(dq).normalize();

    // Heading: ease back toward straight ahead.
    const h = this.heading();
    if (h !== null) this.#yaw(-h * Math.min(1, this.headingRate * dt));
  }

  /** Heading of the controller's top edge around the vertical, radians, or null when vertical. */
  heading() {
    const top = new THREE.Vector3(0, 1, 0).applyQuaternion(this.q);
    if (Math.hypot(top.x, top.y) < 0.2) return null;
    return Math.atan2(-top.x, top.y);
  }

  /** Points the controller straight ahead again. */
  recenter() {
    const h = this.heading();
    if (h !== null) this.#yaw(-h);
  }

  #yaw(angle) {
    const r = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), angle);
    this.q.premultiply(r);
  }

  #fromGravity(a) {
    // Smallest rotation taking model "up as measured" onto world up.
    this.q.setFromUnitVectors(a.clone().normalize(), new THREE.Vector3(0, 0, 1));
    this.recenter();
  }

  /** Pitch (top edge up), roll (right grip down) and heading, radians. */
  angles() {
    const top = new THREE.Vector3(0, 1, 0).applyQuaternion(this.q);
    const right = new THREE.Vector3(1, 0, 0).applyQuaternion(this.q);
    return {
      pitch: Math.asin(Math.max(-1, Math.min(1, top.z))),
      roll: Math.asin(Math.max(-1, Math.min(1, -right.z))),
      yaw: this.heading() ?? 0,
    };
  }
}
