# Siffra engine

[![check](https://github.com/siffra-io/engine/actions/workflows/check.yml/badge.svg)](https://github.com/siffra-io/engine/actions/workflows/check.yml)
[![npm](https://img.shields.io/npm/v/@siffralabs/engine)](https://www.npmjs.com/package/@siffralabs/engine)
[![licence](https://img.shields.io/badge/licence-Apache%202.0-blue)](LICENSE)

The document and calculation engine behind [Siffra](https://siffra.io), a
spreadsheet canvas: blocks of cells, tables and notes placed freely on a
board. It is written in Rust and runs natively or as WebAssembly in a
browser worker.

> **Beta.** The engine's API and its wire format may still change between
> releases. Files written by a public beta version open in every later one.

**Try it** in the [playground](https://siffra-io.github.io/engine/): a small
sheet in a plain web page, with the engine running as WebAssembly in the page.

## Quick start

```sh
npm install @siffralabs/engine
```

```js
import { readFile } from 'node:fs/promises';
import { createSheet } from '@siffralabs/engine';

const sheet = await createSheet(await readFile(new URL(import.meta.resolve('@siffralabs/engine/siffra_engine.wasm'))));
sheet.set('A1', 21);
sheet.set('A2', '=A1*2');
console.log(sheet.get('A2')); // 42
```

`createSheet` is experimental and may change between 0.x releases. In a
browser, `fetch` the `.wasm` instead and run the engine in a Web Worker:
every call answers synchronously. `createSheet` covers one sheet of cells;
the rest of the engine (blocks, tables, lists, undo, the `.grid` file) is in
the wire messages, see [js/README.md](js/README.md).

## Speed

Measured natively on one core of a 2.3 GHz cloud Xeon, median of several
runs. Run them yourself with `cargo bench --features bench --bench <name>`
in `engine/`.

| Work | Time | Bench |
| --- | --- | --- |
| 10,000 running totals (each row sums every row above it), full calculation | 31 ms | `recalc` |
| The same, after editing the last value | 0.04 ms | `recalc` |
| 10,000 exact lookups into 100,000 keys, full calculation | 82 ms | `lookup` |
| `MAP` over 10,000 items | 4.8 ms | `lambda` |
| A function calling itself 10,000 deep | 6.5 ms | `lambda` |
| Reading 1,000 rows × 20 columns for drawing, as bytes | 8.7 ms | `window` |

The WebAssembly build is 4.6 MB, 1.4 MB gzipped.

## What is here

| Folder | What it is |
| --- | --- |
| `engine/` | The engine (`siffra-engine`): the document model, the formula compiler, the dependency graph and recalculation, the `.grid` file. [engine/SPEC.md](engine/SPEC.md) is its contract. |
| `js/` | [`@siffralabs/engine`](js/README.md): the WebAssembly build and the JavaScript client that talks to it in bytes. |
| `playground/` | The playground page. |
| `importer/` | Turns Excel workbooks (`.xlsx`, `.xls`) into `.grid` workbooks. The engine itself never reads Excel files. |
| `tools/grid-dump/` | Prints what is inside a `.grid` file. |
| `tools/wire-fixtures/` | Writes the byte fixtures that pin the wire format. |
| `tools/private-scan/` | The check that keeps keys, private paths and private names out of the repository. |
| `docs/` | The `.grid` file format and the wire format. |
| `FORMULAS.md` | How every formula function behaves. |

## Build and test

You need [rustup](https://rustup.rs), which installs the Rust version and the
`wasm32-unknown-unknown` target that `rust-toolchain.toml` names. The JavaScript
client needs Node 22 and pnpm.

```sh
cd engine
cargo test
cargo build --release --target wasm32-unknown-unknown --lib
```

Import an Excel file:

```sh
cargo run --release --manifest-path importer/Cargo.toml -- book.xlsx book.grid
```

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md),
and [SECURITY.md](SECURITY.md) for reporting a vulnerability.

## Licence

Apache License 2.0. See [LICENSE](LICENSE).
