/**
 * R112: requests as the page sends them, and the engine's answers, as bytes.
 * One request is one message: one section per question (an ask), or one
 * section of part 0. Every answer section starts with a status byte.
 */
import { ByteReader, ByteWriter, WireError } from './bytes.ts';
import { writeRecalcContext, type RecalcContext } from './recalc-context.ts';
import {
  ACCESS,
  ANSWER,
  DATA_KINDS,
  ERRORS,
  FILL_MODES,
  FILL_TO,
  FILTER_OPS,
  MADE,
  OPERATIONS,
  POINTS_AT,
  RESOLVE_STATUS,
  STATUSES,
  message,
  question,
  type AccessName,
  type EngineErrorName,
  type FillMode,
  type FillTo,
  type FormulaError,
  type MadeKind,
  type OperationName,
  type QuestionName,
  type WireFilterOp,
} from './codes.ts';
import {
  readAddress,
  readFieldFormulas,
  readObject,
  readOptionalText,
  readReference,
  readSomeAddress,
  readReason,
  readValue,
  writeAddress,
  writeOptionalText,
  writeObject,
  writeReference,
  writeValue,
  type Address,
  type Reference,
  type Value,
  type ErrorReason,
  type FieldFormula,
} from './values.ts';

// --- Requests ----------------------------------------------------------------

export type Asked =
  | { readonly q: 'outline' }
  | {
      readonly q: 'window';
      readonly block: bigint;
      /** First and last, counted from 1. */
      readonly rows: readonly [number, number];
      readonly columns: readonly [number, number];
      readonly lanes: number;
    }
  | { readonly q: 'cellInfo'; readonly at: Address }
  | { readonly q: 'resolve'; readonly text: string; readonly at: Address }
  | {
      readonly q: 'evaluate';
      readonly text: string;
      readonly at: Address;
      /** R160: trial values, held only for the time of the question. */
      readonly overrides?: readonly { readonly at: Address; readonly value: Value }[];
    }
  | { readonly q: 'find'; readonly text: string; readonly options: number; readonly within: Address | null }
  /** R147: where validation `id` sits, as ranges. */
  | { readonly q: 'uses'; readonly id: number }
  /** R227: how many slots and lines have a look based on this named style. */
  | { readonly q: 'namedStyleUses'; readonly id: number };

/** A slot sent in an operation: its value, style id and validation id (0 for none). */
export interface WireSlot {
  readonly value: Value;
  readonly style?: number;
  readonly validation?: number;
}

export type Axis = 0 | 1;
type ObjectEntries = readonly (readonly [string, Value])[];
type Named = { readonly value: WireSlot } | { readonly reference: Reference };

