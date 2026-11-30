// The studio's 3D stage: the controller's digital twin on a lit floor, with an atmosphere per
// experience (dust, rain, embers, speed) and ripples on the floor.

import * as THREE from "three";
import { DRACOLoader } from "three/addons/loaders/DRACOLoader.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { EffectComposer } from "three/addons/postprocessing/EffectComposer.js";
import { RenderPass } from "three/addons/postprocessing/RenderPass.js";
import { UnrealBloomPass } from "three/addons/postprocessing/UnrealBloomPass.js";
import { OutputPass } from "three/addons/postprocessing/OutputPass.js";
import { ShaderPass } from "three/addons/postprocessing/ShaderPass.js";
import { ANCHORS, Twin, glow } from "./twin.js";

// Where the twin sits per screen: centre as a fraction of the viewport, width as a fraction of the
// viewport's shorter dimension (scaled for wide screens), and a turn toward the viewer.
const LAYOUTS = {
  welcome: { x: 0.69, y: 0.53, size: 0.46, yaw: -0.3 },
  home: { x: 0.69, y: 0.6, size: 0.36, yaw: -0.42 },
  scene: { x: 0.72, y: 0.5, size: 0.34, yaw: -0.42 },
  motion: { x: 0.68, y: 0.52, size: 0.46, yaw: 0 },
};
const NARROW = {
  welcome: { x: 0.5, y: 0.3, size: 0.85, yaw: 0 },
  home: { x: 0.5, y: 0.42, size: 0.8, yaw: 0 },
  scene: { x: 0.5, y: 0.3, size: 0.75, yaw: 0 },
  motion: { x: 0.5, y: 0.33, size: 0.9, yaw: 0 },
};

// Bloom is selective: a second pass renders only what is meant to glow (meshes marked
// userData.glow, plus particles and sprites), everything else black, and that is blurred and added
// on top. White plastic never blooms, however it is lit.
const LIGHT = 0.8; // lightbar luminance: low enough to keep its hue, bloom does the glow

const MIX_SHADER = {
  uniforms: { baseTexture: { value: null }, bloomTexture: { value: null } },
  vertexShader: /* glsl */ `
    varying vec2 vUv;
    void main() {
      vUv = uv;
      gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
    }`,
  fragmentShader: /* glsl */ `
    uniform sampler2D baseTexture;
    uniform sampler2D bloomTexture;
    varying vec2 vUv;
    void main() {
      gl_FragColor = texture2D(baseTexture, vUv) + vec4(1.0) * texture2D(bloomTexture, vUv);
    }`,
};

// The viewer's eye looks down on the controller in their hands at this angle.
const EYE = 1.08;
// Pose shown without motion data: held in two hands, top edge raised.
const HELD = 0.74;

function sprite(stops) {
  const c = document.createElement("canvas");
  c.width = c.height = 128;
  const g = c.getContext("2d");
  const grad = g.createRadialGradient(64, 64, 0, 64, 64, 64);
  for (const [at, color] of stops) grad.addColorStop(at, color);
  g.fillStyle = grad;
  g.fillRect(0, 0, 128, 128);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}

const FLOOR_SHADER = {
  uniforms: {
    pool: { value: new THREE.Color("#1a3a7a") },
    glow: { value: new THREE.Color("#2f6feb") },
    base: { value: new THREE.Color("#04060c") },
    center: { value: new THREE.Vector2() },
    grid: { value: 0.25 },
    beat: { value: 0 },
    flow: { value: 0 },
  },
  vertexShader: /* glsl */ `
    varying vec3 vWorld;
    void main() {
      vec4 w = modelMatrix * vec4(position, 1.0);
      vWorld = w.xyz;
      gl_Position = projectionMatrix * viewMatrix * w;
    }`,
  fragmentShader: /* glsl */ `
    uniform vec3 pool;
    uniform vec3 glow;
    uniform vec3 base;
    uniform vec2 center;
    uniform float grid;
    uniform float beat;
    uniform float flow;
    varying vec3 vWorld;
    void main() {
      vec2 p = vWorld.xz - center;
      float d = length(p * vec2(0.8, 1.2));
      float light = exp(-d * d * 0.09) * (0.85 + beat * 0.6);
      float halo = exp(-d * d * 0.9) * 0.6;
      vec2 cell = (vWorld.xz + vec2(0.0, flow)) * 0.9;
      vec2 g = abs(fract(cell - 0.5) - 0.5) / fwidth(cell);
      float line = (1.0 - min(min(g.x, g.y), 1.0)) * exp(-d * 0.16) * grid;
      vec3 col = base + pool * light * 0.55 + glow * halo * 0.35 + vec3(0.55, 0.65, 0.9) * line * 0.22;
      float fade = smoothstep(26.0, 6.0, length(vWorld.xz - vec2(center.x, center.y - 4.0)));
      gl_FragColor = vec4(mix(base, col, fade), 1.0);
    }`,
};

