// In web/, run npm run build:wasm && node scripts/size.mjs.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const [pkg] = JSON.parse(execFileSync("npm", ["pack", "--dry-run", "--json"]));
console.log(`${pkg.id} (bytes): ${pkg.size} packed, ${pkg.unpackedSize} unpacked`);
for (const { path } of pkg.files.filter((file) => /\.(js|wasm)$/.test(file.path))) {
  const data = readFileSync(path);
  const gzip = gzipSync(data, { level: 9 });
  const br = brotliCompressSync(data, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } });
  console.log(`${path}: ${data.length} raw, ${gzip.length} gzip, ${br.length} brotli`);
}