/** One operation of a transaction (SPEC.md "Commands"). Positions count from 1. */
export type Operation =
  | { readonly op: 'set_value'; readonly at: Address; readonly value: Value }
  | { readonly op: 'set_formula'; readonly at: Address; readonly text: string }
  | { readonly op: 'set_property'; readonly at: Address; readonly slot: WireSlot }
  | { readonly op: 'remove_property'; readonly at: Address }
  | { readonly op: 'set_style'; readonly at: Address; readonly style: number }
  | { readonly op: 'set_validation'; readonly at: Address; readonly validation: number }
  | { readonly op: 'add_block' }
  | { readonly op: 'rename_block'; readonly block: bigint; readonly name: string }
  | { readonly op: 'move_block'; readonly block: bigint; readonly layout: Value }
  | { readonly op: 'remove_block'; readonly block: bigint }
  | { readonly op: 'add_name'; readonly name: string; readonly content: Named }
  | { readonly op: 'change_name'; readonly id: number; readonly content: Named }
  | { readonly op: 'rename_name'; readonly id: number; readonly to: string }
  | { readonly op: 'remove_name'; readonly id: number }
  | { readonly op: 'add_sheet'; readonly name: string }
  | { readonly op: 'rename_sheet'; readonly sheet: number; readonly name: string }
  | { readonly op: 'remove_sheet'; readonly sheet: number }
  /** R217: takes a sheet out of the tab strip, or puts it back. */
  | { readonly op: 'set_sheet_hidden'; readonly sheet: number; readonly hidden: boolean }
  /** R217: the tab's colour as the app writes it (its hex code), or null for none. */
  | { readonly op: 'set_sheet_color'; readonly sheet: number; readonly color: string | null }
  /** R217: `to` is the place the sheet ends at among every sheet, hidden ones too, from 1. */
  | { readonly op: 'move_sheet'; readonly sheet: number; readonly to: number }
  /** R222: locks or unlocks a sheet; only the owner may (`owner_only`). */
  | { readonly op: 'set_sheet_locked'; readonly sheet: number; readonly locked: boolean }
  /**
   * R224: puts this Object in place of the workbook's settings, whole. Constants only: a formula or a
   * Table inside answers `invalid_shape`.
   */
  | { readonly op: 'set_settings'; readonly object: ObjectEntries }
  /** R225: a named style: a name and a look (a style id whose look has no base). The answer's made list holds its id. */
  | { readonly op: 'add_named_style'; readonly name: string; readonly look: number }
  /** R225: renames or restyles a named style, both given; one undo step and no cell is rewritten. */
  | { readonly op: 'set_named_style'; readonly style: number; readonly name: string; readonly look: number }
  /** R226: marks a named style removed; its look and every look based on it stay, so cells draw as before. */
  | { readonly op: 'remove_named_style'; readonly style: number }
  | { readonly op: 'add_comment'; readonly anchor: Address; readonly message: ObjectEntries }
  | { readonly op: 'add_message'; readonly comment: number; readonly message: ObjectEntries }
  | { readonly op: 'remove_comment'; readonly comment: number }
  | {
      readonly op: 'insert_lines' | 'delete_lines';
      readonly block: bigint;
      readonly axis: Axis;
      readonly at: number;
      readonly count: number;
    }
  | {
      readonly op: 'insert_rows';
      readonly table: Address;
      readonly at: number;
      readonly rows: readonly (readonly WireSlot[])[];
    }
  | { readonly op: 'delete_rows'; readonly table: Address; readonly at: number; readonly count: number }
  | { readonly op: 'sort_rows'; readonly table: Address; readonly field: number; readonly descending: boolean }
  | { readonly op: 'reorder_rows'; readonly table: Address; readonly order: readonly number[] }
  | {
      /** R154: cut and paste as a move; the bytes are `copy_cells`'s. */
      readonly op: 'copy_cells' | 'move_cells';
      readonly from: bigint;
      readonly rows: readonly [number, number];
      readonly columns: readonly [number, number];
      readonly to: bigint;
      readonly at: readonly [number, number];
    }
  | {
      readonly op: 'set_line_style';
      readonly at: Address;
      readonly axis: Axis;
      readonly line: number;
      readonly style: number;
    }
  | {
      readonly op: 'set_line_size';
      readonly at: Address;
      readonly axis: Axis;
      readonly line: number;
      /** R219: 8 px steps, 0 to 255 (2,040 px); more answers `out_of_range`. Null clears it. */
      readonly size: number | null;
    }
  | {
      readonly op: 'add_style';
      readonly parts: readonly (ObjectEntries | null)[];
      readonly numberFormat: string | null;
      /** R226: the named style the look is based on; the app draws that style's look first, then these parts. */
      readonly basedOn?: number | null;
    }
  | { readonly op: 'add_validation'; readonly object: ObjectEntries }
  | { readonly op: 'copy_block'; readonly block: bigint; readonly name: string; readonly layout: Value }
  // R140: a Table's fields, by id; positions count from 1.
  | { readonly op: 'insert_field'; readonly table: Address; readonly at: number; readonly name: string }
  | { readonly op: 'delete_fields'; readonly table: Address; readonly fields: readonly number[] }
  | { readonly op: 'rename_field'; readonly table: Address; readonly field: number; readonly name: string }
  | { readonly op: 'move_field'; readonly table: Address; readonly field: number; readonly to: number }
  | { readonly op: 'insert_items'; readonly list: Address; readonly at: number; readonly items: readonly WireSlot[] }
  | { readonly op: 'delete_items'; readonly list: Address; readonly at: number; readonly count: number }
  /** R146: a Grid row's or column's, or a Table field's, validation; 0 clears it. */
  | {
      readonly op: 'set_line_validation';
      readonly at: Address;
      readonly axis: Axis;
      readonly line: number;
      readonly validation: number;
    }
  /** R155: puts these filters in place of the Table's. */
  | { readonly op: 'set_filters'; readonly table: Address; readonly filters: readonly WireFilter[] }
  /** R239: gives a Table's field this formula, which every cell under it then has; null takes it away. */
  | {
      readonly op: 'set_field_formula';
      readonly table: Address;
      readonly field: number;
      readonly text: string | null;
    }
  /** R159: renames the key at `at` in place; what reads it follows the new name. */
  | { readonly op: 'rename_property'; readonly at: Address; readonly name: string }
  /** R184: puts this Object in place of a comment's, keeping its id and anchor. */
  | { readonly op: 'set_comment'; readonly comment: number; readonly object: ObjectEntries }
  // R203: several blocks duplicated in one step; the answer's made list
  // holds the copies' ids in this order, and no "new #k" names them.
  | { readonly op: 'copy_blocks'; readonly copies: readonly BlockCopy[] }
  | {
      /**
       * R204: continues the source rectangle over `count` rows or columns
       * next to it. `series` is Excel's plain drag (a number on its own
       * repeats); `series_from_one` is its Ctrl-drag (it counts up by 1).
       */
      readonly op: 'fill';
      readonly block: bigint;
      readonly rows: readonly [number, number];
      readonly columns: readonly [number, number];
      readonly to: FillTo;
      readonly count: number;
      readonly mode: FillMode;
    };

/** R203: one block of a copy_blocks, as copy_block takes it (R138). */
export interface BlockCopy {
  readonly block: bigint;
  readonly name: string;
  readonly layout: Value;
}

/** R155: one filter: a field id, an op, and the value it compares with (Empty for filled and empty). */
export interface WireFilter {
  readonly field: number;
  readonly op: WireFilterOp;
  readonly value: Value;
}

function writeFilters(w: ByteWriter, filters: readonly WireFilter[]): void {
  w.u32(filters.length);
  for (const filter of filters) {
    w.u32(filter.field);
    w.u8(FILTER_OPS.indexOf(filter.op));
    writeValue(w, filter.value);
  }
}

function readFilters(r: ByteReader): WireFilter[] {
  const filters: WireFilter[] = [];
  for (let i = r.count(6); i > 0; i--) {
    const field = r.u32();
    const op = FILTER_OPS[r.u8()];
    if (!op) throw new WireError('filter op');
    filters.push({ field, op, value: readValue(r) });
  }
  return filters;
}

