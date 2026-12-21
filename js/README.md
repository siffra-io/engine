# @siffralabs/engine

Siffra's spreadsheet engine for JavaScript: the WebAssembly engine and the
client that talks to it in bytes (R110–R113 in the engine's
[SPEC.md](https://github.com/siffra-io/engine/blob/main/engine/SPEC.md)).

## A sheet

> **Experimental.** `createSheet` may change between 0.x releases.

```js
import { readFile } from 'node:fs/promises';
import { createSheet } from '@siffralabs/engine';

const sheet = await createSheet(await readFile(new URL(import.meta.resolve('@siffralabs/engine/siffra_engine.wasm'))));
sheet.set('A1', 21);
sheet.set('A2', '=A1*2');
sheet.get('A2'); // 42
sheet.evaluate('SUM(A1:A2)'); // 63
```

`set` takes a number, text, `true`/`false`, `null` to clear, or a formula
(text that starts with `=`). `get` answers plain JavaScript: an error is
`{ error: '#DIV/0!' }` and a list or an array is rows of values.

## The whole engine

`createSheet` covers one Grid of cells. Everything else the engine does
(blocks, tables, lists, names, undo, the `.grid` file) goes through the wire
messages: `writeRequest` writes a request's bytes, `engine.answer` answers
them, `readReply` reads the answer.

```ts
import { instantiateEngine, writeRequest, readReply } from '@siffralabs/engine';

const engine = await instantiateEngine(await (await fetch(wasmUrl)).arrayBuffer(), {
  now: () => performance.now(),
  // Optional: the number formatter TEXT and FIXED use.
  format: (code, kind, value, text, now, fromCell) => null,
});
const { reply } = readReply(engine.answer(writeRequest({ kind: 'ask', questions: [{ q: 'outline' }] }, 1)));
```

Run the engine in a Web Worker in a browser: every call answers
synchronously.

- `src/sheet.ts`: `createSheet`.
- `src/engine.ts`: makes an engine from the `.wasm` and the host's clock and
  formatter.
- `src/wire/`: writes requests and reads answers. `fixtures.test.ts` checks it
  byte for byte against the engine's own encoder.

Apache License 2.0.
