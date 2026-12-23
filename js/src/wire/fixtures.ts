/**
 * The requests the wire fixtures are made from (scripts/wire-fixtures.ts):
 * every operation, value kind and question the app sends, in the order one
 * engine answers them. Request ids count from 1 in this order.
 */
import { readFileSync } from 'node:fs';
import { newBlock, newId } from './codes.ts';
import type { Request } from './messages.ts';
import { EMPTY, type Address, type FieldFormula, type Value } from './values.ts';

/** A golden file of this format version, 0.1 (engine/tests/files, R200). */
function goldenFile(name: string): Uint8Array {
  return new Uint8Array(readFileSync(new URL(`../../../engine/tests/files/0.6/${name}.grid`, import.meta.url)));
}

/** The block an apply adds, by its add_block's place in the transaction (R108). */
const made = newBlock(0);
const madeAfterSheet = newBlock(1);
/** The first block the engine makes has id 0. */
const block = 0n;
const data = (b: bigint): Address => ({ root: { block: b }, path: [{ key: 'data' }] });
const cell = (b: bigint, row: number, col: number): Address => ({
  root: { block: b },
  path: [{ key: 'data' }, { cell: [row, col] }],
});
const property = (b: bigint, key: string): Address => ({ root: { block: b }, path: [{ key }] });

const everyValue: readonly Value[] = [
  { kind: 'empty' },
  { kind: 'number', value: -1.5 },
  { kind: 'text', value: 'héllo' },
  { kind: 'boolean', value: true },
  { kind: 'date', days: 46000 },
  { kind: 'time', ms: 3_600_000 },
  { kind: 'datetime', ms: 1_700_000_000_000 },
  { kind: 'duration', ms: 90_000 },
  { kind: 'error', error: '#N/A', origin: null },
  {
    kind: 'list',
    items: [
      { kind: 'number', value: 1 },
      { kind: 'text', value: 'two' },
    ],
  },
  {
    kind: 'array',
    rows: 2,
    columns: 1,
    cells: [
      { row: 1, col: 1, value: { kind: 'number', value: 1 } },
      { row: 2, col: 1, value: { kind: 'number', value: 2 } },
    ],
  },
  {
    kind: 'object',
    entries: [
      ['a', { kind: 'number', value: 1 }],
      ['b', { kind: 'formula', text: '=1+1' }],
    ],
  },
];

/** R239: Item, Qty and Total with no rows, and these calculated fields. */
const priced = (formulas: readonly FieldFormula[]): Value => ({
  kind: 'table',
  fields: [
    { id: 0, name: 'Item' },
    { id: 1, name: 'Qty' },
    { id: 2, name: 'Total' },
  ],
  rows: [],
  formulas,
});