export class Stage {
  /** @param {HTMLCanvasElement} canvas */
  constructor(canvas) {
    this.canvas = canvas;
    const renderer = new THREE.WebGLRenderer({
      canvas,
      antialias: true,
      powerPreference: "high-performance",
    });
    renderer.setPixelRatio(Math.min(2, window.devicePixelRatio));
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 0.9;
    this.renderer = renderer;

    const scene = new THREE.Scene();
    scene.background = new THREE.Color("#04060c");
    scene.fog = new THREE.Fog("#04060c", 9, 30);
    this.scene = scene;
    const pmrem = new THREE.PMREMGenerator(renderer);
    scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;

    this.camera = new THREE.PerspectiveCamera(28, 1, 0.1, 100);
    this.camera.position.set(0, 0, 10);

    const key = new THREE.DirectionalLight("#eef2ff", 1.1);
    key.position.set(-3, 5, 6);
    const rim = new THREE.DirectionalLight("#5d8cff", 2.2);
    rim.position.set(5, 3, -5);
    const under = new THREE.DirectionalLight("#2a4fb0", 0.6);
    under.position.set(0, -4, 3);
    this.key = key;
    this.rim = rim;
    scene.add(key, rim, under, new THREE.AmbientLight("#1a2440", 0.35));

    this.tint = new THREE.Color("#0b2a5c");
    this.tintTarget = this.tint.clone();
    this.lightbarColor = new THREE.Color("#2f6feb");
    this.t = 0;
    this.flashes = [];
    this.energy = [0, 0];
    this.atmosphere = { mode: "dust", density: 0.5, wind: 0, speed: 0 };

    this.#floor();
    this.#motes();
    this.#streaks();
    this.ripples = [];

    // The rig holds the twin: position and scale per layout, orientation from the controller.
    this.rig = new THREE.Group();
    this.shake = new THREE.Group();
    this.rig.add(this.shake);
    scene.add(this.rig);
    this.layoutName = "welcome";
    this.placed = null;
    this.shown = new THREE.Quaternion();
    this.world = null; // controller orientation (model -> world), when known
    this.drag = { yaw: 0, pitch: 0 };
    this.lightbarMats = [];

    const render = new RenderPass(scene, this.camera);
    this.bloomComposer = new EffectComposer(renderer);
    this.bloomComposer.renderToScreen = false;
    this.bloomComposer.addPass(render);
    this.bloom = new UnrealBloomPass(new THREE.Vector2(1, 1), 0.35, 0.12, 0);
    this.bloomComposer.addPass(this.bloom);
    const mix = new ShaderPass(new THREE.ShaderMaterial(MIX_SHADER), "baseTexture");
    mix.uniforms.bloomTexture.value = this.bloomComposer.renderTarget2.texture;
    mix.needsSwap = true;
    // Post-processing renders off-screen, where the canvas's own antialiasing does not apply, so the
    // main pass gets a multisampled target of its own.
    this.composer = new EffectComposer(
      renderer,
      new THREE.WebGLRenderTarget(1, 1, { samples: 4, type: THREE.HalfFloatType }),
    );
    this.composer.addPass(new RenderPass(scene, this.camera));
    this.composer.addPass(mix);
    this.composer.addPass(new OutputPass());
    this.dark = new THREE.MeshBasicMaterial({ color: "#000" });
    this.saved = new Map();

    this.resize();
    window.addEventListener("resize", () => this.resize());
    this.#dragToTurn();
  }

