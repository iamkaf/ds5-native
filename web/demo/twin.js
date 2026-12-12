// The digital twin: the controller model mirrors the real one, part by part.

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
const BUTTON_LEVEL = 0.35;

/**
 * Emissive intensity that gives `color` a luminance of `level`. Bloom picks pixels by luminance,
 * so a saturated blue needs far more intensity than white to glow the same.
 */
export function glow(c, level) {
  const lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
  return lum === 0 ? 0 : level / Math.max(0.03, lum);
}

function glowSprite(color, blending = THREE.AdditiveBlending) {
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
    blending,
    transparent: true,
    depthWrite: false,
    opacity: 0,
  });
  return new THREE.Sprite(mat);
}

const approach = (cur, target, rate, dt) => cur + (target - cur) * (1 - Math.exp(-rate * dt));

const BUTTONS = [
  "cross",
  "circle",
  "square",
  "triangle",
  "up",
  "down",
  "left",
  "right",
  "create",
  "options",
  "ps",
  "mute",
  "touchpad",
  "l1",
  "r1",
];

// The GLB has independent materials per control, including separate caps and legends.
function lights(node, name) {
  const materials = [];
  node.traverse((mesh) => {
    if (!mesh.isMesh || (name && mesh.material.name !== name)) return;
    // Keep the printed symbols legible when the cap lights up.
    if (mesh.material.name.endsWith("_legends") || /^[lr][12]_guide$/.test(mesh.material.name))
      return;
    mesh.userData.glow = true;
    materials.push(mesh.material);
  });
  return materials;
}

function illuminate(materials, color, level) {
  for (const m of materials) {
    m.emissive.set(color);
    m.emissiveIntensity = glow(m.emissive, level);
  }
}

export class Twin {
  constructor(scene) {
    // Keep the authored pivots in metres. In stage space X is right, Y is up the pad,
    // and Z points out of its face. The stage turns the outer group as a unit.
    this.model = new THREE.Group();
    const mount = new THREE.Group();
    mount.rotation.x = Math.PI / 2;
    mount.scale.setScalar(12.5);
    mount.position.z = -0.375;
    mount.add(scene);
    this.model.add(mount);
    this.bounds = new THREE.Box3().setFromObject(this.model);

    // Measure each surface once before the stage positions the model. Store the point
    // in the control's own space so callouts follow its movement, including stick tilt.
    this.anchors = {};
    this.raycaster = new THREE.Raycaster();
    const control = (name) => {
      const node = scene.getObjectByName(name);
      const box = new THREE.Box3().setFromObject(node);
      const point = box.getCenter(new THREE.Vector3());
      if (["l1", "r1", "l2", "r2"].includes(name)) {
        // The curved shoulders fall short of the box face at its centre.
        this.raycaster.set(point, new THREE.Vector3(0, 1, 0));
        const hit = this.raycaster.intersectObject(node)[0];
        if (hit) point.copy(hit.point);
        else point.y = box.max.y;
      } else point.z = box.max.z;
      this.anchors[name] = { node, point: node.worldToLocal(point) };
      return {
        name,
        node,
        materials: lights(node),
        position: node.position.clone(),
        rotation: node.quaternion.clone(),
        press: 0,
        glow: 0,
      };
    };

    this.buttons = BUTTONS.map(control);
    this.sticks = ["lstick", "rstick"].map(control);
    this.triggers = ["l2", "r2"].map(control);
    this.anchors.dpadV = this.anchors.up;
    this.anchors.dpadH = this.anchors.left;
    this.anchors.dpad = {
      node: this.model,
      point: this.anchor("up").lerp(this.anchor("down"), 0.5),
    };

    this.lightbar = lights(scene.getObjectByName("lightbar"), "lightbar_light_pipe");
    this.playerLeds = Array.from({ length: 5 }, (_, k) => ({
      materials: lights(scene.getObjectByName(`player${k + 1}`)),
      level: k === 2 ? 1 : 0,
    }));
    // The middle lens is bright blue in the file. Give all five the same unlit base.
    const dark = this.playerLeds[0].materials[0].color;
    for (const led of this.playerLeds) {
      for (const m of led.materials) m.color.copy(dark);
    }

    this.touchpad = scene.getObjectByName("touchpad");
    // A blue mark stays visible against white plastic even at full brightness.
    this.fingers = Array.from({ length: 2 }, () => glowSprite("#2360ff", THREE.NormalBlending));
    for (const f of this.fingers) {
      f.scale.setScalar(0.16);
      f.renderOrder = 10;
      this.model.add(f);
    }

    // Seat each haptic glow on the grip, depth-tested against the shell.
    this.actuators = [glowSprite("#9fc0ff"), glowSprite("#9fc0ff")];
    this.actuators.forEach((sp, k) => {
      this.#surface(scene.getObjectByName("housing"), k ? 0.68 : -0.68, -0.28, sp.position);
      sp.scale.setScalar(0.3);
      sp.renderOrder = 11;
      this.model.add(sp);
    });
  }

