// Assembles the studio into dist/demo: the page, the package it imports, Three.js and assets.
// Every JavaScript file is minified on the way (oxc-minify); nothing is bundled.
import { cp, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { minifySync } from "oxc-minify";

const root = new URL("../", import.meta.url);
const out = new URL("dist/demo/", root);
const copy = async (from, to) => {
  const src = new URL(from, root);
  const dst = new URL(to, out);
  if (!from.endsWith(".js")) return cp(src, dst, { recursive: true });
  const { code, errors } = minifySync(from, await readFile(src, "utf8"), {
    compress: true,
    mangle: true,
  });
  if (errors.length) throw new Error(`${from}: ${errors[0].message}`);
  await mkdir(new URL(".", dst), { recursive: true });
  await writeFile(dst, code);
};

await rm(new URL("dist/", root), { recursive: true, force: true });
await mkdir(out, { recursive: true });
for (const f of await readdir(new URL("demo/", root))) {
  if (/\.(html|css|js)$/.test(f)) await copy(`demo/${f}`, f);
}
await copy("demo/assets/", "assets/");
for (const f of ["index.js", "ds5native.wasm"]) await copy(`src/${f}`, `lib/${f}`);

const inter = "node_modules/@fontsource-variable/inter/";
await copy(`${inter}files/inter-latin-opsz-normal.woff2`, "vendor/inter/inter.woff2");
await copy(`${inter}LICENSE`, "vendor/inter/LICENSE");

const three = "node_modules/three/";
await copy(`${three}build/three.module.js`, "vendor/three/three.module.js");
await copy(`${three}build/three.core.js`, "vendor/three/three.core.js");
await copy(`${three}LICENSE`, "vendor/three/LICENSE");
for (const f of [
  "loaders/GLTFLoader.js",
  "loaders/DRACOLoader.js",
  "utils/BufferGeometryUtils.js",
  "utils/SkeletonUtils.js",
  "environments/RoomEnvironment.js",
  "postprocessing/EffectComposer.js",
  "postprocessing/RenderPass.js",
  "postprocessing/ShaderPass.js",
  "postprocessing/MaskPass.js",
  "postprocessing/Pass.js",
  "postprocessing/UnrealBloomPass.js",
  "postprocessing/OutputPass.js",
  "shaders/CopyShader.js",
  "shaders/LuminosityHighPassShader.js",
  "shaders/OutputShader.js",
]) {
  await copy(`${three}examples/jsm/${f}`, `vendor/three/addons/${f}`);
}
// The Draco decoder: already minified; the wrapper is a classic script, so copy it as is.
for (const f of ["draco_decoder.wasm", "draco_wasm_wrapper.js"]) {
  await cp(
    new URL(`${three}examples/jsm/libs/draco/${f}`, root),
    new URL(`vendor/three/draco/${f}`, out),
  );
}
console.log(new URL(out).pathname);
