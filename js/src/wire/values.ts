/**
 * R111: one value (a kind byte and its payload) and the one reference shape.
 * Positions are as they travel: counted from 1 (R44).
 */
import type { ByteReader, ByteWriter } from './bytes.ts';
import { WireError } from './bytes.ts';
import { ERRORS, kind, type FormulaError } from './codes.ts';

/** the value kinds a reason can say it received, in wire order from 1. */
export const VALUE_KINDS = ['empty', 'literal', 'error', 'object', 'list', 'array', 'table', 'grid'] as const;
export type ValueKindName = (typeof VALUE_KINDS)[number];

/**
 * R141: an error's reason: a code, the function that set it, the argument
 * (from 1, 0 for none), up to four plain values, and the kind of value it
 * received.
 */
export interface ErrorReason {
  readonly code: string;
  readonly fn: string | null;
  readonly argument: number;
  readonly values: readonly Value[];
  readonly received: ValueKindName | null;
}

/** Where a reference starts: a block (8-byte id) or a named item. */
export type Root = { readonly block: bigint } | { readonly name: number };

/** One step of a path (R111). Positions count from 1. */
export type Step =
  | { readonly key: string }
  | { readonly item: number }
  | { readonly element: readonly [number, number] }
  | { readonly cell: readonly [number, number] }
  | { readonly field: number; readonly row: number };

export interface Address {
  readonly root: Root;
  readonly path: readonly Step[];
}

/**
 * How a reference ends (R111): 0 a slot, 1 a range's last position, 2 a
 * range open to the end of its line (0 parts), 3 a spill (`B3#`), 4 an
 * element range with its axes byte, 5 a range of Table fields (R235): its
 * last field's id and its last row, 0 when it runs to the end; 6 a list of
 * Table fields (R236): its last row, 0 when it runs to the end, then its
 * pieces in the written order, each a field twice or the two ends of a range
 * of fields. The steps end at the first piece's first field. Parts are the
 * last step's numbers.
 */
export type RangeEnd =
  | { readonly byte: 0 }
  | { readonly byte: 1 | 2; readonly parts: readonly number[] }
  | { readonly byte: 3 }
  | { readonly byte: 4; readonly axes: number; readonly parts: readonly [number, number] }
  | { readonly byte: 5; readonly field: number; readonly row: number }
  | {
      readonly byte: 6;
      readonly row: number;
      readonly pieces: readonly { readonly first: number; readonly last: number }[];
    };

export interface Reference extends Address {
  readonly end: RangeEnd;
}

/** R239: a calculated field's id and its formula's text. */
export interface FieldFormula {
  readonly field: number;
  readonly text: string;
}

/** A value as it travels (R111). A slot inside a container may be a formula's text. */
export type Value =
  | { readonly kind: 'empty' }
  | { readonly kind: 'number'; readonly value: number }
  | { readonly kind: 'text'; readonly value: string }
  | { readonly kind: 'boolean'; readonly value: boolean }
  | { readonly kind: 'date'; readonly days: number }
  | { readonly kind: 'time'; readonly ms: number }
  | { readonly kind: 'datetime'; readonly ms: number }
  | { readonly kind: 'duration'; readonly ms: number }
  | {
      readonly kind: 'error';
      readonly error: FormulaError;
      readonly origin: Address | null;
      /** why, when the engine knows (R141). */
      readonly reason?: ErrorReason | null;
    }
  | { readonly kind: 'object'; readonly entries: readonly (readonly [string, Value])[] }
  | { readonly kind: 'list'; readonly items: readonly Value[] }
  | {
      readonly kind: 'array';
      readonly rows: number;
      readonly columns: number;
      readonly cells: readonly { readonly row: number; readonly col: number; readonly value: Value }[];
    }
  | {
      readonly kind: 'table';
      readonly fields: readonly { readonly id: number; readonly name: string }[];
      readonly rows: readonly (readonly Value[])[];
      /** R239: its calculated fields, by id, each with its formula's text. Their cells are empty. */
      readonly formulas?: readonly FieldFormula[];
    }
  /** Write-only, as a block's `data` (R111). */
  | { readonly kind: 'emptyGrid' }
  /** A slot's input inside a value: its formula text. */
  | { readonly kind: 'formula'; readonly text: string };