  /** A callout target in world space. */
  anchor(name) {
    const a = this.anchors[name];
    return a ? a.node.localToWorld(a.point.clone()) : null;
  }

  #surface(node, x, y, out) {
    const from = this.model.localToWorld(new THREE.Vector3(x, y, 1));
    const to = this.model.localToWorld(new THREE.Vector3(x, y, 0));
    this.raycaster.set(from, to.sub(from).normalize());
    node.updateWorldMatrix(true, true);
    const hit = this.raycaster.intersectObject(node)[0];
    if (hit) out.copy(this.model.worldToLocal(hit.point));
    else out.set(x, y, 0.28);
    out.z += 0.012;
  }

  /** Mirror one frame of input and controller output. */
  update(s, dt) {
    const pressed = (bit) => (s.buttons & bit ? 1 : 0);
    for (const b of this.buttons) {
      const on = pressed(Button[b.name]);
      b.press = approach(b.press, on, 40, dt);
      b.glow = on ? 1 : approach(b.glow, 0, 16, dt);
      b.node.position.copy(b.position);
      if (b.name === "l1" || b.name === "r1") b.node.translateZ(0.0005 * b.press);
      else b.node.translateY((b.name === "touchpad" ? -0.00015 : -0.0005) * b.press);

      if (b.name === "mute") {
        const pulse = s.mute === "pulse" ? 0.5 + 0.5 * Math.sin(performance.now() / 260) : 0;
        const level = s.mute === "on" ? 1 : Math.max(b.glow, pulse);
        illuminate(b.materials, "#ff8a3d", level * 0.8);
      } else {
        const level = b.name === "touchpad" ? 0.08 : BUTTON_LEVEL;
        illuminate(b.materials, GLOW[b.name] ?? WHITE_GLOW, b.glow * level);
      }
    }

    this.sticks.forEach((stick, k) => {
      const x = (k ? s.rx : s.lx) ?? 0;
      const y = (k ? s.ry : s.ly) ?? 0;
      // Positive stick Y is down. Limit diagonal input to the same tilt as a cardinal push.
      const axis = new THREE.Vector3(y, 0, -x);
      const angle = 0.3 * Math.min(1, axis.length());
      const tilt = new THREE.Quaternion().setFromAxisAngle(axis.normalize(), angle);
      stick.node.quaternion.slerp(tilt.premultiply(stick.rotation), 1 - Math.exp(-45 * dt));
      const click = pressed(k ? Button.r3 : Button.l3);
      stick.press = approach(stick.press, click, 40, dt);
      stick.node.position.copy(stick.position);
      stick.node.position.y -= 0.0005 * stick.press;
      illuminate(stick.materials, WHITE_GLOW, click * 0.12);
    });

    this.triggers.forEach((trigger, k) => {
      trigger.press = approach(trigger.press, s[trigger.name] ?? 0, 45, dt);
      trigger.node.quaternion.copy(trigger.rotation);
      trigger.node.rotateX(-0.25 * trigger.press);
      trigger.glow = approach(trigger.glow, s.resist?.[k] ?? 0, 18, dt);
      illuminate(trigger.materials, "#8f7dff", trigger.glow * 0.6);
    });

    this.fingers.forEach((f, k) => {
      const t = s.touches?.[k];
      if (t?.active) {
        this.#surface(
          this.touchpad,
          (t.x / 1920 - 0.5) * 0.64,
          0.57 - (t.y / 1080) * 0.31,
          f.position,
        );
      }
      f.material.opacity = approach(
        f.material.opacity,
        t?.active ? 0.95 : 0,
        t?.active ? 30 : 8,
        dt,
      );
    });

    const mask = s.playerLeds ?? 0b00100;
    this.playerLeds.forEach((led, k) => {
      led.level = approach(led.level, mask & (1 << k) ? 1 : 0, 12, dt);
      illuminate(led.materials, "#f2f0ff", led.level * 3);
    });

    this.actuators.forEach((a, k) => {
      const e = Math.max(s.haptics?.[k] ?? 0, approach(a.userData.energy ?? 0, 0, 9, dt));
      a.userData.energy = e;
      a.material.opacity = Math.min(1, e * 1.2);
      a.scale.setScalar(0.26 + e * 0.22);
    });
  }

  setLightbarColor(color) {
    for (const m of this.lightbar) {
      m.color.copy(color);
      m.emissive.copy(color);
    }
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
