/** The numbers the engine's language gives its kinds (engine/SPEC.md R110–R112). */

/** R110: request kinds; an answer's kind adds ANSWER. */
export const message = {
  ask: 1,
  apply: 2,
  undo: 3,
  redo: 4,
  open: 5,
  save: 6,
  setBudget: 7,
  recalcVolatile: 8,
  /** R186: the paused run goes on for one more slice. */
  continue: 9,
  /** R187: the held formula keeps going with no guard. */
  keepGoing: 10,
  /** R187: the held formula stops with #CALC! (`timed_out`). */
  stop: 11,
  /** R221: who is asking, for locks. */
  setAccess: 12,
} as const;
export type MessageName = keyof typeof message;
export const ANSWER = 0x8000;

/** R112: the six questions, by their section's part byte. */
export const question = {
  outline: 1,
  window: 2,
  cellInfo: 3,
  resolve: 4,
  evaluate: 5,
  find: 6,
  uses: 7,
  namedStyleUses: 8,
} as const;
export type QuestionName = keyof typeof question;

/** R111: a value's kind byte. */
export const kind = {
  empty: 0,
  number: 1,
  text: 2,
  boolean: 3,
  date: 4,
  time: 5,
  datetime: 6,
  duration: 7,
  error: 8,
  object: 9,
  list: 10,
  array: 11,
  table: 12,
  emptyGrid: 13,
  formula: 14,
  /** R239: a Table with calculated fields. */
  calculatedTable: 15,
} as const;

/** R112: a window's flags lane and an evaluate answer's flags byte. */
export const flag = { stale: 1, failsValidation: 2, underSpill: 4, hasComment: 8, formula: 16 } as const;

/** R112: the lanes a window can carry besides kinds and values. */
export const lane = { styles: 1, flags: 2, validations: 4 } as const;

/** R112: the most cells one window question may cover. */
export const MAX_WINDOW = 2 ** 20;

/** R112: find's options. */
export const findOption = { matchCase: 1, whole: 2, formulas: 4 } as const;

/** R111: the formula error kinds, by their byte (from 1). */
export const ERRORS = [
  '#NULL!',
  '#DIV/0!',
  '#VALUE!',
  '#REF!',
  '#NAME?',
  '#NUM!',
  '#N/A',
  '#SPILL!',
  '#CALC!',
  '#CYCLE!',
] as const;
export type FormulaError = (typeof ERRORS)[number];

/** R89 / R110: an answer's status byte is 0 for ok, else the engine error by its place here, from 1. */
export const STATUSES = [
  'not_built',
  'unspecified',
  'name_taken',
  'invalid_block_name',
  'invalid_name',
  'invalid_shape',
  'invalid_reference',
  'unnamed_block',
  'missing_block',
  'missing_sheet',
  'missing_field',
  'missing_property',
  'grid_not_allowed',
  'too_deep',
  'out_of_range',
  'cycle',
  'deleted_reference',
  'invalid_format',
  'missing_style',
  'missing_validation',
  'missing_comment',
  'invalid_formula',
  'record_mismatch',
  'timeout',
  'outside_table',
  'held',
  'not_a_grid_file',
  'damaged_file',
  'newer_file',
  /** R221: a locked block stopped the operation. */
  'block_locked',
  /** R222: a locked sheet stopped the operation. */
  'sheet_locked',
  /** R221: locking or unlocking asked by someone who isn't the owner. */
  'owner_only',
  'missing_named_style',
  /** R239: a write to a calculated cell. */
  'calculated_field',
  /** R241: PREVIOUS or NEXT with an argument it doesn't take. */
  'invalid_neighbour',
] as const;
export type EngineErrorName = (typeof STATUSES)[number];

/** R112: an operation's byte is its place in SPEC.md's command list, from 1. */
export const OPERATIONS = [
  'set_value',
  'set_formula',
  'set_property',
  'remove_property',
  'set_style',
  'set_validation',
  'add_block',
  'rename_block',
  'move_block',
  'remove_block',
  'add_name',
  'change_name',
  'rename_name',
  'remove_name',
  'add_sheet',
  'rename_sheet',
  'remove_sheet',
  'add_comment',
  'add_message',
  'remove_comment',
  'insert_lines',
  'delete_lines',
  'insert_rows',
  'delete_rows',
  'sort_rows',
  'reorder_rows',
  'copy_cells',
  'set_line_style',
  'set_line_size',
  'add_style',
  'add_validation',
  'copy_block',
  'insert_field',
  'delete_fields',
  'rename_field',
  'move_field',
  'insert_items',
  'delete_items',
  'set_line_validation',
  'move_cells',
  'set_filters',
  'rename_property',
  'set_comment',
  'copy_blocks',
  'fill',
  'set_sheet_hidden',
  'set_sheet_color',
  'move_sheet',
  'set_sheet_locked',
  'set_settings',
  'add_named_style',
  'set_named_style',
  'remove_named_style',
  'set_field_formula',
] as const;

/** R221: who is asking; `set_access` carries the number. Locks bind `other` and `owner`. */
export const ACCESS = { other: 0, owner: 1, editing: 2 } as const;
export type AccessName = keyof typeof ACCESS;
export type OperationName = (typeof OPERATIONS)[number];

/** R204: where a fill goes from its source, and how; each byte is its place here. */
export const FILL_TO = ['down', 'up', 'right', 'left'] as const;
export type FillTo = (typeof FILL_TO)[number];
export const FILL_MODES = ['copy', 'series', 'series_from_one'] as const;
export type FillMode = (typeof FILL_MODES)[number];

/** R155: a Table filter's op; its byte is its place here. */
export const FILTER_OPS = ['is', 'is_not', 'contains', 'more', 'less', 'filled', 'empty'] as const;
export type WireFilterOp = (typeof FILTER_OPS)[number];

/** R112: what an add made, in the answer to apply. */
export const MADE = ['block', 'name', 'sheet', 'comment', 'style', 'validation', 'field', 'namedStyle'] as const;
export type MadeKind = (typeof MADE)[number];

/** R112: resolve's status and what a reference points at. */
export const RESOLVE_STATUS = ['ok', 'missing', 'deleted', 'not_bound', 'bad_text'] as const;
export const POINTS_AT = [
  'nothing',
  'grid_region',
  'table_field',
  'whole_table',
  'list_items',
  'array_region',
  'property',
  'named_value',
  'block',
] as const;

/** R112: what a block's data holds, in the outline. */
export const DATA_KINDS = ['none', 'grid', 'table', 'other', 'list', 'array'] as const;

/** R108: "new #k" ids carry the top bit. */
export const newBlock = (k: number): bigint => (1n << 63n) | BigInt(k);
export const newId = (k: number): number => (0x80000000 | k) >>> 0;