export type Request =
  | { readonly kind: 'ask'; readonly questions: readonly Asked[] }
  | { readonly kind: 'apply'; readonly operations: readonly Operation[]; readonly context?: RecalcContext }
  | { readonly kind: 'undo' | 'redo'; readonly bytes: Uint8Array; readonly context?: RecalcContext }
  | { readonly kind: 'open'; readonly bytes: Uint8Array }
  /** R198, R199: the file, with each formula's result saved for first paint or without. */
  | { readonly kind: 'save'; readonly results: boolean }
  | { readonly kind: 'recalcVolatile'; readonly context?: RecalcContext }
  | { readonly kind: 'continue' | 'keepGoing' | 'stop' }
  | { readonly kind: 'setBudget'; readonly millis: number | null }
  /** R221: who is asking from now on. An engine, and every open, starts as the owner. */
  | { readonly kind: 'setAccess'; readonly access: AccessName };

function writeSlot(w: ByteWriter, slot: WireSlot): void {
  writeValue(w, slot.value);
  w.u32(slot.style ?? 0);
  w.u32(slot.validation ?? 0);
}

function writeNamed(w: ByteWriter, named: Named): void {
  if ('value' in named) {
    w.u8(0);
    writeSlot(w, named.value);
  } else {
    w.u8(1);
    writeReference(w, named.reference);
  }
}

function writeOperation(w: ByteWriter, o: Operation): void {
  w.u8(OPERATIONS.indexOf(o.op) + 1);
  switch (o.op) {
    case 'set_value':
      writeAddress(w, o.at);
      writeValue(w, o.value);
      return;
    case 'set_formula':
      writeAddress(w, o.at);
      w.text(o.text);
      return;
    case 'set_property':
      writeAddress(w, o.at);
      writeSlot(w, o.slot);
      return;
    case 'remove_property':
      writeAddress(w, o.at);
      return;
    case 'set_style':
      writeAddress(w, o.at);
      w.u32(o.style);
      return;
    case 'set_validation':
      writeAddress(w, o.at);
      w.u32(o.validation);
      return;
    case 'add_block':
      return;
    case 'rename_block':
      w.u64(o.block);
      w.text(o.name);
      return;
    case 'move_block':
      w.u64(o.block);
      writeValue(w, o.layout);
      return;
    case 'remove_block':
      w.u64(o.block);
      return;
    case 'add_name':
      w.text(o.name);
      writeNamed(w, o.content);
      return;
    case 'change_name':
      w.u32(o.id);
      writeNamed(w, o.content);
      return;
    case 'rename_name':
      w.u32(o.id);
      w.text(o.to);
      return;
    case 'remove_name':
      w.u32(o.id);
      return;
    case 'add_sheet':
      w.text(o.name);
      return;
    case 'rename_sheet':
      w.u32(o.sheet);
      w.text(o.name);
      return;
    case 'remove_sheet':
      w.u32(o.sheet);
      return;
    case 'set_sheet_hidden':
      w.u32(o.sheet);
      w.u8(o.hidden ? 1 : 0);
      return;
    case 'set_sheet_color':
      w.u32(o.sheet);
      writeOptionalText(w, o.color);
      return;
    case 'move_sheet':
      w.u32(o.sheet);
      w.u32(o.to);
      return;
    case 'set_sheet_locked':
      w.u32(o.sheet);
      w.u8(o.locked ? 1 : 0);
      return;
    case 'set_settings':
      writeObject(w, o.object);
      return;
    case 'add_named_style':
      w.text(o.name);
      w.u32(o.look);
      return;
    case 'set_named_style':
      w.u32(o.style);
      w.text(o.name);
      w.u32(o.look);
      return;
    case 'remove_named_style':
      w.u32(o.style);
      return;
    case 'add_comment':
      writeAddress(w, o.anchor);
      writeObject(w, o.message);
      return;
    case 'add_message':
      w.u32(o.comment);
      writeObject(w, o.message);
      return;
    case 'remove_comment':
      w.u32(o.comment);
      return;
    case 'insert_lines':
    case 'delete_lines':
      w.u64(o.block);
      w.u8(o.axis);
      w.u32(o.at);
      w.u32(o.count);
      return;
    case 'insert_rows':
      writeAddress(w, o.table);
      w.u32(o.at);
      w.u32(o.rows.length);
      for (const row of o.rows) {
        w.u32(row.length);
        for (const slot of row) writeSlot(w, slot);
      }
      return;
    case 'delete_rows':
      writeAddress(w, o.table);
      w.u32(o.at);
      w.u32(o.count);
      return;
    case 'sort_rows':
      writeAddress(w, o.table);
      w.u32(o.field);
      w.u8(o.descending ? 1 : 0);
      return;
    case 'reorder_rows':
      writeAddress(w, o.table);
      w.u32(o.order.length);
      for (const position of o.order) w.u32(position);
      return;
    case 'copy_cells':
    case 'move_cells':
      w.u64(o.from);
      for (const n of [...o.rows, ...o.columns]) w.u32(n);
      w.u64(o.to);
      w.u32(o.at[0]);
      w.u32(o.at[1]);
      return;
    case 'set_line_style':
      writeAddress(w, o.at);
      w.u8(o.axis);
      w.u32(o.line);
      w.u32(o.style);
      return;
    case 'set_line_size':
      writeAddress(w, o.at);
      w.u8(o.axis);
      w.u32(o.line);
      w.u8(o.size === null ? 0 : 1);
      w.u32(o.size ?? 0);
      return;
    case 'add_style':
      for (let i = 0; i < 5; i++) {
        const part = o.parts[i] ?? null;
        w.u8(part ? 1 : 0);
        if (part) writeObject(w, part);
      }
      w.u8(o.numberFormat === null ? 0 : 1);
      if (o.numberFormat !== null) w.text(o.numberFormat);
      w.u32(o.basedOn ?? 0);
      return;
    case 'add_validation':
      writeObject(w, o.object);
      return;
    case 'copy_block':
      w.u64(o.block);
      w.text(o.name);
      writeValue(w, o.layout);
      return;
    case 'insert_field':
      writeAddress(w, o.table);
      w.u32(o.at);
      w.text(o.name);
      return;
    case 'delete_fields':
      writeAddress(w, o.table);
      w.u32(o.fields.length);
      for (const field of o.fields) w.u32(field);
      return;
    case 'rename_field':
      writeAddress(w, o.table);
      w.u32(o.field);
      w.text(o.name);
      return;
    case 'move_field':
      writeAddress(w, o.table);
      w.u32(o.field);
      w.u32(o.to);
      return;
    case 'insert_items':
      writeAddress(w, o.list);
      w.u32(o.at);
      w.u32(o.items.length);
      for (const slot of o.items) writeSlot(w, slot);
      return;
    case 'delete_items':
      writeAddress(w, o.list);
      w.u32(o.at);
      w.u32(o.count);
      return;
    case 'set_line_validation':
      writeAddress(w, o.at);
      w.u8(o.axis);
      w.u32(o.line);
      w.u32(o.validation);
      return;
    case 'set_filters':
      writeAddress(w, o.table);
      writeFilters(w, o.filters);
      return;
    case 'set_field_formula':
      writeAddress(w, o.table);
      w.u32(o.field);
      writeOptionalText(w, o.text);
      return;
    case 'rename_property':
      writeAddress(w, o.at);
      w.text(o.name);
      return;
    case 'fill':
      w.u64(o.block);
      for (const n of [...o.rows, ...o.columns]) w.u32(n);
      w.u8(FILL_TO.indexOf(o.to));
      w.u32(o.count);
      w.u8(FILL_MODES.indexOf(o.mode));
      return;
    case 'copy_blocks':
      w.u32(o.copies.length);
      for (const copy of o.copies) {
        w.u64(copy.block);
        w.text(copy.name);
        writeValue(w, copy.layout);
      }
      return;
    case 'set_comment':
      w.u32(o.comment);
      writeObject(w, o.object);
      return;
  }
}