export const EMPTY: Value = { kind: 'empty' };
export const text = (value: string): Value => ({ kind: 'text', value });
export const number = (value: number): Value => ({ kind: 'number', value });

export function writeValue(w: ByteWriter, value: Value): void {
  switch (value.kind) {
    case 'empty':
      w.u8(kind.empty);
      return;
    case 'number':
      w.u8(kind.number);
      w.f64(value.value);
      return;
    case 'text':
      w.u8(kind.text);
      w.text(value.value);
      return;
    case 'boolean':
      w.u8(kind.boolean);
      w.u8(value.value ? 1 : 0);
      return;
    case 'date':
      w.u8(kind.date);
      w.i32(value.days);
      return;
    case 'time':
      w.u8(kind.time);
      w.u32(value.ms);
      return;
    case 'datetime':
      w.u8(kind.datetime);
      w.f64(value.ms);
      return;
    case 'duration':
      w.u8(kind.duration);
      w.f64(value.ms);
      return;
    case 'error':
      w.u8(kind.error);
      w.u8(ERRORS.indexOf(value.error) + 1);
      writeAddress(w, value.origin);
      writeReason(w, value.reason ?? null);
      return;
    case 'object':
      w.u8(kind.object);
      writeObject(w, value.entries);
      return;
    case 'list':
      w.u8(kind.list);
      w.u32(value.items.length);
      for (const item of value.items) writeValue(w, item);
      return;
    case 'array':
      w.u8(kind.array);
      w.u32(value.rows);
      w.u32(value.columns);
      w.u32(value.cells.length);
      for (const cell of value.cells) {
        w.u32(cell.row);
        w.u32(cell.col);
        writeValue(w, cell.value);
      }
      return;
    case 'table': {
      const formulas = value.formulas ?? [];
      w.u8(formulas.length > 0 ? kind.calculatedTable : kind.table);
      w.u32(value.fields.length);
      for (const field of value.fields) {
        w.u32(field.id);
        w.text(field.name);
      }
      w.u32(value.rows.length);
      for (const row of value.rows) for (const cell of row) writeValue(w, cell);
      if (formulas.length > 0) writeFieldFormulas(w, formulas);
      return;
    }
    case 'emptyGrid':
      w.u8(kind.emptyGrid);
      return;
    case 'formula':
      w.u8(kind.formula);
      w.text(value.text);
      return;
  }
}

export function writeObject(w: ByteWriter, entries: readonly (readonly [string, Value])[]): void {
  w.u32(entries.length);
  for (const [key, value] of entries) {
    w.text(key);
    writeValue(w, value);
  }
}

