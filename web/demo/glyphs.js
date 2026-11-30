// Button glyphs for callouts and hints, and the artwork on each experience tile, as inline SVG.

const ring = (inner) =>
  `<svg viewBox="0 0 26 26" aria-hidden="true"><circle cx="13" cy="13" r="12" fill="rgb(255 255 255 / 0.06)" stroke="currentColor" stroke-opacity="0.35" stroke-width="1.2"/>${inner}</svg>`;

const badge = (label, w = 30) =>
  `<svg viewBox="0 0 ${w} 26" aria-hidden="true" style="width:${(w / 26) * 26}px"><rect x="0.6" y="0.6" width="${w - 1.2}" height="24.8" rx="7" fill="rgb(255 255 255 / 0.06)" stroke="currentColor" stroke-opacity="0.35" stroke-width="1.2"/><text x="${w / 2}" y="17.3" text-anchor="middle" font-size="11" font-weight="650" fill="currentColor" font-family="Inter, system-ui, sans-serif">${label}</text></svg>`;

const stick = (label) =>
  ring(
    `<circle cx="13" cy="13" r="6.5" fill="currentColor" fill-opacity="0.16" stroke="currentColor" stroke-width="1.3"/><text x="13" y="16.2" text-anchor="middle" font-size="8.5" font-weight="750" fill="currentColor" font-family="Inter, system-ui, sans-serif">${label}</text>`,
  );

export const glyph = {
  cross: ring(
    `<path d="M8.8 8.8l8.4 8.4M17.2 8.8l-8.4 8.4" stroke="#8fb2ff" stroke-width="2" stroke-linecap="round"/>`,
  ),
  circle: ring(`<circle cx="13" cy="13" r="5" fill="none" stroke="#ff7f95" stroke-width="2"/>`),
  square: ring(
    `<rect x="8.6" y="8.6" width="8.8" height="8.8" rx="0.8" fill="none" stroke="#f59ee0" stroke-width="2"/>`,
  ),
  triangle: ring(
    `<path d="M13 7.6l5.6 9.6H7.4z" fill="none" stroke="#6fe8c6" stroke-width="2" stroke-linejoin="round"/>`,
  ),
  dpad: ring(
    `<path d="M10.6 6.6h4.8v4h4v4.8h-4v4h-4.8v-4h-4v-4.8h4z" fill="currentColor" fill-opacity="0.2" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/>`,
  ),
  dpadV: ring(`<path d="M13 6.4l3.2 3.8H9.8zM13 19.6l3.2-3.8H9.8z" fill="currentColor"/>`),
  dpadH: ring(`<path d="M6.4 13l3.8-3.2v6.4zM19.6 13l-3.8-3.2v6.4z" fill="currentColor"/>`),
  lstick: stick("L"),
  rstick: stick("R"),
  touchpad: ring(
    `<rect x="6.5" y="8.5" width="13" height="9" rx="2.2" fill="currentColor" fill-opacity="0.18" stroke="currentColor" stroke-width="1.3"/><circle cx="15.5" cy="12" r="1.6" fill="currentColor"/>`,
  ),
  l1: badge("L1"),
  r1: badge("R1"),
  l2: badge("L2"),
  r2: badge("R2"),
  options: ring(
    `<path d="M9 10h8M9 13h8M9 16h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>`,
  ),
  create: ring(
    `<path d="M13 8v10M10 11l3-3 3 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>`,
  ),
  ps: badge("PS"),
  mute: ring(
    `<rect x="10.5" y="7.5" width="5" height="8" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8.5 13a4.5 4.5 0 0 0 9 0M13 17.5v2" stroke="currentColor" stroke-width="1.4" fill="none" stroke-linecap="round"/>`,
  ),
};

/** Hint markup for a plain footer: [[glyph, label], ...]. */
export function hints(list) {
  return list.map(([g, label]) => `<span class="hint">${glyph[g] ?? ""}${label}</span>`).join("");
}

// ---------------------------------------------------------------------------------------------
// Tile artwork. Each tile is a squircle with a gradient ground (from CSS) and an illustration.
// Gradient ids are prefixed per tile so they never collide.

const svg = (id, defs, body) =>
  `<svg viewBox="0 0 100 100" aria-hidden="true" class="art art-${id}"><defs>${defs}<filter id="${id}-sh" x="-30%" y="-30%" width="160%" height="160%"><feDropShadow dx="0" dy="2.5" stdDeviation="2.6" flood-color="#000" flood-opacity="0.32"/></filter></defs><g filter="url(#${id}-sh)">${body}</g></svg>`;