function writeAsked(w: ByteWriter, asked: Asked): void {
  switch (asked.q) {
    case 'outline':
      return;
    case 'window':
      w.u64(asked.block);
      for (const n of [...asked.rows, ...asked.columns]) w.u32(n);
      w.u8(asked.lanes);
      return;
    case 'cellInfo':
      writeAddress(w, asked.at);
      return;
    case 'resolve':
      w.text(asked.text);
      writeAddress(w, asked.at);
      return;
    case 'evaluate':
      w.text(asked.text);
      writeAddress(w, asked.at);
      w.u32(asked.overrides?.length ?? 0);
      for (const o of asked.overrides ?? []) {
        writeAddress(w, o.at);
        writeValue(w, o.value);
      }
      return;
    case 'find':
      w.text(asked.text);
      w.u8(asked.options);
      writeAddress(w, asked.within);
      return;
    case 'uses':
    case 'namedStyleUses':
      w.u32(asked.id);
      return;
  }
}

/** A request's bytes (R110, R112). */
export function writeRequest(request: Request, id: number): ArrayBuffer {
  const w = new ByteWriter();
  switch (request.kind) {
    case 'ask':
      for (const asked of request.questions)
        w.section(question[asked.q], (s) => {
          writeAsked(s, asked);
        });
      break;
    case 'apply':
      w.section(0, (s) => {
        s.u32(request.operations.length);
        for (const o of request.operations) writeOperation(s, o);
      });
      break;
    case 'undo':
    case 'redo':
    case 'open':
      w.section(0, (s) => {
        s.u32(request.bytes.length);
        s.bytes(request.bytes);
      });
      break;
    case 'save':
      w.section(0, (s) => {
        s.u8(request.results ? 1 : 0);
      });
      break;
    case 'recalcVolatile':
    case 'continue':
    case 'keepGoing':
    case 'stop':
      w.section(0, () => undefined);
      break;
    case 'setBudget':
      w.section(0, (s) => {
        s.u8(request.millis === null ? 0 : 1);
        s.f64(request.millis ?? 0);
      });
      break;
    case 'setAccess':
      w.section(0, (s) => {
        s.u8(ACCESS[request.access]);
      });
      break;
  }
  if ('context' in request && request.context) writeRecalcContext(w, request.context);
  return w.finish(message[request.kind], id);
}

// --- Answers -----------------------------------------------------------------

/** An engine error as an answer names it (R89); `unspecified` carries its open question's number. */
export interface Refused {
  readonly error: EngineErrorName;
  readonly question?: number;
}

export type Result<T> = { readonly ok: true; readonly value: T } | { readonly ok: false; readonly refused: Refused };

function readStatus(r: ByteReader): Refused | null {
  const byte = r.u8();
  if (byte === 0) return null;
  const error = STATUSES[byte - 1];
  if (!error) throw new WireError(`status ${String(byte)}`);
  return error === 'unspecified' ? { error, question: r.u32() } : { error };
}