export function readValue(r: ByteReader): Value {
  const byte = r.u8();
  switch (byte) {
    case kind.empty:
      return EMPTY;
    case kind.number:
      return { kind: 'number', value: r.f64() };
    case kind.text:
      return { kind: 'text', value: r.text() };
    case kind.boolean:
      return { kind: 'boolean', value: r.u8() === 1 };
    case kind.date:
      return { kind: 'date', days: r.i32() };
    case kind.time:
      return { kind: 'time', ms: r.u32() };
    case kind.datetime:
      return { kind: 'datetime', ms: r.f64() };
    case kind.duration:
      return { kind: 'duration', ms: r.f64() };
    case kind.error: {
      const error = ERRORS[r.u8() - 1];
      if (!error) throw new WireError('error kind');
      const origin = readAddress(r);
      return { kind: 'error', error, origin, reason: readReason(r) };
    }
    case kind.object:
      return { kind: 'object', entries: readObject(r) };
    case kind.list: {
      const items: Value[] = [];
      for (let i = r.count(1); i > 0; i--) items.push(readValue(r));
      return { kind: 'list', items };
    }
    case kind.array: {
      const rows = r.u32();
      const columns = r.u32();
      const cells: { row: number; col: number; value: Value }[] = [];
      for (let i = r.count(9); i > 0; i--) cells.push({ row: r.u32(), col: r.u32(), value: readValue(r) });
      return { kind: 'array', rows, columns, cells };
    }
    case kind.table:
    case kind.calculatedTable: {
      const fields: { id: number; name: string }[] = [];
      for (let i = r.count(8); i > 0; i--) fields.push({ id: r.u32(), name: r.text() });
      const rows: Value[][] = [];
      for (let i = r.count(Math.max(fields.length, 1)); i > 0; i--) rows.push(fields.map(() => readValue(r)));
      if (byte === kind.table) return { kind: 'table', fields, rows };
      return { kind: 'table', fields, rows, formulas: readFieldFormulas(r) };
    }
    case kind.formula:
      return { kind: 'formula', text: r.text() };
    default:
      throw new WireError(`value kind ${String(byte)}`);
  }
}

function writeFieldFormulas(w: ByteWriter, formulas: readonly FieldFormula[]): void {
  w.u32(formulas.length);
  for (const { field, text } of formulas) {
    w.u32(field);
    w.text(text);
  }
}

/** R239: a count, then each calculated field's id and formula text. */
export function readFieldFormulas(r: ByteReader): FieldFormula[] {
  const formulas: FieldFormula[] = [];
  for (let i = r.count(8); i > 0; i--) formulas.push({ field: r.u32(), text: r.text() });
  return formulas;
}

export function readObject(r: ByteReader): [string, Value][] {
  const entries: [string, Value][] = [];
  for (let i = r.count(5); i > 0; i--) entries.push([r.text(), readValue(r)]);
  return entries;
}

// --- The reference shape (R111) ---------------------------------------------

function writeRoot(w: ByteWriter, root: Root): void {
  if ('block' in root) {
    w.u8(1);
    w.u64(root.block);
  } else {
    w.u8(2);
    w.u64(BigInt(root.name));
  }
}

function writeStep(w: ByteWriter, step: Step): void {
  if ('key' in step) {
    w.u8(1);
    w.text(step.key);
  } else if ('item' in step) {
    w.u8(2);
    w.u32(step.item);
  } else if ('element' in step) {
    w.u8(3);
    w.u32(step.element[0]);
    w.u32(step.element[1]);
  } else if ('cell' in step) {
    w.u8(4);
    w.u32(step.cell[0]);
    w.u32(step.cell[1]);
  } else {
    w.u8(5);
    w.u32(step.field);
    w.u32(step.row);
  }
}

/** An address, or "no address" (root byte 0). */
export function writeAddress(w: ByteWriter, address: Address | null): void {
  writeReference(w, address && { ...address, end: { byte: 0 } });
}

export function writeReference(w: ByteWriter, reference: Reference | null): void {
  if (!reference) {
    w.u8(0);
    return;
  }
  writeRoot(w, reference.root);
  w.u32(reference.path.length);
  for (const step of reference.path) writeStep(w, step);
  const end = reference.end;
  w.u8(end.byte);
  if (end.byte === 1 || end.byte === 2) for (const part of end.parts) w.u32(part);
  if (end.byte === 4) {
    w.u8(end.axes);
    w.u32(end.parts[0]);
    w.u32(end.parts[1]);
  }
  if (end.byte === 5) {
    w.u32(end.field);
    w.u32(end.row);
  }
  if (end.byte === 6) {
    w.u32(end.row);
    w.u32(end.pieces.length);
    for (const piece of end.pieces) {
      w.u32(piece.first);
      w.u32(piece.last);
    }
  }
}