const lin = (id, a, b, x2 = 0, y2 = 1) =>
  `<linearGradient id="${id}" x1="0" y1="0" x2="${x2}" y2="${y2}"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`;

function star(cx, cy, ro, ri, n, twist = 0) {
  const pts = [];
  for (let k = 0; k < n * 2; k++) {
    const r = k % 2 ? ri : ro * (k % 4 === 0 ? 1 : 0.82);
    const a = (k / (n * 2)) * Math.PI * 2 + twist;
    pts.push(`${(cx + Math.sin(a) * r).toFixed(1)},${(cy - Math.cos(a) * r).toFixed(1)}`);
  }
  return pts.join(" ");
}

const sole = `<ellipse cx="0" cy="-9" rx="8.6" ry="13.5"/><ellipse cx="0" cy="13.5" rx="6.6" ry="7.4"/>`;

export const art = {
  footsteps: {
    ground: ["#e0a15c", "#6a3916"],
    svg: svg(
      "fs",
      lin("fs-g", "#fffaf0", "#f3cf9c"),
      `<g fill="url(#fs-g)"><g class="step a" transform="translate(37 60) rotate(-14)">${sole}</g><g class="step b" transform="translate(63 37) rotate(8)">${sole}</g></g>`,
    ),
  },
  rain: {
    ground: ["#3d8cff", "#0b2462"],
    svg: svg(
      "rn",
      lin("rn-c", "#ffffff", "#cfe0ff") + lin("rn-d", "#e4f0ff", "#7fb4ff"),
      `<path d="M29 58c-7.2 0-12.5-5.3-12.5-12S21.8 34 28.8 34C30.4 25 38 19 47 19c9.6 0 17.4 6.9 18.6 16 6.8.4 12 5.6 12 12.1S72.3 58 65.6 58z" fill="url(#rn-c)"/><g stroke="url(#rn-d)" stroke-width="4.2" stroke-linecap="round" class="drops"><path d="M35 66l-3.5 9"/><path d="M50 66l-3.5 9"/><path d="M65 66l-3.5 9"/><path d="M42.5 77l-2.5 6.5"/><path d="M57.5 77l-2.5 6.5"/></g>`,
    ),
  },
  firearms: {
    ground: ["#ff4d61", "#5c0c1b"],
    svg: svg(
      "fa",
      lin("fa-g", "#ffffff", "#ffd0d6"),
      `<g stroke="url(#fa-g)" fill="none" stroke-linecap="round"><circle cx="50" cy="50" r="22" stroke-width="5.5"/><path d="M50 16v14M50 70v14M16 50h14M70 50h14" stroke-width="5.5"/></g><circle cx="50" cy="50" r="5" fill="#fff" class="pip"/>`,
    ),
  },
  explosions: {
    ground: ["#ffb648", "#a8290b"],
    svg: svg(
      "ex",
      `<radialGradient id="ex-g" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#ffffff"/><stop offset="0.45" stop-color="#fff1b8"/><stop offset="1" stop-color="#ffc04d"/></radialGradient>`,
      `<circle cx="50" cy="50" r="34" fill="none" stroke="#fff3d6" stroke-opacity="0.45" stroke-width="2.5" class="shock"/><polygon points="${star(50, 50, 31, 13, 10)}" fill="url(#ex-g)" class="burst"/>`,
    ),
  },
  vehicle: {
    ground: ["#25dcc4", "#06474b"],
    svg: svg(
      "vh",
      lin("vh-g", "#ffffff", "#c9fff6", 1, 0),
      `<path d="M22.6 70A31 31 0 1 1 77.4 70" fill="none" stroke="#ffffff" stroke-opacity="0.28" stroke-width="7" stroke-linecap="round"/><path d="M22.6 70A31 31 0 0 1 62 23.4" fill="none" stroke="url(#vh-g)" stroke-width="7" stroke-linecap="round"/><g class="needle"><path d="M50 52L68 34" stroke="#fff" stroke-width="4.5" stroke-linecap="round"/></g><circle cx="50" cy="52" r="6" fill="#fff"/>`,
    ),
  },
  heartbeat: {
    ground: ["#ff6690", "#6e0f2d"],
    svg: svg(
      "hb",
      lin("hb-g", "#ffffff", "#ffd3df"),
      `<path class="heart" d="M50 80C22 61 15 45 22.5 33.5 30 22 43.5 23.5 50 34.5 56.5 23.5 70 22 77.5 33.5 85 45 78 61 50 80z" fill="url(#hb-g)"/><path d="M14 52h20l5-10 7 21 6-27 5 16h29" fill="none" stroke="#ff4f7d" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>`,
    ),
  },
  triggers: {
    ground: ["#9a85ff", "#2b1a7a"],
    svg: svg(
      "tr",
      lin("tr-g", "#ffffff", "#ddd5ff"),
      `<g fill="none" stroke="#ffffff" stroke-linecap="round" class="waves"><path d="M30 34a24 24 0 0 0 0 32" stroke-opacity="0.35" stroke-width="3.5"/><path d="M22 27a34 34 0 0 0 0 46" stroke-opacity="0.2" stroke-width="3.5"/></g><path class="blade" d="M44 18h12c12 0 19 8 19 19v4c0 20-13 36-31 41l-4-10c11-5 17-15 17-28v-5c0-6-3-9-8-9h-5z" fill="url(#tr-g)"/>`,
    ),
  },
  light: {
    ground: ["#2b2b36", "#09090d"],
    svg: svg(
      "lt",
      `<linearGradient id="lt-g" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#ff5470"/><stop offset="0.2" stop-color="#ffb648"/><stop offset="0.4" stop-color="#ffe95c"/><stop offset="0.6" stop-color="#43e0b5"/><stop offset="0.8" stop-color="#4d8bff"/><stop offset="1" stop-color="#b26bff"/></linearGradient><filter id="lt-b" x="-20%" y="-200%" width="140%" height="500%"><feGaussianBlur stdDeviation="5"/></filter>`,
      `<rect x="16" y="44" width="68" height="12" rx="6" fill="url(#lt-g)" filter="url(#lt-b)" opacity="0.9" class="glow"/><rect x="16" y="44" width="68" height="12" rx="6" fill="url(#lt-g)"/><rect x="18" y="45.5" width="64" height="3.5" rx="1.75" fill="#fff" opacity="0.55"/>`,
    ),
  },
  motion: {
    ground: ["#4fc8ff", "#0b3a78"],
    svg: svg(
      "mo",
      lin("mo-g", "#ffffff", "#d3f0ff"),
      `<g fill="none" stroke="url(#mo-g)" stroke-width="4" class="gimbal"><ellipse cx="50" cy="50" rx="31" ry="12"/><ellipse cx="50" cy="50" rx="12" ry="31"/><ellipse cx="50" cy="50" rx="31" ry="12" transform="rotate(60 50 50)" stroke-opacity="0.55"/></g><circle cx="50" cy="50" r="8" fill="#fff"/>`,
    ),
  },
  tones: {
    ground: ["#6b95ff", "#1a2380"],
    svg: svg(
      "tn",
      lin("tn-g", "#d6e3ff", "#ffffff", 1, 0),
      `<path d="M12 50c6-22 13-22 19 0s13 22 19 0 13-22 19 0 13 22 19 0" fill="none" stroke="#ffffff" stroke-opacity="0.25" stroke-width="3" transform="translate(0 0) scale(1 0.55) translate(0 41)"/><path class="wave" d="M12 50c6-22 13-22 19 0s13 22 19 0 13-22 19 0 13 22 19 0" fill="none" stroke="url(#tn-g)" stroke-width="5.5" stroke-linecap="round"/>`,
    ),
  },
  measure: {
    ground: ["#8592a0", "#1d232a"],
    svg: svg(
      "ms",
      lin("ms-g", "#ffffff", "#dfe6ee"),
      `<g stroke="#fff" stroke-linecap="round">${Array.from({ length: 11 }, (_, k) => {
        const a = (-120 + k * 24) * (Math.PI / 180);
        const r0 = k % 5 === 0 ? 24 : 27;
        return `<path d="M${(50 + Math.sin(a) * r0).toFixed(1)} ${(58 - Math.cos(a) * r0).toFixed(1)}L${(50 + Math.sin(a) * 32).toFixed(1)} ${(58 - Math.cos(a) * 32).toFixed(1)}" stroke-width="${k % 5 === 0 ? 3.6 : 2.4}" stroke-opacity="${k % 5 === 0 ? 1 : 0.6}"/>`;
      }).join(
        "",
      )}</g><g class="needle"><path d="M50 58L63 36" stroke="url(#ms-g)" stroke-width="4.5" stroke-linecap="round"/></g><circle cx="50" cy="58" r="5.5" fill="#fff"/>`,
    ),
  },
};
