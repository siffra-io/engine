// The playground: one Grid block, each cell an <input>. A focused cell shows what was typed; the others show the
// engine's answer. Everything goes through @siffralabs/engine's byte wire, the same way the Siffra app talks to it.
import { ERRORS, instantiateEngine, kind, newBlock, readReply, writeRequest } from './dist/index.js';

const ROWS = 12;
const COLUMNS = 6;
const letter = (c) => String.fromCharCode(64 + c);

const status = document.getElementById('status');
const table = document.getElementById('sheet');

const wasm = await (await fetch(new URL('./dist/siffra_engine.wasm', import.meta.url))).arrayBuffer();
const engine = await instantiateEngine(wasm);
let id = 0;
const send = (request) => readReply(engine.answer(writeRequest(request, ++id))).reply;

// Make one Grid block called Sheet.
const draft = newBlock(0);
const made = send({
  kind: 'apply',
  operations: [
    { op: 'add_block' },
    { op: 'rename_block', block: draft, name: 'Sheet' },
    { op: 'set_property', at: { root: { block: draft }, path: [{ key: 'data' }] }, slot: { value: { kind: 'emptyGrid' } } },
  ],
});
if (made.kind !== 'apply' || !made.result.ok) throw new Error('The engine could not make a block.');
const block = made.result.value.made[0].id;
const at = (r, c) => ({ root: { block }, path: [{ key: 'data' }, { cell: [r, c] }] });

/** What was typed, by "r,c". */
const typed = new Map();
const inputs = [];

function valueOf(text) {
  const t = text.trim();
  if (t === '') return { kind: 'empty' };
  if (/^(true|false)$/i.test(t)) return { kind: 'boolean', value: t.toLowerCase() === 'true' };
  const n = Number(t);
  if (Number.isFinite(n)) return { kind: 'number', value: n };
  return { kind: 'text', value: text };
}

function write(r, c, text) {
  typed.set(`${r},${c}`, text);
  const operation = text.trim().startsWith('=')
    ? { op: 'set_formula', at: at(r, c), text: text.trim() }
    : { op: 'set_value', at: at(r, c), value: valueOf(text) };
  const reply = send({ kind: 'apply', operations: [operation] });
  if (reply.kind === 'apply' && !reply.result.ok) status.textContent = `The engine said: ${reply.result.error}`;
  else status.textContent = 'Ready.';
  // Run any sliced recalculation to its end.
  while (reply.kind === 'apply' && reply.result.ok && !reply.result.value.changed.done) {
    const next = send({ kind: 'continue' });
    if (next.kind !== 'continue' || !next.result.ok || next.result.value.done) break;
  }
  show();
}

function shown(w, i) {
  const value = w.values[i];
  switch (w.kinds[i]) {
    case kind.number:
      return [String(Number(value.toPrecision(15))), 'number'];
    case kind.text:
      return [w.texts[value] ?? '', ''];
    case kind.boolean:
      return [value ? 'TRUE' : 'FALSE', ''];
    case kind.date:
    case kind.time:
    case kind.datetime:
    case kind.duration:
      return [String(value), 'number'];
    case kind.error:
      return [ERRORS[value - 1] ?? '#ERROR', 'error'];
    case kind.list:
    case kind.array:
    case kind.table:
    case kind.object: {
      // A container's seat holds its size (rows, then columns). A list stays whole in its cell unless SPILL spreads
      // it; a spill's own cell shows its first element.
      const first = spillFirst(w.positions[i]);
      if (first) return first;
      const size = new Uint32Array(w.values.buffer, w.values.byteOffset, w.values.length * 2);
      return [`[${size[2 * i]}×${size[2 * i + 1]}]`, ''];
    }
    default:
      return ['', ''];
  }
}

/** A spill's own cell, by its place in the window: its first element, read with a one-cell range. */
function spillFirst(place) {
  const r = Math.floor(place / COLUMNS) + 1;
  const c = (place % COLUMNS) + 1;
  const asked = send({ kind: 'ask', questions: [{ q: 'cellInfo', at: at(r, c) }] });
  const info = asked.kind === 'ask' && asked.answers[0]?.ok ? asked.answers[0].value.info : null;
  if (!info?.spill?.drawn) return null;
  const ref = `${letter(c)}${r}`;
  const read = send({ kind: 'ask', questions: [{ q: 'evaluate', text: `=${ref}:${ref}`, at: at(r, c) }] });
  const value = read.kind === 'ask' && read.answers[0]?.ok ? read.answers[0].value.value : null;
  return value?.kind === 'array' ? plain(value.cells[0]?.value) : null;
}

/** A value from an evaluate answer, written plainly. */
function plain(value) {
  switch (value?.kind) {
    case 'number':
      return [String(Number(value.value.toPrecision(15))), 'number'];
    case 'text':
      return [value.value, ''];
    case 'boolean':
      return [value.value ? 'TRUE' : 'FALSE', ''];
    case 'error':
      return [value.error, 'error'];
    default:
      return ['', ''];
  }
}

function show() {
  const asked = send({ kind: 'ask', questions: [{ q: 'window', block, rows: [1, ROWS], columns: [1, COLUMNS], lanes: 0 }] });
  if (asked.kind !== 'ask' || !asked.answers[0]?.ok) return;
  const w = asked.answers[0].value.window;
  const cells = new Map();
  w.positions.forEach((place, i) => cells.set(place, shown(w, i)));
  inputs.forEach((input, place) => {
    const [text, className] = cells.get(place) ?? ['', ''];
    input.parentElement.className = className;
    if (document.activeElement !== input) input.value = text;
  });
}

// The table: column letters, row numbers, one input per cell.
const head = table.createTHead().insertRow();
head.appendChild(document.createElement('th'));
for (let c = 1; c <= COLUMNS; c++) head.appendChild(document.createElement('th')).textContent = letter(c);
const body = table.createTBody();
for (let r = 1; r <= ROWS; r++) {
  const row = body.insertRow();
  row.appendChild(document.createElement('th')).textContent = String(r);
  for (let c = 1; c <= COLUMNS; c++) {
    const input = row.insertCell().appendChild(document.createElement('input'));
    input.setAttribute('aria-label', `${letter(c)}${r}`);
    input.addEventListener('focus', () => (input.value = typed.get(`${r},${c}`) ?? input.value));
    input.addEventListener('change', () => write(r, c, input.value));
    input.addEventListener('keydown', (event) => {
      if (event.key !== 'Enter') return;
      const below = inputs[r * COLUMNS + (c - 1)];
      (below ?? input).focus();
      if (!below) input.blur();
    });
    input.addEventListener('blur', show);
    inputs.push(input);
  }
}

// A few cells to start with.
[
  [1, 1, '3'],
  [2, 1, '5'],
  [3, 1, '8'],
  [4, 1, '=SUM(A1:A3)'],
  [1, 2, '=A1*2'],
  [1, 3, '=SPILL(SEQUENCE(3,2,10,10))'],
  [5, 1, '=SEQUENCE(2,3)'],
].forEach(([r, c, text]) => write(r, c, text));
status.textContent = 'Ready.';
