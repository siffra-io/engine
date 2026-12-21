// Builds the package: the engine's wasm without custom sections (the function
// names only a debugger reads), then the client's JavaScript and types.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';

const engine = new URL('../../engine/', import.meta.url);
const dist = new URL('../dist/', import.meta.url);

/** A wasm file without its custom sections (id 0). */
function withoutCustomSections(wasm) {
  const kept = [wasm.subarray(0, 8)];
  let at = 8;
  while (at < wasm.length) {
    const start = at;
    const id = wasm[at++];
    let size = 0;
    let shift = 0;
    for (;;) {
      const byte = wasm[at++] ?? 0;
      size += (byte & 0x7f) * 2 ** shift;
      shift += 7;
      if (byte < 0x80) break;
    }
    at += size;
    if (id !== 0) kept.push(wasm.subarray(start, at));
  }
  if (at !== wasm.length) throw new Error('build: the wasm file ends inside a section');
  return Buffer.concat(kept);
}

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist, { recursive: true });
execFileSync('cargo', ['build', '--release', '--target', 'wasm32-unknown-unknown', '--lib'], {
  cwd: engine,
  stdio: 'inherit',
});
const built = new URL('target/wasm32-unknown-unknown/release/siffra_engine.wasm', engine);
writeFileSync(new URL('siffra_engine.wasm', dist), withoutCustomSections(readFileSync(built)));
execFileSync('npx', ['tsc', '-p', 'tsconfig.build.json'], { cwd: new URL('..', import.meta.url), stdio: 'inherit' });