export interface OutlineBlock {
  readonly id: bigint;
  readonly name: string | null;
  readonly layout: Value;
  readonly data: (typeof DATA_KINDS)[number];
  readonly rows: number;
  readonly columns: number;
  readonly fields: readonly { readonly id: number; readonly name: string }[];
  /** The block's Properties (R137): its keys without `_`, other than `data`, in order. */
  readonly properties: readonly string[];
  /** R155: a Table's filters, and the rows they hide by position (from 0), first to last. */
  readonly filters: readonly WireFilter[];
  readonly hidden: readonly number[];
  /**
   * R220: every row height and column width set on a Grid or a Table at
   * `data`, as [line from 0, size in 8 px steps]. A line not listed has no
   * size of its own. A Table's columns are its fields, by position.
   */
  readonly rowSizes: readonly (readonly [number, number])[];
  readonly columnSizes: readonly (readonly [number, number])[];
  /** R221: its `_locked` holds TRUE, so it takes values only. */
  readonly locked: boolean;
  /**
   * R229: the style id each row and each column holds itself, as [line from
   * 0, style id]: a Grid's or an Array's lines, or a Table's rows and its
   * fields by position. A line not listed has no look of its own. A cell's
   * own style is never here.
   */
  readonly rowStyles: readonly (readonly [number, number])[];
  readonly columnStyles: readonly (readonly [number, number])[];
  /** R239: the calculated fields of the Table at `data`, each with its formula's text. */
  readonly fieldFormulas: readonly FieldFormula[];
}

export interface Outline {
  readonly blocks: readonly OutlineBlock[];
  readonly names: readonly {
    readonly id: number;
    readonly name: string;
    readonly reference: Result<Reference> | null;
  }[];
  /** In tab order; `hidden` and `color` are R217's, `locked` R222's. */
  readonly sheets: readonly {
    readonly id: number;
    readonly name: string;
    readonly hidden: boolean;
    readonly color: string | null;
    readonly locked: boolean;
  }[];
  readonly styles: readonly {
    readonly id: number;
    readonly parts: readonly (readonly (readonly [string, Value])[] | null)[];
    readonly numberFormat: string | null;
    /** R226: the named style this look is based on, or null. Draw that style's look first, then these parts. */
    readonly basedOn: number | null;
  }[];
  readonly validations: readonly { readonly id: number; readonly object: readonly (readonly [string, Value])[] }[];
  readonly comments: readonly {
    readonly id: number;
    readonly anchor: Result<Reference>;
    readonly object: readonly (readonly [string, Value])[];
  }[];
  /** R224: the workbook's settings, which the engine stores and never reads. Empty until set. */
  readonly settings: readonly (readonly [string, Value])[];
  /** R227: every named style in id order. A removed one stays, flagged, for the looks still based on it. */
  readonly namedStyles: readonly {
    readonly id: number;
    readonly name: string;
    readonly look: number;
    readonly removed: boolean;
  }[];
}

/** A window (R112): the block's size, line sizes in view, fields, then lanes read in place. */
export interface Window {
  readonly rows: number;
  readonly columns: number;
  /** [line from 1, size in 4 px units]. */
  readonly rowSizes: readonly (readonly [number, number])[];
  readonly columnSizes: readonly (readonly [number, number])[];
  readonly fields: readonly { readonly id: number; readonly name: string }[];
  /** Each filled cell's place in reading order inside the window, from 0. */
  readonly positions: Uint32Array;
  readonly kinds: Uint8Array;
  /**
   * A number, a text's number in `texts`, days, milliseconds, 0 or 1, an error's byte. A container's
   * seat is its size instead (R139): two little-endian u32s, rows then columns, read through
   * `new Uint32Array(values.buffer, values.byteOffset, values.length * 2)` at 2×i and 2×i+1.
   */
  readonly values: Float64Array;
  readonly styles: Uint32Array | null;
  readonly flags: Uint8Array | null;
  readonly validations: Uint32Array | null;
  /** why, for each error cell that says, by its place among the filled cells. */
  readonly reasons: ReadonlyMap<number, ErrorReason>;
  readonly texts: readonly string[];
}

export type { ErrorReason };

export interface CellInfo {
  readonly formula: string | null;
  readonly references: readonly {
    readonly start: number;
    readonly end: number;
    readonly status: number;
    readonly shape: Reference | null;
  }[];
  readonly error: {
    readonly kind: FormulaError;
    readonly origin: Address | null;
    readonly addresses: readonly Address[];
    readonly names: readonly string[];
    /** R141: why, as machine data; the app writes the sentence. */
    readonly reason: ErrorReason | null;
    /** R141: this slot back to where the error started; `cut` when steps were left out before the start. */
    readonly trace: readonly Address[];
    readonly cut: boolean;
  } | null;
  /** First and last row and column, from 1, and whether it is drawn. */
  readonly spill: {
    readonly rows: readonly [number, number];
    readonly columns: readonly [number, number];
    readonly drawn: boolean;
  } | null;
  /** R158: the slot's flags, as the window's flags lane (1 stale, 2 fails validation, 4 under a spill, 8 has a comment, 16 is a formula). */
  readonly flags: number;
  /** R158: the validation that applies to the slot, its own or its line's or field's; 0 for none. */
  readonly validation: number;
}

export interface Resolved {
  readonly status: (typeof RESOLVE_STATUS)[number];
  readonly pointsAt: (typeof POINTS_AT)[number];
  readonly shape: Reference | null;
  readonly rows: number;
  readonly columns: number;
}

export interface Match {
  readonly at: Address;
  readonly text: string;
  readonly start: number;
  readonly end: number;
}

