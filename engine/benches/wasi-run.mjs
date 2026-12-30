/* global process, WebAssembly, performance */
// Runs the scaling runner's wasm build (wasm32-wasip1) once under Node's WASI,
// for the runner's `--wasm` children:
//   node wasi-run.mjs <scaling.wasm> one <source> <n> <actions>
// The whole file system is opened at `/`, so fixture paths read as they are.
// fd_write is our own: Node 22's fast-call fd_write can start a GC inside the
// call and crash (seen in uvwasi_fd_write -> ReportExternalMemoryPressure).
import { readFileSync, writeSync } from 'node:fs';
import { WASI } from 'node:wasi';

const [file, ...args] = process.argv.slice(2);
const wasi = new WASI({
  version: 'preview1',
  args: ['scaling', ...args],
  env: {},
  preopens: { '/': '/' },
  returnOnExit: true,
});
const module = await WebAssembly.compile(readFileSync(file));
const imports = wasi.getImportObject();
// The engine's wasm entry asks the page for its clock (`entry.rs`), and for
// number formats, which no source here uses.
const unused = () => {
  throw new Error('no number formats in this runner');
};
imports.env = { now: () => performance.now(), format: unused, format_read: unused };
let memory;
imports.wasi_snapshot_preview1.fd_write = (fd, signedIovs, count, signedWritten) => {
  // Wasm hands addresses over signed: past 2 GB they arrive below zero.
  const iovs = signedIovs >>> 0;
  const written = signedWritten >>> 0;
  const view = new DataView(memory.buffer);
  let total = 0;
  for (let i = 0; i < count; i++) {
    const ptr = view.getUint32(iovs + 8 * i, true);
    const len = view.getUint32(iovs + 8 * i + 4, true);
    if (len > 0) writeSync(fd, new Uint8Array(memory.buffer, ptr, len));
    total += len;
  }
  view.setUint32(written, total, true);
  return 0;
};
const instance = await WebAssembly.instantiate(module, imports);
memory = instance.exports.memory;
process.exitCode = wasi.start(instance);