export const FIXTURES: readonly { readonly name: string; readonly request: Request }[] = [
  {
    name: '01-apply-blocks',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_sheet', name: 'Main' },
        { op: 'add_block' },
        { op: 'rename_block', block: madeAfterSheet, name: 'Sales' },
        { op: 'set_property', at: data(madeAfterSheet), slot: { value: { kind: 'emptyGrid' } } },
        {
          op: 'move_block',
          block: madeAfterSheet,
          layout: {
            kind: 'object',
            entries: [
              ['x', { kind: 'number', value: 80 }],
              ['y', { kind: 'number', value: 96 }],
            ],
          },
        },
        { op: 'set_value', at: cell(madeAfterSheet, 1, 1), value: { kind: 'number', value: 2 } },
        { op: 'set_value', at: cell(madeAfterSheet, 2, 1), value: { kind: 'text', value: 'hi' } },
        { op: 'set_formula', at: cell(madeAfterSheet, 3, 1), text: '=A1*3' },
        { op: 'set_formula', at: cell(madeAfterSheet, 4, 1), text: '=1/0' },
        {
          op: 'set_property',
          at: property(madeAfterSheet, '_type'),
          slot: { value: { kind: 'text', value: 'grid-studio.grid' } },
        },
        ...everyValue.map((value, i) => ({
          op: 'set_property' as const,
          at: property(madeAfterSheet, `v${String(i)}`),
          slot: { value },
        })),
        {
          op: 'add_style',
          parts: [null, [['color', { kind: 'text', value: 'red' }]], null, null, null],
          numberFormat: '#,##0.00',
        },
        // The style just added, "new #k" by its operation's place (R108).
        { op: 'set_style', at: cell(madeAfterSheet, 1, 1), style: newId(10 + everyValue.length) },
        {
          op: 'add_validation',
          object: [
            ['allow', { kind: 'text', value: 'whole' }],
            ['op', { kind: 'text', value: 'at_most' }],
            ['value', { kind: 'number', value: 1 }],
          ],
        },
        { op: 'add_name', name: 'Price', content: { value: { value: { kind: 'number', value: 120 } } } },
        {
          op: 'add_name',
          name: 'First',
          content: {
            reference: {
              root: { block: madeAfterSheet },
              path: [{ key: 'data' }, { cell: [1, 1] }],
              end: { byte: 1, parts: [2, 1] },
            },
          },
        },
        {
          op: 'add_comment',
          anchor: cell(madeAfterSheet, 1, 1),
          message: [
            ['content', { kind: 'text', value: 'check' }],
            ['person', { kind: 'text', value: 'siffra' }],
            ['timestamp', { kind: 'number', value: 0 }],
          ],
        },
      ],
    },
  },
  {
    name: '02-ask-everything',
    request: {
      kind: 'ask',
      questions: [
        { q: 'outline' },
        { q: 'window', block, rows: [1, 6], columns: [1, 2], lanes: 7 },
        { q: 'cellInfo', at: cell(block, 3, 1) },
        { q: 'cellInfo', at: cell(block, 4, 1) },
        { q: 'resolve', text: 'Sales!A1:A2', at: cell(block, 1, 2) },
        { q: 'evaluate', text: '=A1+1', at: cell(block, 1, 2) },
        { q: 'find', text: 'hi', options: 0, within: null },
      ],
    },
  },
  {
    name: '03-apply-lines',
    request: {
      kind: 'apply',
      operations: [
        { op: 'insert_lines', block, axis: 0, at: 1, count: 1 },
        { op: 'delete_lines', block, axis: 0, at: 1, count: 1 },
        { op: 'copy_cells', from: block, rows: [1, 2], columns: [1, 1], to: block, at: [1, 3] },
        { op: 'set_validation', at: cell(block, 1, 1), validation: 1 },
        { op: 'rename_name', id: 1, to: 'Cost' },
        { op: 'change_name', id: 1, content: { value: { value: { kind: 'number', value: 99 } } } },
        { op: 'remove_name', id: 1 },
        { op: 'rename_sheet', sheet: 0, name: 'Plan' },
        { op: 'remove_property', at: property(block, 'v0') },
      ],
    },
  },
  {
    name: '04-apply-table',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Orders' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'table',
              fields: [
                { id: 0, name: 'Item' },
                { id: 1, name: 'Qty' },
              ],
              rows: [
                [
                  { kind: 'text', value: 'pen' },
                  { kind: 'number', value: 3 },
                ],
              ],
            },
          },
        },
      ],
    },
  },
  {
    name: '05-apply-rows',
    request: {
      kind: 'apply',
      operations: [
        {
          op: 'insert_rows',
          table: data(1n),
          at: 2,
          rows: [[{ value: { kind: 'text', value: 'ink' } }, { value: { kind: 'number', value: 1 } }]],
        },
        { op: 'sort_rows', table: data(1n), field: 1, descending: false },
        { op: 'delete_rows', table: data(1n), at: 2, count: 1 },
        { op: 'remove_block', block: 1n },
      ],
    },
  },
  { name: '06-set-budget', request: { kind: 'setBudget', millis: 16 } },
  { name: '07-recalc', request: { kind: 'recalcVolatile' } },
  { name: '08-save', request: { kind: 'save', results: false } },
  {
    // R138: a block duplicated, then filled as "new #k" (R108).
    name: '09-apply-copy-block',
    request: {
      kind: 'apply',
      operations: [
        {
          op: 'copy_block',
          block,
          name: 'Sales copy',
          layout: {
            kind: 'object',
            entries: [
              ['x', { kind: 'number', value: 304 }],
              ['y', { kind: 'number', value: 96 }],
            ],
          },
        },
        { op: 'set_value', at: cell(made, 1, 2), value: { kind: 'number', value: 7 } },
      ],
    },
  },
  {
    // R139: a List block and an Array block, a container in an element,
    // the outline's data kinds, and a window over each.
    name: '10-apply-list-array',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Months' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'list',
              items: [
                { kind: 'text', value: 'Jan' },
                { kind: 'number', value: 120 },
                { kind: 'formula', text: '=Sales!A1*2' },
                { kind: 'empty' },
              ],
            },
          },
        },
        { op: 'add_block' },
        { op: 'rename_block', block: newBlock(3), name: 'Prices' },
        {
          op: 'set_property',
          at: data(newBlock(3)),
          slot: {
            value: {
              kind: 'array',
              rows: 2,
              columns: 2,
              cells: [
                { row: 1, col: 1, value: { kind: 'number', value: 10 } },
                { row: 1, col: 2, value: { kind: 'number', value: 20 } },
                { row: 2, col: 2, value: { kind: 'formula', text: '=Months.data' } },
              ],
            },
          },
        },
      ],
    },
  },
  {
    name: '11-ask-list-array-windows',
    request: {
      kind: 'ask',
      questions: [
        { q: 'outline' },
        { q: 'window', block: 3n, rows: [1, 40], columns: [1, 1], lanes: 7 },
        { q: 'window', block: 4n, rows: [1, 40], columns: [1, 8], lanes: 7 },
      ],
    },
  },
  {
    // R140: Orders gets a field, loses one, and one is renamed and moved.
    name: '12-apply-table-fields',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Orders' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'table',
              fields: [
                { id: 0, name: 'Item' },
                { id: 1, name: 'Qty' },
                { id: 2, name: 'Price' },
              ],
              rows: [
                [
                  { kind: 'text', value: 'pen' },
                  { kind: 'number', value: 3 },
                  { kind: 'number', value: 2.5 },
                ],
              ],
            },
          },
        },
        { op: 'insert_field', table: data(made), at: 3, name: 'Discount' },
        { op: 'rename_field', table: data(made), field: 2, name: 'Unit price' },
        { op: 'move_field', table: data(made), field: 2, to: 1 },
        { op: 'delete_fields', table: data(made), fields: [1, 3] },
      ],
    },
  },
  {
    // R141: errors that say why. Reasons gets an unknown name and a chain
    // that reads it; Orders (block 5, from 12) gets an A1 reference.
    name: '13-apply-error-reasons',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Reasons' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        { op: 'set_formula', at: cell(made, 1, 1), text: '=SUMM(C2)' },
        { op: 'set_formula', at: cell(made, 1, 2), text: '=A1*2' },
        { op: 'set_formula', at: cell(made, 1, 3), text: '=B1+1' },
        { op: 'set_formula', at: { root: { block: 5n }, path: [{ key: 'data' }, { field: 2, row: 1 }] }, text: '=A1' },
      ],
    },
  },
  {
    // R141: each error's reason, and the trace from C1 back to A1.
    name: '14-ask-error-reasons',
    request: {
      kind: 'ask',
      questions: [
        { q: 'cellInfo', at: cell(6n, 1, 1) },
        { q: 'cellInfo', at: cell(6n, 1, 3) },
        { q: 'cellInfo', at: { root: { block: 5n }, path: [{ key: 'data' }, { field: 2, row: 1 }] } },
      ],
    },
  },
  {
    // R44: Quarters (Jan, Feb, Mar, Apr) gets New before item 2, then loses
    // its 4th item. Positions count from 1.
    name: '15-apply-list-items',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Quarters' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'list',
              items: ['Jan', 'Feb', 'Mar', 'Apr'].map((value) => ({ kind: 'text' as const, value })),
            },
          },
        },
        { op: 'insert_items', list: data(made), at: 2, items: [{ value: { kind: 'text', value: 'New' } }] },
        { op: 'delete_items', list: data(made), at: 4, count: 1 },
      ],
    },
  },
  {
    // R146: column C of a new Grid gets one validation, "at least $B1",
    // made in the same transaction. Lines count from 1.
    name: '16-apply-line-validation',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Due' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        { op: 'set_value', at: cell(made, 1, 2), value: { kind: 'number', value: 10 } },
        { op: 'set_value', at: cell(made, 1, 3), value: { kind: 'number', value: 5 } },
        {
          op: 'add_validation',
          object: [
            ['allow', { kind: 'text', value: 'decimal' }],
            ['op', { kind: 'text', value: 'at_least' }],
            ['value', { kind: 'formula', text: '=$B1' }],
          ],
        },
        { op: 'set_line_validation', at: data(made), axis: 1, line: 3, validation: newId(5) },
      ],
    },
  },
  {
    // R147: where each validation sits; column C of Due comes back open to
    // the end (range-end 2).
    name: '17-ask-validation-uses',
    request: {
      kind: 'ask',
      questions: [
        { q: 'uses', id: 1 },
        { q: 'uses', id: 2 },
      ],
    },
  },
  {
    // R155: a new Table of three rows, filtered to qty more than 2 and an
    // item holding "e"; the outline answers the filters and row 2 hidden.
    name: '18-apply-filters',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Stock' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'table',
              fields: [
                { id: 0, name: 'item' },
                { id: 1, name: 'qty' },
              ],
              rows: [
                [
                  { kind: 'text', value: 'pen' },
                  { kind: 'number', value: 3 },
                ],
                [
                  { kind: 'text', value: 'ink' },
                  { kind: 'number', value: 1 },
                ],
                [
                  { kind: 'text', value: 'eraser' },
                  { kind: 'number', value: 5 },
                ],
              ],
            },
          },
        },
        {
          op: 'set_filters',
          table: data(made),
          filters: [
            { field: 1, op: 'more', value: { kind: 'number', value: 2 } },
            { field: 0, op: 'contains', value: { kind: 'text', value: 'E' } },
            { field: 0, op: 'filled', value: { kind: 'empty' } },
          ],
        },
      ],
    },
  },
  { name: '19-ask-outline-filters', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // a function that doesn't exist fails with a reason (R141).
    name: '20-apply-error-reason',
    request: { kind: 'apply', operations: [{ op: 'set_formula', at: cell(block, 9, 1), text: '=NOSUCH(1)' }] },
  },
  {
    // the reason travels with the error in the window and in a
    // preview, as part of the value.
    name: '21-ask-reasons-everywhere',
    request: {
      kind: 'ask',
      questions: [
        { q: 'window', block, rows: [9, 9], columns: [1, 1], lanes: 0 },
        { q: 'evaluate', text: '=NOSUCH(2)', at: cell(block, 9, 2) },
      ],
    },
  },
  {
    // R158: a Property `growth` of 0.8 with the rule "at most 0.5".
    name: '22-apply-property-rule',
    request: {
      kind: 'apply',
      operations: [
        {
          op: 'add_validation',
          object: [
            ['allow', { kind: 'text', value: 'decimal' }],
            ['op', { kind: 'text', value: 'at_most' }],
            ['value', { kind: 'number', value: 0.5 }],
          ],
        },
        { op: 'set_value', at: { root: { block }, path: [{ key: 'growth' }] }, value: { kind: 'number', value: 0.8 } },
        { op: 'set_validation', at: { root: { block }, path: [{ key: 'growth' }] }, validation: newId(0) },
      ],
    },
  },
  {
    // R158: cell info answers the Property's flags (fails validation) and
    // its validation id, and a formula cell's flags.
    name: '23-ask-slot-flags',
    request: {
      kind: 'ask',
      questions: [
        { q: 'cellInfo', at: { root: { block }, path: [{ key: 'growth' }] } },
        { q: 'cellInfo', at: cell(block, 9, 1) },
      ],
    },
  },
  {
    // R159: a Property `speed`, a cell reading it as `this.speed`, then the
    // Property renamed to `pace`; the cell's formula follows.
    name: '24-apply-rename-property',
    request: {
      kind: 'apply',
      operations: [
        { op: 'set_value', at: { root: { block }, path: [{ key: 'speed' }] }, value: { kind: 'number', value: 3 } },
        { op: 'set_formula', at: cell(block, 9, 3), text: '=this.speed*2' },
        { op: 'rename_property', at: { root: { block }, path: [{ key: 'speed' }] }, name: 'pace' },
      ],
    },
  },
  {
    // R159: the cell's formula reads the new name.
    name: '25-ask-renamed-reader',
    request: { kind: 'ask', questions: [{ q: 'cellInfo', at: cell(block, 9, 3) }] },
  },
  {
    // R160: `growth` (0.8, "at most 0.5", fixture 22) tried at 0.3: the
    // formula reads the trial value and the Property passes; nothing stays.
    name: '26-ask-evaluate-override',
    request: {
      kind: 'ask',
      questions: [
        {
          q: 'evaluate',
          text: '=this.growth*2',
          at: { root: { block }, path: [{ key: 'growth' }] },
          overrides: [{ at: { root: { block }, path: [{ key: 'growth' }] }, value: { kind: 'number', value: 0.3 } }],
        },
        { q: 'cellInfo', at: { root: { block }, path: [{ key: 'growth' }] } },
      ],
    },
  },
  {
    // R184: fixture 01's comment (id 1) resolved, its message edited and a
    // reply added, in place: the id stays.
    name: '27-apply-set-comment',
    request: {
      kind: 'apply',
      operations: [
        {
          op: 'set_comment',
          comment: 1,
          object: [
            [
              'messages',
              {
                kind: 'list',
                items: [
                  {
                    kind: 'object',
                    entries: [
                      ['content', { kind: 'text', value: 'checked' }],
                      ['person', { kind: 'text', value: 'siffra' }],
                      ['timestamp', { kind: 'number', value: 0 }],
                    ],
                  },
                  {
                    kind: 'object',
                    entries: [
                      ['content', { kind: 'text', value: 'done' }],
                      ['person', { kind: 'text', value: 'siffra' }],
                      ['timestamp', { kind: 'number', value: 0 }],
                    ],
                  },
                ],
              },
            ],
            ['resolved_by', { kind: 'text', value: 'siffra' }],
          ],
        },
      ],
    },
  },
  // R186, R187: a run goes on, keeps going, stops; with nothing paused or
  // held each answers done.
  { name: '28-continue', request: { kind: 'continue' } },
  { name: '29-keep-going', request: { kind: 'keepGoing' } },
  { name: '30-stop', request: { kind: 'stop' } },
  // R199: bytes that aren't a file are refused; a golden file opens
  // (R200), in place of the document.
  { name: '31-open-not-a-file', request: { kind: 'open', bytes: new TextEncoder().encode('not a grid file') } },
  { name: '32-open', request: { kind: 'open', bytes: goldenFile('empty') } },
  {
    // R203: two blocks made, named and copied as a group in one step.
    name: '33-apply-copy-blocks',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'add_block' },
        { op: 'rename_block', block: newBlock(0), name: 'Costs' },
        { op: 'rename_block', block: newBlock(1), name: 'Totals' },
        {
          op: 'copy_blocks',
          copies: [
            { block: newBlock(0), name: 'Costs 2', layout: { kind: 'object', entries: [] } },
            { block: newBlock(1), name: 'Totals 2', layout: { kind: 'object', entries: [] } },
          ],
        },
      ],
    },
  },
  {
    // R204: 1, 2 down a new block's column A, filled three rows on as a
    // series, then two columns right as a copy.
    name: '34-apply-fill',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        { op: 'set_value', at: cell(made, 1, 1), value: { kind: 'number', value: 1 } },
        { op: 'set_value', at: cell(made, 2, 1), value: { kind: 'number', value: 2 } },
        { op: 'fill', block: made, rows: [1, 2], columns: [1, 1], to: 'down', count: 3, mode: 'series' },
        { op: 'fill', block: made, rows: [1, 5], columns: [1, 1], to: 'right', count: 2, mode: 'copy' },
      ],
    },
  },
  {
    name: '35-recalc-context',
    request: {
      kind: 'recalcVolatile',
      context: { utcMillis: -1, offsetMinutes: -720, seed: 0x0123_4567_89ab_cdefn },
    },
  },
  {
    name: '36-apply-context',
    request: {
      kind: 'apply',
      operations: [],
      context: { utcMillis: 0, offsetMinutes: 60, seed: 0xfedc_ba98_7654_3210n },
    },
  },
  {
    name: '37-undo-context',
    request: {
      kind: 'undo',
      bytes: new Uint8Array(),
      context: { utcMillis: 1, offsetMinutes: 0, seed: 0n },
    },
  },
  {
    name: '38-redo-context',
    request: {
      kind: 'redo',
      bytes: new Uint8Array(),
      context: { utcMillis: 2, offsetMinutes: 0, seed: 0xffff_ffff_ffff_ffffn },
    },
  },
  {
    // R217: two new sheets; the second hidden, coloured and moved to the
    // front, the first coloured and then cleared.
    name: '39-apply-sheet-state',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_sheet', name: 'Plan' },
        { op: 'add_sheet', name: 'Tabs' },
        { op: 'set_sheet_hidden', sheet: newId(1), hidden: true },
        { op: 'set_sheet_color', sheet: newId(1), color: 'tab-blue' },
        { op: 'move_sheet', sheet: newId(1), to: 1 },
        { op: 'set_sheet_color', sheet: newId(0), color: 'tab-red' },
        { op: 'set_sheet_color', sheet: newId(0), color: null },
        { op: 'set_sheet_hidden', sheet: newId(0), hidden: false },
      ],
    },
  },
  { name: '40-ask-outline-sheets', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // R219: a new Grid block named Sized; row 1 and column 3 sized, column 2
    // sized and cleared again, the largest size there is on row 5.
    name: '41-apply-line-sizes',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Sized' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        { op: 'set_line_size', at: data(made), axis: 0, line: 1, size: 6 },
        { op: 'set_line_size', at: data(made), axis: 0, line: 5, size: 255 },
        { op: 'set_line_size', at: data(made), axis: 1, line: 3, size: 20 },
        { op: 'set_line_size', at: data(made), axis: 1, line: 2, size: 0 },
        { op: 'set_line_size', at: data(made), axis: 1, line: 2, size: null },
      ],
    },
  },
  { name: '42-ask-outline-sizes', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // R221, R222: the owner locks a new block Loan (B1 a value, B2 a formula)
    // and a new sheet Rates.
    name: '43-apply-locks',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Loan' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        { op: 'set_value', at: cell(made, 1, 2), value: { kind: 'number', value: 250000 } },
        { op: 'set_formula', at: cell(made, 2, 2), text: '=B1/10' },
        { op: 'set_property', at: property(made, '_locked'), slot: { value: { kind: 'boolean', value: true } } },
        { op: 'add_sheet', name: 'Rates' },
        { op: 'set_sheet_locked', sheet: newId(6), locked: true },
      ],
    },
  },
  { name: '44-set-access-other', request: { kind: 'setAccess', access: 'other' } },
  { name: '45-ask-outline-locks', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // Someone else unlocking: `owner_only`.
    name: '46-apply-unlock-refused',
    request: { kind: 'apply', operations: [{ op: 'set_sheet_locked', sheet: 2, locked: false }] },
  },
  { name: '47-set-access-editing', request: { kind: 'setAccess', access: 'editing' } },
  { name: '48-set-access-owner', request: { kind: 'setAccess', access: 'owner' } },
  {
    // R224: the workbook's settings, set whole.
    name: '49-apply-settings',
    request: {
      kind: 'apply',
      operations: [
        {
          op: 'set_settings',
          object: [
            [
              'colors',
              {
                kind: 'list',
                items: [
                  { kind: 'text', value: 'custom-blue' },
                  { kind: 'text', value: 'custom-rust' },
                ],
              },
            ],
            ['font', { kind: 'text', value: 'Geist' }],
            ['size', { kind: 'number', value: 13 }],
            ['table_look', { kind: 'object', entries: [['preset', { kind: 'text', value: 'Banded' }]] }],
          ],
        },
      ],
    },
  },
  { name: '50-ask-outline-settings', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // R225, R226: a named style Input, and B1 of a new block using it with its own bold.
    name: '51-apply-named-style',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Styled' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        {
          op: 'add_style',
          parts: [null, [['color', { kind: 'text', value: 'amber' }]], null, null, null],
          numberFormat: null,
        },
        { op: 'add_named_style', name: 'Input', look: newId(3) },
        {
          op: 'add_style',
          parts: [[['weight', { kind: 'text', value: 'bold' }]], null, null, null, null],
          numberFormat: null,
          basedOn: newId(4),
        },
        { op: 'set_style', at: cell(made, 1, 2), style: newId(5) },
      ],
    },
  },
  {
    name: '52-ask-named-styles',
    request: {
      kind: 'ask',
      questions: [{ q: 'outline' }, { q: 'namedStyleUses', id: 1 }, { q: 'namedStyleUses', id: 9 }],
    },
  },
  {
    // R226: removed; the outline still lists it and the looks based on it stay.
    name: '53-apply-remove-named-style',
    request: { kind: 'apply', operations: [{ op: 'remove_named_style', style: 1 }] },
  },
  { name: '54-ask-outline-removed-style', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // R229: a new block Painted with a look on row 1, row 5 and column C, and another on B2 itself.
    name: '55-apply-line-styles',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Painted' },
        { op: 'set_property', at: data(made), slot: { value: { kind: 'emptyGrid' } } },
        {
          op: 'add_style',
          parts: [null, [['color', { kind: 'text', value: 'rose' }]], null, null, null],
          numberFormat: null,
        },
        { op: 'set_line_style', at: data(made), axis: 0, line: 1, style: newId(3) },
        { op: 'set_line_style', at: data(made), axis: 0, line: 5, style: newId(3) },
        { op: 'set_line_style', at: data(made), axis: 1, line: 3, style: newId(3) },
        { op: 'set_style', at: cell(made, 2, 2), style: newId(3) },
      ],
    },
  },
  { name: '56-ask-outline-line-styles', request: { kind: 'ask', questions: [{ q: 'outline' }] } },
  {
    // R235: a Table, Quarters, and a Name that holds a range of its fields,
    // Quarters[Jan:Mar][1]: range end 5, the last field and its last row.
    name: '57-apply-field-range',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Quarters' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'table',
              fields: [
                { id: 0, name: 'Item' },
                { id: 1, name: 'Jan' },
                { id: 2, name: 'Feb' },
                { id: 3, name: 'Mar' },
              ],
              rows: [
                [
                  { kind: 'text', value: 'pen' },
                  { kind: 'number', value: 1 },
                  { kind: 'number', value: 2 },
                  { kind: 'number', value: 3 },
                ],
              ],
            },
          },
        },
        {
          op: 'add_name',
          name: 'Spring',
          content: {
            reference: {
              root: { block: made },
              path: [{ key: 'data' }, { field: 1, row: 1 }],
              end: { byte: 5, field: 3, row: 1 },
            },
          },
        },
      ],
    },
  },
  {
    // R235: what the range points at, every row and one row of it.
    name: '58-ask-field-range',
    request: {
      kind: 'ask',
      questions: [
        { q: 'outline' },
        { q: 'resolve', text: 'Quarters[Jan:Mar]', at: cell(block, 1, 2) },
        { q: 'resolve', text: 'Quarters[Mar:Feb][1]', at: cell(block, 1, 2) },
        { q: 'evaluate', text: '=Spring', at: cell(block, 1, 2) },
      ],
    },
  },
  {
    // R236: a Table, Picks, and a Name that holds a list of its fields,
    // Picks[Mar,Jan:Feb]: range end 6, the last row and the pieces.
    name: '59-apply-field-list',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Picks' },
        {
          op: 'set_property',
          at: data(made),
          slot: {
            value: {
              kind: 'table',
              fields: [
                { id: 0, name: 'Item' },
                { id: 1, name: 'Jan' },
                { id: 2, name: 'Feb' },
                { id: 3, name: 'Mar' },
              ],
              rows: [
                [
                  { kind: 'text', value: 'pen' },
                  { kind: 'number', value: 1 },
                  { kind: 'number', value: 2 },
                  { kind: 'number', value: 3 },
                ],
              ],
            },
          },
        },
        {
          op: 'add_name',
          name: 'Picked',
          content: {
            reference: {
              root: { block: made },
              path: [{ key: 'data' }, { field: 3, row: 1 }],
              end: {
                byte: 6,
                row: 0,
                pieces: [
                  { first: 3, last: 3 },
                  { first: 1, last: 2 },
                ],
              },
            },
          },
        },
      ],
    },
  },
  {
    // R236: what the list points at, every row and one row of it.
    name: '60-ask-field-list',
    request: {
      kind: 'ask',
      questions: [
        { q: 'resolve', text: 'Picks[Mar,Jan:Feb]', at: cell(block, 1, 2) },
        { q: 'resolve', text: 'Picks[Feb, Item][1]', at: cell(block, 1, 2) },
        { q: 'evaluate', text: '=Picked', at: cell(block, 1, 2) },
      ],
    },
  },
  {
    // R239: Priced gets a calculated field, and a row after it; Copied is a
    // whole Table that brings its own (value kind 15); and a calculated
    // field is made and removed again.
    name: '61-apply-field-formulas',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Priced' },
        { op: 'set_property', at: data(made), slot: { value: priced([]) } },
        { op: 'set_field_formula', table: data(made), field: 2, text: '=[@Qty]*2' },
        {
          op: 'insert_rows',
          table: data(made),
          at: 1,
          rows: [[{ value: { kind: 'text', value: 'pen' } }, { value: { kind: 'number', value: 3 } }, { value: EMPTY }]],
        },
        { op: 'add_block' },
        { op: 'rename_block', block: newBlock(5), name: 'Copied' },
        {
          op: 'set_property',
          at: data(newBlock(5)),
          slot: { value: priced([{ field: 2, text: '=[@Qty]+1' }]) },
        },
        { op: 'set_field_formula', table: data(newBlock(5)), field: 0, text: '=1' },
        { op: 'set_field_formula', table: data(newBlock(5)), field: 0, text: null },
      ],
    },
  },
  {
    // R239: the outline gives each calculated field's formula.
    name: '62-ask-outline-field-formulas',
    request: { kind: 'ask', questions: [{ q: 'outline' }] },
  },
  {
    // R239: a row whose calculated cell isn't empty is refused.
    name: '63-apply-calculated-field',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'set_property', at: data(made), slot: { value: priced([{ field: 2, text: '=1' }]) } },
        {
          op: 'insert_rows',
          table: data(made),
          at: 1,
          rows: [[{ value: EMPTY }, { value: EMPTY }, { value: { kind: 'number', value: 3 } }]],
        },
      ],
    },
  },
  {
    // R241, R242: Balance adds up Amount from the row above, and starts from
    // the opening row.
    name: '64-apply-running-balance',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'rename_block', block: made, name: 'Ledger' },
        { op: 'set_property', at: data(made), slot: { value: priced([]) } },
        {
          op: 'set_property',
          at: { root: { block: made }, path: [{ key: '_opening' }] },
          slot: { value: { kind: 'object', entries: [['f2', { kind: 'number', value: 100 }]] } },
        },
        { op: 'set_field_formula', table: data(made), field: 2, text: '=previous( [@total] )+[@Qty]' },
        {
          op: 'insert_rows',
          table: data(made),
          at: 1,
          rows: [
            [{ value: EMPTY }, { value: { kind: 'number', value: 3 } }, { value: EMPTY }],
            [{ value: EMPTY }, { value: { kind: 'number', value: 4 } }, { value: EMPTY }],
          ],
        },
      ],
    },
  },
  {
    // R241, R242: the balances, each from the one above it.
    name: '65-ask-running-balance',
    request: {
      kind: 'ask',
      questions: [
        { q: 'evaluate', text: '=Ledger[Total][1]', at: cell(block, 1, 2) },
        { q: 'evaluate', text: '=Ledger[Total][2]', at: cell(block, 1, 2) },
      ],
    },
  },
  {
    // R241: PREVIOUS and NEXT take one same-row field and a whole number.
    name: '66-apply-invalid-neighbour',
    request: {
      kind: 'apply',
      operations: [
        { op: 'add_block' },
        { op: 'set_property', at: data(made), slot: { value: priced([]) } },
        { op: 'set_field_formula', table: data(made), field: 2, text: '=NEXT([@Qty], 0)' },
      ],
    },
  },
];