export type Told =
  | { readonly q: 'outline'; readonly outline: Outline }
  | { readonly q: 'window'; readonly window: Window }
  | { readonly q: 'cellInfo'; readonly info: CellInfo }
  | { readonly q: 'resolve'; readonly resolved: Resolved }
  | {
      readonly q: 'evaluate';
      readonly flags: number;
      readonly value: Value;
      /** R160: each trial value's slot flags (R158 bits) and validation id (0 for none), in order. */
      readonly overrides: readonly { readonly flags: number; readonly validation: number }[];
    }
  | { readonly q: 'find'; readonly matches: readonly Match[] }
  /** R147: cells as rectangles, lines and fields open to the end (range-end 2), items in runs. */
  | { readonly q: 'uses'; readonly ranges: readonly Reference[] }
  /** R227: the slots, then the rows, columns and fields, whose look is based on the named style. */
  | { readonly q: 'namedStyleUses'; readonly slots: bigint; readonly lines: bigint };

/** What changed (R107). Grid rectangles are first and last row and column, from 1. */
export interface Changed {
  /** False when the run paused (`timeout`) or is held (`held`): the page sends `continue` (R186). */
  readonly done: boolean;
  /** R187: the formula the time guard holds and the milliseconds it ran; the page asks keep going or stop. */
  readonly held?: { readonly at: Address; readonly millis: number };
  readonly blocks: readonly bigint[];
  readonly cells: readonly {
    readonly grid: Address;
    readonly rows: readonly [number, number];
    readonly columns: readonly [number, number];
  }[];
  readonly properties: readonly Address[];
  readonly sheets: readonly number[];
  readonly comments: readonly number[];
  /** R224: the workbook's settings changed; read them again from the outline. */
  readonly settings: boolean;
  /** R227: a named style was added, changed or removed; read them again from the outline. */
  readonly namedStyles: boolean;
}

export interface Applied {
  readonly changed: Changed;
  /** The sealed record: kept for undo, handed back as it came, never read. */
  readonly record: Uint8Array;
  readonly made: readonly { readonly kind: MadeKind; readonly id: bigint }[];
}

export type Reply =
  | { readonly kind: 'ask'; readonly answers: readonly Result<Told>[] }
  | { readonly kind: 'apply'; readonly result: Result<Applied> }
  | {
      readonly kind: 'undo' | 'redo' | 'recalcVolatile' | 'continue' | 'keepGoing' | 'stop';
      readonly result: Result<Changed>;
    }
  | { readonly kind: 'setBudget' | 'setAccess'; readonly result: Result<null> }
  | { readonly kind: 'open'; readonly result: Result<Opened> }
  | { readonly kind: 'save'; readonly result: Result<Saved> }
  | { readonly kind: 'unreadable'; readonly refused: Refused };

/** R199: a file opened, and what the app tells the person about it. */
export interface Opened {
  readonly major: number;
  readonly minor: number;
  /** R198: the file had no results, they were used for first paint, or dropped. */
  readonly results: 'none' | 'used' | 'dropped';
  /** R197: parts this engine doesn't know, kept for an unedited save. */
  readonly kept: number;
  /** R197: parts a save after an edit leaves out. */
  readonly atRisk: number;
}

/** R199: a saved file, and how many parts of the opened file it left out (R197). */
export interface Saved {
  readonly bytes: Uint8Array;
  readonly leftOut: number;
}

const RESULTS = ['none', 'used', 'dropped'] as const;

function readOpened(r: ByteReader): Opened {
  const major = r.u16();
  const minor = r.u16();
  const results = RESULTS[r.u8()];
  if (!results) throw new WireError('open: unknown results byte');
  return { major, minor, results, kept: r.u32(), atRisk: r.u32() };
}

const fail = <T>(refused: Refused): Result<T> => ({ ok: false, refused });
const ok = <T>(value: T): Result<T> => ({ ok: true, value });

function readFields(r: ByteReader): { id: number; name: string }[] {
  const fields: { id: number; name: string }[] = [];
  for (let i = r.count(8); i > 0; i--) fields.push({ id: r.u32(), name: r.text() });
  return fields;
}

function readAnchor(r: ByteReader): Result<Reference> {
  const refused = readStatus(r);
  if (refused) return fail(refused);
  const reference = readReference(r);
  if (!reference) throw new WireError('missing reference');
  return ok(reference);
}

