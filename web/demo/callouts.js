// Labels that point at the controls on the 3D controller, like a product page. A label lights up
// while its control is in use, so the screen answers the hands.

import { Button } from "./lib/index.js";
import { glyph } from "./glyphs.js";

const B = Button;
const ACTIVE = {
  cross: (i) => i.buttons & B.cross,
  circle: (i) => i.buttons & B.circle,
  square: (i) => i.buttons & B.square,
  triangle: (i) => i.buttons & B.triangle,
  l1: (i) => i.buttons & B.l1,
  r1: (i) => i.buttons & B.r1,
  l2: (i) => i.l2 > 0.06,
  r2: (i) => i.r2 > 0.06,
  lstick: (i) => Math.hypot(i.lx, i.ly) > 0.25 || i.buttons & B.l3,
  rstick: (i) => Math.hypot(i.rx, i.ry) > 0.25 || i.buttons & B.r3,
  dpad: (i) => i.buttons & (B.up | B.down | B.left | B.right),
  dpadV: (i) => i.buttons & (B.up | B.down),
  dpadH: (i) => i.buttons & (B.left | B.right),
  touchpad: (i) => i.buttons & B.touchpad || i.touches?.some((t) => t.active),
  options: (i) => i.buttons & B.options,
  create: (i) => i.buttons & B.create,
  ps: (i) => i.buttons & B.ps,
  mute: (i) => i.buttons & B.mute,
};

const GAP = 44;
const MARGIN = 48;

export class Callouts {
  /** @param {SVGSVGElement} svg @param {HTMLElement} layer */
  constructor(svg, layer) {
    this.svg = svg;
    this.layer = layer;
    this.key = "";
    this.items = [];
    this.opacity = 0;
  }

  /** @param {[string, string][]} list [glyph, label] pairs; the glyph names the anchor too. */
  set(list) {
    const key = JSON.stringify(list);
    if (key === this.key) return;
    this.key = key;
    this.layer.innerHTML = list
      .map(
        ([g, label]) =>
          `<div class="callout"><span class="glyph">${glyph[g] ?? ""}</span><span>${label}</span></div>`,
      )
      .join("");
    const ns = "http://www.w3.org/2000/svg";
    this.svg.replaceChildren();
    this.items = list.map(([g], k) => {
      const path = document.createElementNS(ns, "path");
      const dot = document.createElementNS(ns, "circle");
      dot.setAttribute("r", "3");
      this.svg.append(path, dot);
      const el = this.layer.children[k];
      return { g, el, path, dot, w: el.offsetWidth, h: el.offsetHeight, y: null };
    });
  }

  /**
   * Places every label beside the twin, nearest its anchor, and lights the ones in use.
   * @param {import("./scene3d.js").Stage} stage
   */
  update(stage, input, show, dt) {
    this.opacity += ((show ? 1 : 0) - this.opacity) * Math.min(1, dt * 8);
    this.svg.style.opacity = String(this.opacity);
    this.layer.style.opacity = String(this.opacity);
    const b = stage?.bounds();
    if (!b || this.opacity < 0.01) return;
    const W = innerWidth;
    const H = innerHeight;
    // Leave the scene's 48vw text column clear, including when the shoulders turn forward.
    const left = stage.layoutName === "scene" ? W * 0.48 - MARGIN / 2 : MARGIN;
    const cx = (b.x0 + b.x1) / 2;
    const placed = this.items.map((it) => {
      const p = stage.project(it.g);
      if (!it.w) {
        it.w = it.el.offsetWidth;
        it.h = it.el.offsetHeight;
      }
      return { it, p, side: p && p.x < cx ? -1 : 1 };
    });
    for (const side of [-1, 1]) {
      const group = placed.filter((q) => q.p && q.side === side).sort((a, c) => a.p.y - c.p.y);
      // Keep labels apart, then pull the group back on screen if it ran off the bottom.
      let prev = -Infinity;
      for (const q of group) {
        q.y = Math.max(q.p.y, prev + GAP);
        prev = q.y;
      }
      const overflow = prev - (H - 120);
      if (overflow > 0) for (const q of group) q.y -= overflow;
      for (const q of group) {
        const edge =
          side < 0 ? Math.max(b.x0 - 36, q.it.w + left) : Math.min(b.x1 + 36, W - q.it.w - MARGIN);
        const x = side < 0 ? edge - q.it.w : edge;
        // Smooth the vertical position so labels glide rather than jitter with hand tremor.
        q.it.y = q.it.y === null ? q.y : q.it.y + (q.y - q.it.y) * Math.min(1, dt * 14);
        const y = q.it.y;
        q.it.el.style.transform = `translate(${x.toFixed(1)}px, ${(y - q.it.h / 2).toFixed(1)}px)`;
        const knee = edge - side * 22;
        q.it.path.setAttribute(
          "d",
          `M${q.p.x.toFixed(1)} ${q.p.y.toFixed(1)}L${knee.toFixed(1)} ${y.toFixed(1)}L${(edge - side * 4).toFixed(1)} ${y.toFixed(1)}`,
        );
        q.it.dot.setAttribute("cx", q.p.x.toFixed(1));
        q.it.dot.setAttribute("cy", q.p.y.toFixed(1));
        const on = Boolean(ACTIVE[q.it.g]?.(input));
        q.it.el.classList.toggle("on", on);
        q.it.path.classList.toggle("on", on);
        q.it.dot.classList.toggle("on", on);
      }
    }
  }
}
