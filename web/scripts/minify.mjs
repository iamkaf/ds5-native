import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { minifySync } from "oxc-minify";

export async function minify(src, dst) {
  const { code, errors } = minifySync(src.pathname, await readFile(src, "utf8"), {
    compress: true,
    mangle: true,
  });
  if (errors.length) throw new Error(`${src.pathname}: ${errors[0].message}`);
  await writeFile(dst, code);
}

// import.meta.main only exists from Node 24.2; compare paths so earlier versions run too.
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const src = new URL("../src/index.js", import.meta.url);
  await minify(src, new URL("index.min.js", src));
}