function readOutline(r: ByteReader): Outline {
  const blocks: OutlineBlock[] = [];
  for (let i = r.count(8); i > 0; i--) {
    const id = r.u64();
    const name = readOptionalText(r);
    const layout = readValue(r);
    const data = DATA_KINDS[r.u8()];
    if (!data) throw new WireError('data kind');
    const rows = r.u32();
    const columns = r.u32();
    const fields = readFields(r);
    const properties: string[] = [];
    for (let k = r.count(4); k > 0; k--) properties.push(r.text());
    const filters = readFilters(r);
    const hidden: number[] = [];
    for (let k = r.count(4); k > 0; k--) hidden.push(r.u32() - 1);
    const sizes = () => readLines(r).map(([line, held]) => [line - 1, held] as const);
    const rowSizes = sizes();
    const columnSizes = sizes();
    const locked = r.u8() === 1;
    const rowStyles = sizes();
    const columnStyles = sizes();
    const fieldFormulas = readFieldFormulas(r);
    blocks.push({
      id,
      name,
      layout,
      data,
      rows,
      columns,
      fields,
      properties,
      filters,
      hidden,
      rowSizes,
      columnSizes,
      locked,
      rowStyles,
      columnStyles,
      fieldFormulas,
    });
  }
  const names: Outline['names'][number][] = [];
  for (let i = r.count(4); i > 0; i--) {
    const id = r.u32();
    const name = r.text();
    names.push({ id, name, reference: r.u8() === 1 ? readAnchor(r) : null });
  }
  const sheets: Outline['sheets'][number][] = [];
  for (let i = r.count(4); i > 0; i--) {
    const [id, name, hidden, color] = [r.u32(), r.text(), r.u8() === 1, readOptionalText(r)];
    sheets.push({ id, name, hidden, color, locked: r.u8() === 1 });
  }
  const styles: Outline['styles'][number][] = [];
  for (let i = r.count(4); i > 0; i--) {
    const id = r.u32();
    const parts: ((readonly [string, Value])[] | null)[] = [];
    for (let p = 0; p < 5; p++) parts.push(r.u8() === 1 ? readObject(r) : null);
    const numberFormat = readOptionalText(r);
    const basedOn = r.u32();
    styles.push({ id, parts, numberFormat, basedOn: basedOn === 0 ? null : basedOn });
  }
  const validations: { id: number; object: [string, Value][] }[] = [];
  for (let i = r.count(4); i > 0; i--) validations.push({ id: r.u32(), object: readObject(r) });
  const comments: Outline['comments'][number][] = [];
  for (let i = r.count(4); i > 0; i--) {
    const id = r.u32();
    const anchor = readAnchor(r);
    comments.push({ id, anchor, object: readObject(r) });
  }
  const settings = readObject(r);
  const namedStyles: Outline['namedStyles'][number][] = [];
  for (let i = r.count(13); i > 0; i--)
    namedStyles.push({ id: r.u32(), name: r.text(), look: r.u32(), removed: r.u8() === 1 });
  return { blocks, names, sheets, styles, validations, comments, settings, namedStyles };
}

function readLines(r: ByteReader): [number, number][] {
  const lines: [number, number][] = [];
  for (let i = r.count(8); i > 0; i--) lines.push([r.u32(), r.u32()]);
  return lines;
}

function readWindow(r: ByteReader): Window {
  const rows = r.u32();
  const columns = r.u32();
  const rowSizes = readLines(r);
  const columnSizes = readLines(r);
  const fields = readFields(r);
  const filled = r.count(13);
  const lanes = r.u8();
  r.skipToLine();
  const positions = r.u32s(filled);
  r.skipToLine();
  const kinds = r.u8s(filled);
  r.skipToLine();
  const values = r.f64s(filled);
  const lane = (bit: number, read: () => Uint32Array | Uint8Array) => {
    if ((lanes & bit) === 0) return null;
    r.skipToLine();
    return read();
  };
  const styles = lane(1, () => r.u32s(filled)) as Uint32Array | null;
  const flags = lane(2, () => r.u8s(filled)) as Uint8Array | null;
  const validations = lane(4, () => r.u32s(filled)) as Uint32Array | null;
  return {
    rows,
    columns,
    rowSizes,
    columnSizes,
    fields,
    positions,
    kinds,
    values,
    styles,
    flags,
    validations,
    reasons: readWindowReasons(r, filled),
    texts: r.texts,
  };
}

/** after the lanes, each error's reason by its place among the filled cells. */
function readWindowReasons(r: ByteReader, filled: number): Map<number, ErrorReason> {
  const reasons = new Map<number, ErrorReason>();
  for (let i = r.count(5); i > 0; i--) {
    const index = r.u32();
    if (index >= filled) throw new WireError('reason place');
    const reason = readReason(r);
    if (!reason) throw new WireError('missing reason');
    reasons.set(index, reason);
  }
  return reasons;
}

function readCellInfo(r: ByteReader): CellInfo {
  const formula = readOptionalText(r);
  const references: CellInfo['references'][number][] = [];
  for (let i = r.count(10); i > 0; i--)
    references.push({ start: r.u32(), end: r.u32(), status: r.u8(), shape: readReference(r) });
  let error: CellInfo['error'] = null;
  if (r.u8() === 1) {
    const kind = ERRORS[r.u8() - 1];
    if (!kind) throw new WireError('error kind');
    const origin = readAddress(r);
    const addresses: Address[] = [];
    for (let i = r.count(1); i > 0; i--) addresses.push(readSomeAddress(r));
    const names: string[] = [];
    for (let i = r.count(4); i > 0; i--) names.push(r.text());
    const reason = readReason(r);
    const trace: Address[] = [];
    const steps = r.count(1);
    const cut = r.u8() === 1;
    for (let i = steps; i > 0; i--) trace.push(readSomeAddress(r));
    error = { kind, origin, addresses, names, reason, trace, cut };
  }
  let spill: CellInfo['spill'] = null;
  if (r.u8() === 1) {
    const rows: [number, number] = [r.u32(), r.u32()];
    const cols: [number, number] = [r.u32(), r.u32()];
    spill = { rows, columns: cols, drawn: r.u8() === 1 };
  }
  const flags = r.u8();
  const validation = r.u32();
  return { formula, references, error, spill, flags, validation };
}