  // -------------------------------------------------------------------------------------------
  // Environment

  #floor() {
    const mat = new THREE.ShaderMaterial({
      ...FLOOR_SHADER,
      uniforms: THREE.UniformsUtils.clone(FLOOR_SHADER.uniforms),
    });
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(80, 80), mat);
    floor.rotation.x = -Math.PI / 2;
    this.floor = floor;
    this.scene.add(floor);

    const shadow = new THREE.Mesh(
      new THREE.PlaneGeometry(1, 1),
      new THREE.MeshBasicMaterial({
        map: sprite([
          [0, "rgba(0,0,0,0.75)"],
          [0.5, "rgba(0,0,0,0.3)"],
          [1, "rgba(0,0,0,0)"],
        ]),
        transparent: true,
        depthWrite: false,
      }),
    );
    shadow.rotation.x = -Math.PI / 2;
    shadow.renderOrder = 1;
    this.shadow = shadow;
    this.scene.add(shadow);

    this.ringGeo = new THREE.RingGeometry(0.94, 1, 96);
    this.ringGeo.rotateX(-Math.PI / 2);
  }

  #motes() {
    const n = 900;
    const pos = new Float32Array(n * 3);
    this.moteSeed = new Float32Array(n);
    for (let k = 0; k < n; k++) {
      pos[k * 3] = (Math.random() - 0.5) * 26;
      pos[k * 3 + 1] = Math.random() * 9;
      pos[k * 3 + 2] = -Math.random() * 20 + 3;
      this.moteSeed[k] = Math.random();
    }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    this.moteMat = new THREE.PointsMaterial({
      size: 0.07,
      map: sprite([
        [0, "rgba(255,255,255,1)"],
        [0.3, "rgba(255,255,255,0.35)"],
        [1, "rgba(255,255,255,0)"],
      ]),
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
      color: new THREE.Color("#8fb0ff"),
      opacity: 0.5,
    });
    this.motes = new THREE.Points(geo, this.moteMat);
    this.motes.frustumCulled = false;
    this.scene.add(this.motes);
  }

  #streaks() {
    const n = 900;
    const pos = new Float32Array(n * 6);
    const col = new Float32Array(n * 6);
    this.streakState = Array.from({ length: n }, () => ({
      x: (Math.random() - 0.5) * 24,
      y: Math.random() * 10,
      z: -Math.random() * 24 + 3,
      s: Math.random(),
    }));
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    geo.setAttribute("color", new THREE.BufferAttribute(col, 3));
    this.streakMat = new THREE.LineBasicMaterial({
      vertexColors: true,
      transparent: true,
      opacity: 0.8,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    this.streaks = new THREE.LineSegments(geo, this.streakMat);
    this.streaks.frustumCulled = false;
    this.scene.add(this.streaks);
  }

  // -------------------------------------------------------------------------------------------
  // Model

  async load(url) {
    // The model ships Draco-compressed (see web/scripts/optimize-model.py).
    const draco = new DRACOLoader().setDecoderPath(
      new URL("./vendor/three/draco/", import.meta.url).href,
    );
    const gltf = await new GLTFLoader().setDRACOLoader(draco).loadAsync(url);
    draco.dispose();
    const twin = new Twin(gltf.scene);
    this.twin = twin;
    twin.model.traverse((o) => {
      if (!o.isMesh) return;
      const m = o.material;
      if (m.name === "lightbar") {
        o.userData.glow = true;
        if (!this.lightbarMats.includes(m)) this.lightbarMats.push(m);
      }
      if (m.name !== "clear-cap") m.envMapIntensity = 0.4;
    });
    this.shake.add(twin.model);
    this.setLightbar([47, 111, 235]);
    return twin;
  }

  resize() {
    const w = this.canvas.clientWidth || window.innerWidth;
    const h = this.canvas.clientHeight || window.innerHeight;
    this.renderer.setSize(w, h, false);
    this.composer.setSize(w, h);
    this.bloomComposer.setSize(w, h);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.size = { w, h };
    this.narrow = w / h < 1.1;
  }

  /** "welcome" | "home" | "scene" | "motion" */
  setLayout(name) {
    this.layoutName = name;
  }

  setTint(hex) {
    this.tintTarget.set(hex);
  }

  setLightbar([r, g, b]) {
    this.lightbarColor.setRGB(r / 255, g / 255, b / 255, THREE.SRGBColorSpace);
    for (const m of this.lightbarMats) m.emissive.copy(this.lightbarColor);
    this.twin?.setLightbarColor(this.lightbarColor);
  }

  /** The controller's orientation (model -> world: X right, Y ahead, Z up), or null. */
  setOrientation(q) {
    this.world = q;
  }

  /** Mirrors buttons, sticks, triggers, touch, lights and haptics. See Twin.update. */
  setState(state) {
    this.state = state;
  }

  /** Feeds one haptics block (interleaved left/right). */
  setHaptics(block) {
    let l = 0;
    let r = 0;
    for (let k = 0; k < block.length; k += 2) {
      l = Math.max(l, Math.abs(block[k]));
      r = Math.max(r, Math.abs(block[k + 1]));
    }
    this.energy[0] = Math.max(l, this.energy[0] * 0.8);
    this.energy[1] = Math.max(r, this.energy[1] * 0.8);
  }

  /** { mode: "dust" | "rain" | "embers" | "speed" | "calm", density, wind, speed, grid, beat } */
  setAtmosphere(a) {
    this.atmosphere = { ...this.atmosphere, ...a };
  }

  /**
   * A short flash of light (shots, explosions, thunder). At most three a second, the usual limit
   * for flashing content; extra flashes in between are dropped.
   */
  flash(color = "#ffd2a0", strength = 1) {
    if (this.t - (this.lastFlash ?? -9) < 0.34) return;
    this.lastFlash = this.t;
    this.flashes.push({ t: this.t, color: new THREE.Color(color), strength });
  }

  /**
   * A ring that spreads across the floor. `x` and `z` are relative to the point under the twin;
   * `size` is the final radius; `life` in seconds.
   */
  ripple({ x = 0, z = 0, color = "#9fc0ff", size = 2, life = 1.2, strength = 1 } = {}) {
    const mat = new THREE.MeshBasicMaterial({
      color: new THREE.Color(color).multiplyScalar(1.5),
      transparent: true,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
    });
    const ring = new THREE.Mesh(this.ringGeo, mat);
    ring.userData.glow = true;
    ring.renderOrder = 2;
    const base = this.floorPoint ?? new THREE.Vector3();
    ring.position.set(base.x + x, base.y + 0.01, base.z + z);
    this.scene.add(ring);
    this.ripples.push({ ring, t: this.t, size, life, strength });
    if (this.ripples.length > 64) this.#dropRipple(0);
  }

  #dropRipple(k) {
    const [r] = this.ripples.splice(k, 1);
    this.scene.remove(r.ring);
    r.ring.material.dispose();
  }

  /** Lets the pointer turn the twin when no controller orientation is known. */
  #dragToTurn() {
    let from = null;
    this.canvas.addEventListener("pointerdown", (e) => {
      if (this.world) return;
      from = { x: e.clientX, y: e.clientY, ...this.drag };
      this.dragging = true;
      this.canvas.setPointerCapture(e.pointerId);
    });
    this.canvas.addEventListener("pointermove", (e) => {
      if (!from) return;
      this.drag.yaw = from.yaw + (e.clientX - from.x) * 0.008;
      this.drag.pitch = Math.max(-1, Math.min(1, from.pitch + (e.clientY - from.y) * 0.006));
    });
    const end = () => {
      from = null;
      this.dragging = false;
    };
    this.canvas.addEventListener("pointerup", end);
    this.canvas.addEventListener("pointercancel", end);
  }

  // -------------------------------------------------------------------------------------------
  // Projection for callouts

  /** Where a named anchor (see ANCHORS) lands on screen, in CSS pixels. */
  project(name) {
    const a = ANCHORS[name];
    if (!a || !this.twin) return null;
    const v = this.twin.model.localToWorld(new THREE.Vector3(...a)).project(this.camera);
    return { x: ((v.x + 1) / 2) * this.size.w, y: ((1 - v.y) / 2) * this.size.h };
  }

  /** The twin's bounding rectangle on screen, in CSS pixels. */
  bounds() {
    if (!this.twin) return null;
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    const v = new THREE.Vector3();
    for (const x of [-1, 1])
      for (const y of [-0.65, 0.65])
        for (const z of [-0.4, 0.4]) {
          this.twin.model.localToWorld(v.set(x, y, z)).project(this.camera);
          const sx = ((v.x + 1) / 2) * this.size.w;
          const sy = ((1 - v.y) / 2) * this.size.h;
          x0 = Math.min(x0, sx);
          x1 = Math.max(x1, sx);
          y0 = Math.min(y0, sy);
          y1 = Math.max(y1, sy);
        }
    return { x0, y0, x1, y1 };
  }

  // -------------------------------------------------------------------------------------------
  // Frame

  #place(dt) {
    const L = (this.narrow ? NARROW : LAYOUTS)[this.layoutName] ?? LAYOUTS.home;
    const { w, h } = this.size;
    const halfH = this.camera.position.z * Math.tan(THREE.MathUtils.degToRad(this.camera.fov / 2));
    const halfW = halfH * this.camera.aspect;
    const target = {
      x: (L.x * 2 - 1) * halfW,
      y: (1 - L.y * 2) * halfH,
      // Model is 2 units wide; size is a fraction of the shorter side (wide screens get a bit more).
      scale: (L.size * Math.min(w, h * 1.5) * (halfW / w)) / 1,
      yaw: L.yaw,
    };
    if (!this.placed) this.placed = { ...target };
    const e = 1 - Math.exp(-dt * 5);
    for (const k of ["x", "y", "scale", "yaw"]) this.placed[k] += (target[k] - this.placed[k]) * e;
    this.rig.position.set(this.placed.x, this.placed.y, 0);
    this.rig.scale.setScalar(this.placed.scale);
  }

  #orient(dt) {
    // World (X right, Y ahead, Z up) to view (X right, Y up, Z toward the viewer), looking down
    // at the hands by EYE radians, then turned a little toward the viewer per layout.
    const s = Math.sin(EYE);
    const c = Math.cos(EYE);
    const view = new THREE.Quaternion().setFromRotationMatrix(
      new THREE.Matrix4().set(1, 0, 0, 0, 0, s, c, 0, 0, -c, s, 0, 0, 0, 0, 1),
    );
    const turn = new THREE.Quaternion().setFromAxisAngle(
      new THREE.Vector3(0, 1, 0),
      this.placed.yaw,
    );
    let world = this.world;
    if (!world) {
      const held = new THREE.Quaternion().setFromEuler(
        new THREE.Euler(HELD + this.drag.pitch, 0, this.drag.yaw, "ZXY"),
      );
      world = held;
      // Ease the preview back to its resting pose after a drag.
      if (!this.dragging) {
        this.drag.yaw *= 1 - Math.min(1, dt * 0.6);
        this.drag.pitch *= 1 - Math.min(1, dt * 0.6);
      }
    }
    const target = turn.multiply(view).multiply(world);
    this.shown.slerp(target, 1 - Math.exp(-dt * 30));
    this.rig.quaternion.copy(this.shown);
  }

  frame(dt) {
    this.t += dt;
    const t = this.t;
    this.#place(dt);
    this.#orient(dt);
    const scale = this.placed.scale;

    // Floor sits a fixed distance below the twin; the light pool and shadow follow it.
    const floorY = this.placed.y - 1.35 * scale - 0.25;
    this.floor.position.y = floorY;
    this.floorPoint = new THREE.Vector3(this.placed.x, floorY, 0);
    const fu = this.floor.material.uniforms;
    fu.center.value.set(this.placed.x, 0);
    this.shadow.position.set(this.placed.x, floorY + 0.005, 0.1);
    this.shadow.scale.set(2.8 * scale, 1.6 * scale, 1);

    // Colour: background, fog and floor follow the experience tint and the lightbar.
    this.tint.lerp(this.tintTarget, 1 - Math.exp(-dt * 2));
    let flash = 0;
    const flashColor = new THREE.Color(0, 0, 0);
    this.flashes = this.flashes.filter((f) => {
      const a = Math.max(0, 1 - (t - f.t) / 0.35) * f.strength;
      flash += a;
      flashColor.add(f.color.clone().multiplyScalar(a));
      return a > 0;
    });
    const base = new THREE.Color("#020409").lerp(this.tint, 0.32);
    const bg = base.clone().add(flashColor.clone().multiplyScalar(0.1));
    this.scene.background = bg;
    this.scene.fog.color.copy(bg);
    fu.base.value.copy(bg);
    fu.pool.value
      .copy(this.tint)
      .lerp(new THREE.Color("#ffffff"), 0.12)
      .add(flashColor.clone().multiplyScalar(0.4));
    fu.glow.value.copy(this.lightbarColor);
    const A = this.atmosphere;
    fu.grid.value += ((A.grid ?? 0.22) - fu.grid.value) * Math.min(1, dt * 3);
    fu.beat.value = A.beat ?? 0;
    this.flow = ((this.flow ?? 0) + (A.flow ?? 0) * dt) % 1000;
    fu.flow.value = this.flow;
    this.key.intensity = 1.1 + flash * 0.8;
    this.rim.color.copy(new THREE.Color("#5d8cff")).lerp(this.lightbarColor, 0.35);

    this.#updateMotes(dt, floorY);
    this.#updateStreaks(dt, floorY);

    for (let k = this.ripples.length - 1; k >= 0; k--) {
      const r = this.ripples[k];
      const u = (t - r.t) / r.life;
      if (u >= 1) {
        this.#dropRipple(k);
        continue;
      }
      const e = 1 - (1 - u) ** 3;
      r.ring.scale.setScalar(0.05 + e * r.size * scale);
      r.ring.material.opacity = (1 - u) ** 1.5 * 0.9 * r.strength;
    }

    // Haptics: a faint tremor at high levels; the real show is the actuator glow.
    const [el, er] = this.energy;
    const e = Math.max(el, er);
    const j = () => (Math.random() - 0.5) * e * e * 0.012;
    this.shake.position.set(j(), j(), j());
    this.energy[0] *= 0.85;
    this.energy[1] *= 0.85;

    if (this.twin) {
      this.twin.update({ ...(this.state ?? { buttons: 0 }), haptics: [el, er] }, dt);
    }

    const lightbar = glow(this.lightbarColor, LIGHT + flash * 3);
    for (const m of this.lightbarMats) m.emissiveIntensity = lightbar;
    this.bloom.strength = 0.35 + Math.min(0.4, flash * 0.3);
    this.#renderBloom();
    this.composer.render();
  }

  /** Renders only light: glowing meshes as their emission alone, every other mesh black. */
  #renderBloom() {
    const saved = this.saved;
    saved.clear();
    const background = this.scene.background;
    this.scene.background = null;
    this.scene.traverse((o) => {
      if (!o.isMesh) return;
      saved.set(o, o.material);
      if (!o.userData.glow) {
        o.material = this.dark;
        return;
      }
      const m = o.material;
      if (m.isMeshBasicMaterial) return; // ripples: already pure light
      m.userData.emission ??= new THREE.MeshBasicMaterial({ color: "#000" });
      const e = m.userData.emission;
      if (m.emissive) e.color.copy(m.emissive).multiplyScalar(m.emissiveIntensity ?? 1);
      else e.color.setRGB(0, 0, 0);
      o.material = e;
    });
    this.bloomComposer.render();
    for (const [o, m] of saved) o.material = m;
    this.scene.background = background;
  }

  #updateMotes(dt, floorY) {
    const A = this.atmosphere;
    const t = this.t;
    const embers = A.mode === "embers";
    const target = new THREE.Color(embers ? "#ff9a4a" : "#9fbaff").lerp(
      this.tint,
      embers ? 0.1 : 0.35,
    );
    this.moteMat.color.lerp(target.multiplyScalar(embers ? 7 : 1.2), Math.min(1, dt * 3));
    this.moteMat.size = embers ? 0.09 : 0.06;
    const visible = A.mode === "rain" || A.mode === "speed" ? 0.35 : A.mode === "calm" ? 0.5 : 1;
    this.moteMat.opacity +=
      ((embers ? 0.9 : 0.45) * visible - this.moteMat.opacity) * Math.min(1, dt * 2);
    const p = this.motes.geometry.attributes.position;
    const rise = embers ? 0.9 + (A.density ?? 0.5) * 1.6 : A.mode === "calm" ? 0.04 : 0.12;
    for (let k = 0; k < p.count; k++) {
      const seed = this.moteSeed[k];
      let y = p.getY(k) + dt * rise * (0.5 + seed);
      let x = p.getX(k) + Math.sin(t * 0.3 + seed * 40) * dt * (embers ? 0.25 : 0.05);
      x += (A.wind ?? 0) * dt * 2.5 * (0.5 + seed);
      if (y > floorY + 10) y = floorY + (embers ? 0 : Math.random() * 2);
      if (x > 13) x = -13;
      if (x < -13) x = 13;
      p.setXYZ(k, x, y, p.getZ(k));
    }
    p.needsUpdate = true;
  }

  #updateStreaks(dt, floorY) {
    const A = this.atmosphere;
    const pos = this.streaks.geometry.attributes.position;
    const col = this.streaks.geometry.attributes.color;
    const n = this.streakState.length;
    const rain = A.mode === "rain";
    const speed = A.mode === "speed";
    const active = rain ? Math.round(n * (0.15 + 0.85 * (A.density ?? 0.5))) : speed ? n : 0;
    const v = speed ? Math.max(0, A.speed ?? 0) : 0;
    const wind = A.wind ?? 0;
    const tint = new THREE.Color(rain ? "#a9c4ff" : "#bff5ee");
    for (let k = 0; k < n; k++) {
      const s = this.streakState[k];
      let x0 = 0;
      let y0 = 0;
      let z0 = 0;
      let x1 = 0;
      let y1 = 0;
      let z1 = 0;
      let bright = 0;
      if (k < active && rain) {
        const fall = 11 + s.s * 5;
        s.y -= fall * dt;
        s.x += wind * 5 * dt;
        if (s.y < floorY) {
          if (Math.random() < 0.06 && Math.abs(s.z) < 5 && Math.abs(s.x - this.placed.x) < 4) {
            this.ripple({
              x: s.x - this.placed.x,
              z: s.z,
              size: 0.25 + Math.random() * 0.25,
              life: 0.6,
              color: "#8fb2ff",
              strength: 0.5,
            });
          }
          s.y = floorY + 9 + Math.random() * 3;
          s.x = this.placed.x + (Math.random() - 0.5) * 24 - wind * 4;
          s.z = -Math.random() * 18 + 3;
        }
        x0 = s.x;
        y0 = s.y;
        z0 = s.z;
        x1 = s.x - wind * 0.18;
        y1 = s.y + 0.35 + s.s * 0.2;
        z1 = s.z;
        bright = 0.35 + s.s * 0.4;
      } else if (k < active && speed) {
        s.z += (6 + v * 70) * (0.6 + s.s * 0.8) * dt;
        if (s.z > 6) {
          s.z = -30 - Math.random() * 10;
          s.x = this.placed.x * 0.4 + (Math.random() - 0.5) * 22;
          s.y = floorY + Math.random() * 7;
        }
        const len = 0.1 + v * 2.4;
        x0 = s.x;
        y0 = s.y;
        z0 = s.z;
        x1 = s.x;
        y1 = s.y;
        z1 = s.z - len;
        bright = Math.min(1, 0.08 + v * 0.9) * (0.4 + s.s * 0.6);
      }
      pos.setXYZ(k * 2, x0, y0, z0);
      pos.setXYZ(k * 2 + 1, x1, y1, z1);
      col.setXYZ(k * 2, tint.r * bright, tint.g * bright, tint.b * bright);
      col.setXYZ(k * 2 + 1, 0, 0, 0);
    }
    pos.needsUpdate = true;
    col.needsUpdate = true;
  }
}
