/**
 * The shortest way to the engine: one Grid block called Sheet, read and written by A1 references. Everything goes
 * through the byte wire, as the Siffra app does; reach for `Engine.answer` and the wire messages for the rest.
 *
 * Experimental: while the package is 0.x this helper may change between releases. It is a thin wrapper on the
 * client and adds no engine behaviour.
 */
import { instantiateEngine, type Engine, type Host } from './engine.ts';
import { newBlock } from './wire/codes.ts';
import { readReply, writeRequest, type Reply, type Request } from './wire/messages.ts';
import type { Address, Value } from './wire/values.ts';

/**
 * A cell's value as plain JavaScript. A list or an array is rows of values, an error is its text, like `#DIV/0!`, a date
 * is days and a time or duration milliseconds (R88). An Object is two rows, its names then its values; a Table is
 * its field names, then its rows.
 */
export type Plain = number | string | boolean | null | { readonly error: string } | readonly (readonly Plain[])[];

/** One sheet on its own engine. */
export interface Sheet {
  /** Writes a cell, like `set('A1', 42)` or `set('B1', '=A1*2')`. Text that starts with `=` is a formula. */
  set(ref: string, input: number | string | boolean | null): void;
  /** A cell's value, like `get('B1')`. */
  get(ref: string): Plain;
  /** Works out a formula without writing it, as if it stood in A1. */
  evaluate(formula: string): Plain;
  /** The engine underneath, for the wire messages the sheet doesn't cover. */
  readonly engine: Engine;
}

/** "B12" as [row, column], from 1. */
function cellOf(ref: string): readonly [number, number] {
  const match = /^\$?([A-Za-z]{1,3})\$?([1-9][0-9]*)$/.exec(ref.trim());
  if (!match) throw new Error(`Not a cell reference: ${ref}`);
  let column = 0;
  for (const letter of (match[1] ?? '').toUpperCase()) column = column * 26 + letter.charCodeAt(0) - 64;
  return [Number(match[2]), column];
}

function plain(value: Value): Plain {
  switch (value.kind) {
    case 'empty':
      return null;
    case 'error':
      return { error: value.error };
    case 'list':
      return value.items.map((item) => [plain(item)]);
    case 'array': {
      const rows: Plain[][] = Array.from({ length: value.rows }, () => Array<Plain>(value.columns).fill(null));
      for (const cell of value.cells) {
        const row = rows[cell.row - 1];
        if (row) row[cell.col - 1] = plain(cell.value);
      }
      return rows;
    }
    case 'number':
    case 'text':
    case 'boolean':
      return value.value;
    case 'date':
      return value.days;
    case 'time':
    case 'datetime':
    case 'duration':
      return value.ms;
    case 'object':
      return [value.entries.map(([key]) => key), value.entries.map(([, item]) => plain(item))];
    case 'table':
      return [value.fields.map((field) => field.name), ...value.rows.map((row) => row.map(plain))];
    default:
      return null;
  }
}

/** Makes a sheet from the engine's `.wasm` bytes or compiled module. */
export async function createSheet(source: BufferSource | WebAssembly.Module, host?: Host): Promise<Sheet> {
  const engine = await instantiateEngine(source, host);
  let id = 0;
  const send = (request: Request): Reply => readReply(engine.answer(writeRequest(request, ++id))).reply;
  const draft = newBlock(0);
  const made = send({
    kind: 'apply',
    operations: [
      { op: 'add_block' },
      { op: 'rename_block', block: draft, name: 'Sheet' },
      {
        op: 'set_property',
        at: { root: { block: draft }, path: [{ key: 'data' }] },
        slot: { value: { kind: 'emptyGrid' } },
      },
    ],
  });
  if (made.kind !== 'apply' || !made.result.ok) throw new Error('The engine could not make the sheet.');
  const block = made.result.value.made[0]?.id;
  if (block === undefined) throw new Error('The engine made no block.');
  const at = (ref: string): Address => ({ root: { block }, path: [{ key: 'data' }, { cell: cellOf(ref) }] });
  const finish = (reply: Reply): void => {
    if (reply.kind === 'apply' && !reply.result.ok)
      throw new Error(`The engine refused: ${reply.result.refused.error}`);
    // A long recalculation runs in slices only when a budget is set; run any to the end.
    let done = reply.kind !== 'apply' || !reply.result.ok || reply.result.value.changed.done;
    while (!done) {
      const next = send({ kind: 'continue' });
      done = next.kind !== 'continue' || !next.result.ok || next.result.value.done;
    }
  };
  const evaluate = (formula: string, where: string): Plain => {
    const reply = send({ kind: 'ask', questions: [{ q: 'evaluate', text: formula, at: at(where) }] });
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'evaluate') throw new Error(`The engine could not work out ${formula}`);
    return plain(answer.value.value);
  };
  return {
    engine,
    set(ref, input) {
      if (typeof input === 'string' && input.trim().startsWith('=')) {
        finish(send({ kind: 'apply', operations: [{ op: 'set_formula', at: at(ref), text: input.trim() }] }));
        return;
      }
      const value: Value =
        input === null || input === ''
          ? { kind: 'empty' }
          : typeof input === 'number'
            ? { kind: 'number', value: input }
            : typeof input === 'boolean'
              ? { kind: 'boolean', value: input }
              : { kind: 'text', value: input };
      finish(send({ kind: 'apply', operations: [{ op: 'set_value', at: at(ref), value }] }));
    },
    get(ref) {
      cellOf(ref);
      return evaluate(`=${ref}`, ref);
    },
    evaluate(formula) {
      return evaluate(formula.trim().startsWith('=') ? formula : `=${formula}`, 'A1');
    },
  };
}
