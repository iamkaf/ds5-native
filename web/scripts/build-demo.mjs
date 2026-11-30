// Assembles the demo into dist/demo: the page plus the package it imports.
import { cp, mkdir, rm } from "node:fs/promises";

const root = new URL("../", import.meta.url);
const out = new URL("dist/demo/", root);
await rm(new URL("dist/", root), { recursive: true, force: true });
await mkdir(new URL("lib/", out), { recursive: true });
for (const f of ["index.html", "style.css", "demo.js"]) {
  await cp(new URL(`demo/${f}`, root), new URL(f, out));
}
for (const f of ["index.js", "ds5native.wasm"]) {
  await cp(new URL(`src/${f}`, root), new URL(`lib/${f}`, out));
}
console.log(new URL(out).pathname);
