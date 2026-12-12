import { readFile, writeFile } from "node:fs/promises";
import { minifySync } from "oxc-minify";

export async function minify(src, dst) {
  const { code, errors } = minifySync(src.pathname, await readFile(src, "utf8"), {
    compress: true,
    mangle: true,
  });
  if (errors.length) throw new Error(`${src.pathname}: ${errors[0].message}`);
  await writeFile(dst, code);
}

if (import.meta.main) {
  const src = new URL("../src/index.js", import.meta.url);
  await minify(src, new URL("index.min.js", src));
}
