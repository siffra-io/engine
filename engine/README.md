# siffra-engine

Siffra's document and calculation engine, in Rust. It owns a workbook
(sheets of blocks: Grids, Tables, Lists and other values, with names,
styles, validation rules and comments), compiles and recalculates its
formulas, keeps undo records, and reads and writes `.grid` files. It never
formats or draws: it answers machine data and the app turns it into UI.

The app talks to the engine in bytes: one request in, one answer out, and
nothing unasked (R110–R113, `src/wire/`). In the browser the engine runs as
WebAssembly in a Web Worker; natively, `Engine::answer` takes the same bytes.

[SPEC.md](SPEC.md) is the contract. Every rule has a number (P for
principles, R for rules) and the code cites them. Formula behaviour is in
[FORMULAS.md](../FORMULAS.md); the wire and file formats are in
[docs](../docs). Functions that aren't built yet return their
first argument (R59a).

## Source layout

| Folder | What it holds |
| --- | --- |
| `src/value/` | Values (R20): literals, Objects, Lists, Arrays, Tables, slots. |
| `src/grid/` | Grids in column slices (R70–R73), lines and their sizes, 32-row summaries. |
| `src/references/` | Addresses, references and their display text (R40–R46), lookups, shifts on insert and delete. |
| `src/document/` | The document: blocks, names, sheets, comments, locks, transactions and undo records (R100–R107). |
| `src/formulas/` | The formula parser and compiler (R55–R57), the evaluator, and every function (`formula_functions/`). |
| `src/graph/` | The dependency graph (R135). |
| `src/calc/` | Recalculation: order, marks, spills, slices and the time guard (R80–R90, R186, R187). |
| `src/styles/` | Styles, number format shapes and validation rules (R60–R67). |
| `src/file/` | The `.grid` file: write, read, upgrade, dump. |
| `src/wire/` | The byte language between app and engine. |
| `src/entry.rs` | The wasm exports. |
| `src/tests/` | Unit and property tests. |

## Build and test

You need stable Rust and, for the browser build, the `wasm32-unknown-unknown`
target.

```sh
cargo test                                      # rules, drift check, clean-room check
cargo test --features thread-safe               # the desktop build that can share a document across threads (R132)
cargo build --release --target wasm32-unknown-unknown --lib
```

Longer property tests, each set by an environment variable:

```sh
UNDO_FUZZ=20000 cargo test --release undo_fuzz        # undo and redo
UNDO_STACK=20000 cargo test --release undo_stack      # undo stacks driven like an app's, out of order too
GRAPH_FUZZ=100000 cargo test --release graph_fuzz     # the graph against a plain scan and a full rebuild
RULE_FUZZ=3000 cargo test --release rule_shift_fuzz   # validation rules through line inserts and deletes
LAZY_FUZZ=60000 cargo test --release lazy_fuzz        # line shifts read lazily against the eager rewrite
WIRE_FUZZ=300 WIRE_DECODE=300000 cargo test --release wire_fuzz  # wire round trips and the decoder
```

Benchmarks are in `benches/` behind the `bench` feature, for example
`cargo bench --features bench --bench recalc`. They run locally only, never
in CI.

Two tests keep the crate honest:

- `tests/p4_drift.rs` (P4, nothing undeclared): the code's kinds, error kinds
  and commands match SPEC.md, every type is a command or listed as not one,
  type names are unique, there is no `macro_rules!`, every `unspecified`
  answer has an open question, and every public export is used.
- `tests/p5_clean_room.rs` (P5): `engine/` copied alone into an empty
  directory still builds; no manifest has a path or git dependency; no
  source includes a file outside the crate; no statics or thread locals
  (R131).

Every public item is documented (`#![deny(missing_docs)]`), and every
`unsafe` block says why it is sound (`clippy::undocumented_unsafe_blocks`).

## Dependencies

`regex-automata` and `regex-syntax` for the REGEX functions, `unicase` for
Unicode case folding (R87), `unicode-segmentation` for grapheme boundaries,
and `miniz_oxide` for the file's deflate (pure Rust).

## The `.grid` file (R192–R202)

`save` writes the document as a `.grid` file (`src/file/`): a `GRID` header
and version (0.x until 1.0), then chunks with flags (must-understand,
derived, safe-to-copy), deflate and a CRC-32 each. Grid cells go in column
lanes, and each distinct formula text is written once (`FMLA`). With results
asked for, a derived `RSLT` chunk holds each formula's result, stamped with
the file's chunks and the engine build; `open` uses it for first paint only
and drops it when the stamp isn't its own. `open` builds a fresh document
through the same checks an edit goes through (anything refused is
`damaged_file`), keeps the parts it doesn't know, and an unedited save writes
the file's own chunks back unchanged (R197). Looks and validation objects
nothing uses are left out; ids and counters are kept.

Tests: `src/tests/file_format.rs` (round trips, compaction, results, damage,
the newer-minor drill, a random round trip over line shifts, copies, moves,
looks and rules) and `src/tests/file_golden.rs` (the golden files in
`tests/files/<version>/`, each with its description; every version from
the first public beta version, 0.6, keeps its folder for good, and a new
version's files are written with `GRID_GOLDEN_WRITE=1 cargo test
file_golden`) and `src/tests/file_upgrade.rs` (the upgrade chain's drill).
A file a public beta version wrote is upgraded when it opens, one step
per format change (`src/file/upgrade.rs`, R231): a format change adds one
to the minor version and its step to the chain, and the tests fail until
it does. `cargo run --manifest-path ../tools/grid-dump/Cargo.toml -- <file>`
prints a file. `cargo bench --features bench --bench file` measures sizes and save/open
times on the fixtures and the Excel corpus (`-- --runs N`).

## In the browser

`cargo build --release --target wasm32-unknown-unknown --lib` builds
`target/wasm32-unknown-unknown/release/siffra_engine.wasm`; the npm package
(`../js`, `pnpm build`) ships it without its custom sections.
It imports `env.now()` (the page's clock in milliseconds, for the time budget,
R90) and `env.format` with `env.format_read` (the page's formatter, for TEXT
and FIXED, R238: the first answers the length of a value's text in a format
code, or -1 when the code is not a format; the second writes that text into
the module's memory). Neither import calls back into the module. It exports
`memory` and:

- `engine_new() -> engine`: a new engine over an empty document with every
  function shape. One document per engine; keep the handle.
- `engine_answer(engine, request, len, answer_len) -> answer`: answers one
  request's bytes (R110–R112). It writes the answer's length as 4 bytes at
  `answer_len` and gives the answer's address.
- `alloc(len) -> ptr` and `dealloc(ptr, len)`: memory for a request, and for
  freeing a request, an answer or the 4 bytes for `answer_len`.
- `engine_free(engine)`.

```js
const { instance } = await WebAssembly.instantiate(bytes, { env: { now: () => performance.now() } });
const x = instance.exports;
const engine = x.engine_new();
const at = x.alloc(request.length);
new Uint8Array(x.memory.buffer, at, request.length).set(request);
const lengthAt = x.alloc(4);
const answerAt = x.engine_answer(engine, at, request.length, lengthAt);
const length = new DataView(x.memory.buffer).getUint32(lengthAt, true);
const answer = new Uint8Array(x.memory.buffer, answerAt, length).slice();
x.dealloc(answerAt, length);
x.dealloc(at, request.length);
x.dealloc(lengthAt, 4);
```

Read `x.memory.buffer` again after every call: memory can grow and replace it.

## Licence

Apache License 2.0.