function readTold(r: ByteReader, q: QuestionName): Told {
  switch (q) {
    case 'outline':
      return { q, outline: readOutline(r) };
    case 'window':
      return { q, window: readWindow(r) };
    case 'cellInfo':
      return { q, info: readCellInfo(r) };
    case 'resolve': {
      const status = RESOLVE_STATUS[r.u8()];
      const pointsAt = POINTS_AT[r.u8()];
      if (!status || !pointsAt) throw new WireError('resolve');
      return { q, resolved: { status, pointsAt, shape: readReference(r), rows: r.u32(), columns: r.u32() } };
    }
    case 'evaluate': {
      const flags = r.u8();
      const value = readValue(r);
      const overrides: { flags: number; validation: number }[] = [];
      for (let i = r.count(5); i > 0; i--) overrides.push({ flags: r.u8(), validation: r.u32() });
      return { q, flags, value, overrides };
    }
    case 'find': {
      const matches: Match[] = [];
      for (let i = r.count(13); i > 0; i--)
        matches.push({ at: readSomeAddress(r), text: r.text(), start: r.u32(), end: r.u32() });
      return { q, matches };
    }
    case 'uses': {
      const ranges: Reference[] = [];
      for (let i = r.count(10); i > 0; i--) {
        const range = readReference(r);
        if (!range) throw new WireError('uses');
        ranges.push(range);
      }
      return { q, ranges };
    }
    case 'namedStyleUses':
      return { q, slots: r.u64(), lines: r.u64() };
  }
}

function readChanged(r: ByteReader, done: boolean): Changed {
  const blocks: bigint[] = [];
  for (let i = r.count(8); i > 0; i--) blocks.push(r.u64());
  const cells: Changed['cells'][number][] = [];
  for (let i = r.count(17); i > 0; i--) {
    const grid = readSomeAddress(r);
    cells.push({ grid, rows: [r.u32(), r.u32()], columns: [r.u32(), r.u32()] });
  }
  const properties: Address[] = [];
  for (let i = r.count(1); i > 0; i--) properties.push(readSomeAddress(r));
  const sheets: number[] = [];
  for (let i = r.count(4); i > 0; i--) sheets.push(r.u32());
  const comments: number[] = [];
  for (let i = r.count(4); i > 0; i--) comments.push(r.u32());
  // R224, R227: the workbook's flags; bit 0 is the settings, bit 1 the named styles.
  const flags = r.u8();
  if (flags > 3) throw new Error('unknown workbook flags');
  const settings = (flags & 1) !== 0;
  return { done, blocks, cells, properties, sheets, comments, settings, namedStyles: (flags & 2) !== 0 };
}

/** A change's status: `timeout` and `held` still carry the list (R186); `held` then names the formula (R187). */
function readChangedAnswer(r: ByteReader): Result<Changed> {
  return readChangedAfter(r, readStatus(r));
}

function readChangedAfter(r: ByteReader, refused: Refused | null): Result<Changed> {
  if (refused && refused.error !== 'timeout' && refused.error !== 'held') return fail(refused);
  const changed = readChanged(r, refused === null);
  if (refused?.error !== 'held') return ok(changed);
  const at = readSomeAddress(r);
  return ok({ ...changed, held: { at, millis: r.f64() } });
}

const QUESTIONS = Object.entries(question) as [QuestionName, number][];

/** An answer read from bytes, with its request's id. */
export function readReply(buffer: ArrayBuffer): { id: number; reply: Reply } {
  const { header, reader } = ByteReader.open(buffer);
  const id = header.request;
  if (header.kind === ANSWER) {
    const section = reader.section();
    if (!section) throw new WireError('empty answer');
    const refused = readStatus(section.content);
    if (!refused) throw new WireError('unreadable answered ok');
    return { id, reply: { kind: 'unreadable', refused } };
  }
  if ((header.kind & ANSWER) === 0) throw new WireError('not an answer');
  const kind = (Object.entries(message) as [keyof typeof message, number][]).find(
    ([, n]) => n === (header.kind & ~ANSWER),
  )?.[0];
  if (!kind) throw new WireError('answer kind');
  if (kind === 'ask') {
    const answers: Result<Told>[] = [];
    for (let s = reader.section(); s; s = reader.section()) {
      const part = s.part;
      const q = QUESTIONS.find(([, n]) => n === part)?.[0];
      if (!q) throw new WireError('question');
      const refused = readStatus(s.content);
      answers.push(refused ? fail(refused) : ok(readTold(s.content, q)));
      s.content.finish();
    }
    return { id, reply: { kind, answers } };
  }
  const section = reader.section();
  if (!section) throw new WireError('empty answer');
  const r = section.content;
  let reply: Reply;
  switch (kind) {
    case 'apply': {
      const read = readChangedAfter(r, readStatus(r));
      if (!read.ok) reply = { kind, result: read };
      else {
        const changed = read.value;
        const record = r.bytes(r.count(1));
        const made: { kind: MadeKind; id: bigint }[] = [];
        for (let i = r.count(9); i > 0; i--) {
          const which = MADE[r.u8() - 1];
          if (!which) throw new WireError('made');
          made.push({ kind: which, id: r.u64() });
        }
        reply = { kind, result: ok({ changed, record, made }) };
      }
      break;
    }
    case 'undo':
    case 'redo':
    case 'recalcVolatile':
    case 'continue':
    case 'keepGoing':
    case 'stop':
      reply = { kind, result: readChangedAnswer(r) };
      break;
    case 'setBudget':
    case 'setAccess': {
      const refused = readStatus(r);
      reply = { kind, result: refused ? fail(refused) : ok(null) };
      break;
    }
    case 'open': {
      const refused = readStatus(r);
      reply = { kind, result: refused ? fail(refused) : ok(readOpened(r)) };
      break;
    }
    case 'save': {
      const refused = readStatus(r);
      if (refused) {
        reply = { kind, result: fail(refused) };
      } else {
        const bytes = r.bytes(r.count(1));
        reply = { kind, result: ok({ bytes, leftOut: r.u32() }) };
      }
      break;
    }
  }
  r.finish();
  return { id, reply };
}

export type { OperationName };