function readStep(r: ByteReader): Step {
  const byte = r.u8();
  switch (byte) {
    case 1:
      return { key: r.text() };
    case 2:
      return { item: r.u32() };
    case 3:
      return { element: [r.u32(), r.u32()] };
    case 4:
      return { cell: [r.u32(), r.u32()] };
    case 5:
      return { field: r.u32(), row: r.u32() };
    default:
      throw new WireError(`step ${String(byte)}`);
  }
}

/** How many numbers a range's last position has, from the last step's shape. */
const partsOf = (step: Step | undefined): number =>
  step === undefined || 'key' in step ? 0 : 'element' in step || 'cell' in step ? 2 : 1;

export function readReference(r: ByteReader): Reference | null {
  const rootByte = r.u8();
  if (rootByte === 0) return null;
  let root: Root;
  if (rootByte === 1) root = { block: r.u64() };
  else if (rootByte === 2) root = { name: Number(r.u64()) };
  else throw new WireError(`root ${String(rootByte)}`);
  const path: Step[] = [];
  for (let i = r.count(5); i > 0; i--) path.push(readStep(r));
  const byte = r.u8();
  let end: RangeEnd;
  if (byte === 0) end = { byte: 0 };
  else if (byte === 3) end = { byte: 3 };
  else if (byte === 4) end = { byte: 4, axes: r.u8(), parts: [r.u32(), r.u32()] };
  else if (byte === 5) end = { byte: 5, field: r.u32(), row: r.u32() };
  else if (byte === 6) {
    const row = r.u32();
    const pieces: { first: number; last: number }[] = [];
    for (let i = r.count(8); i > 0; i--) pieces.push({ first: r.u32(), last: r.u32() });
    end = { byte: 6, row, pieces };
  } else if (byte === 1 || byte === 2) {
    const parts: number[] = [];
    for (let i = partsOf(path.at(-1)); i > 0; i--) parts.push(r.u32());
    end = { byte, parts };
  } else throw new WireError(`range end ${String(byte)}`);
  return { root, path, end };
}

export function readAddress(r: ByteReader): Address | null {
  const reference = readReference(r);
  if (reference && reference.end.byte !== 0) throw new WireError('a range where an address goes');
  return reference && { root: reference.root, path: reference.path };
}

export function readSomeAddress(r: ByteReader): Address {
  const address = readAddress(r);
  if (!address) throw new WireError('missing address');
  return address;
}

/** Text or Empty, as a value (R111). */
export function writeOptionalText(w: ByteWriter, text: string | null): void {
  if (text === null) w.u8(kind.empty);
  else {
    w.u8(kind.text);
    w.text(text);
  }
}

/** Text or Empty, as a value (R111). */
export function readOptionalText(r: ByteReader): string | null {
  const byte = r.u8();
  if (byte === kind.empty) return null;
  if (byte === kind.text) return r.text();
  throw new WireError('optional text');
}

/** R141, a reason, 0 for none, or 1 then its parts (`ErrorReason`). */
export function writeReason(w: ByteWriter, reason: ErrorReason | null): void {
  if (!reason) {
    w.u8(0);
    return;
  }
  w.u8(1);
  w.text(reason.code);
  if (reason.fn === null) w.u8(kind.empty);
  else {
    w.u8(kind.text);
    w.text(reason.fn);
  }
  w.u32(reason.argument);
  w.u32(reason.values.length);
  for (const value of reason.values) {
    w.u8(0); // the lone value's flags
    writeValue(w, value);
  }
  w.u8(reason.received === null ? 0 : VALUE_KINDS.indexOf(reason.received) + 1);
}

export function readReason(r: ByteReader): ErrorReason | null {
  if (r.u8() !== 1) return null;
  const code = r.text();
  const fn = readOptionalText(r);
  const argument = r.u32();
  const values: Value[] = [];
  for (let i = r.count(2); i > 0; i--) {
    r.u8(); // the lone value's flags
    values.push(readValue(r));
  }
  const byte = r.u8();
  const received = byte === 0 ? null : VALUE_KINDS[byte - 1];
  if (received === undefined) throw new WireError('received kind');
  return { code, fn, argument, values, received };
}
