# Engine specification

This is the contract for the Siffra engine: every behaviour it has is written
here as a numbered rule (R1, R2, ...). Code, tests and reviews cite these
numbers. Formula functions have their own contracts in
[FORMULAS.md](../FORMULAS.md); the byte language and the file format are
described in [docs/](../docs).

## How this file works

- **P1. The spec wins.** If the code or anything that uses the engine
  disagrees with this file, this file is right.
- **P2. Unwritten means stop.** A case no rule covers is not decided in code.
  Until a rule covers it, the engine answers the `unspecified` error for it.
- **P3. Tests come from rules.** Every rule that describes behaviour has at
  least one test named after it, for example `r31_empty_counts_as_zero`.
- **P4. Nothing undeclared.** Every value kind, error kind, command and message
  in the code is listed in this file, and a check (`tests/p4_drift.rs`) fails
  the build otherwise. The only public methods that change a document are the
  commands. Modules are private and items `pub(crate)` unless the wasm entry,
  the tests, the benchmarks or the engine's tools need them.
- **P5. Clean room.** The engine imports no code from the apps that use it. A
  test copies the crate alone into an empty directory and builds it there.
- **P6. Rules are append-only.** A rule is never edited. A change is a new rule
  that says "Replaces R<n>" (or "Adds to R<n>"), and the old rule stays as it
  was, so the numbers in code and tests keep their meaning. Read a rule
  together with any later rule that replaces part of it.

## Boundaries

- **R1.** The engine stores the document and calculates. Nothing else.
- **R2.** The engine never formats values for display, never knows what kind of
  block a block is (chart, form, note), never stores selection, and never checks
  permissions.
- **R3.** The engine never keeps history. Undo lives in the app (R100, R103).

## The document

- **R10.** A document holds:
  - `blocks`: blocks keyed by a stable block id;
  - `names`: named items (R50);
  - `styles` and `validations`: shared tables (R60, R65);
  - `sheets`: sheet id and name. Sheet names are unique among sheets,
    compared without case, and can't be empty. They aren't in the namespace
    (R12). An empty sheet name, or one with a space at the start
    or end, answers `invalid_name`.
  - `comments`: each anchored to an address (R40).
- **R11.** A block is an Object (R20). Its name is a property, never its key.
  Renaming a block changes no id. Ids (blocks, sheets, table fields) are never
  reused. The name lives in the block's `_name` property as text.
   `_name` holds only a text literal, never a formula or
  any other value; anything else answers `invalid_block_name`.
- **R12.** Block names, table names and named items share one namespace for the
  whole document, compared without case. Taking a name that is already taken
  is refused with `name_taken`. A Table is named by its block; a
  Table value has no name of its own.
  `name_taken` answers any duplicate within its own scope: this namespace, the
  sheets (R10), or one table's fields (R25). Writing an Object key in another
  spelling is not a duplicate (R27).
- **R13.** A block name can't be all capital letters, a number, TRUE or FALSE,
  or look like a cell reference. The engine refuses it with
  `invalid_block_name`. A cell reference is uppercase only, so `a1` and
  `r1c1` are names. "All capital letters" means at least one letter and no
  lowercase letters.
  A block name uses letters, digits and spaces only, with no space at the start
  or end, and can't be empty; anything else is refused with
  `invalid_block_name`. A name with a space is quoted in formula text.
   A letter is any Unicode letter, so Korean, Turkish and
  Greek names are fine. A digit is only an ASCII digit, 0 to 9: "²" and
  Arabic-Indic digits are refused. Named items' names
  follow this rule too.
- **R14.** Properties whose names start with `_` are internal: the app manages
  them. They are still visible and formulas can read them.
- **R15.** A block's `_layout` property holds its position, size and sheet.
  Moving a block edits only `_layout`.
  The engine never reads `_layout`; it only stores it. Its shape, including
  how it names a sheet, belongs to the app. So `remove_sheet` doesn't check
  for blocks on the sheet: moving or removing them is the app's job, in the
  same transaction.
- **R217.** A sheet's state: hidden, tab colour and place. Adds to R10. A
  sheet holds, besides its id and name, whether it is hidden and its tab
  colour, and the document's sheets are in tab order. A new sheet is
  shown, has no colour and goes last.
  - Hidden takes a sheet out of the app's tab strip and nothing else.
    The engine reads it nowhere: formulas read a hidden sheet's blocks as
    any other, and questions answer them the same. The engine doesn't
    keep one sheet shown; like a block's place (R15), that is the app's
    rule.
  - The tab colour is Text as the app writes it, or none. The engine never reads it (R2). Empty text
    is none.
  - Three commands, each an operation of a transaction as any other, so
    each alone is one undo step and several can go in one (R100, R101):
    `set_sheet_hidden` (the sheet, hidden or shown), `set_sheet_color`
    (the sheet, a colour or none) and `move_sheet` (the sheet, and the
    place it ends at among every sheet, hidden ones too, from 0; the
    sheets between move one place over). A sheet that isn't there
    answers `missing_sheet`; a place past the last answers
    `out_of_range`. Setting what is already so, or moving a sheet to
    where it is, changes nothing and is still carried out. The changed
    list names the sheet (R101).
  - On the wire (R112): the outline's sheets come in tab order, and each
    adds, after its name, a byte that is 1 when hidden and its colour as
    Text or Empty. An undo record holds a sheet whole, with both.
- **R221.** A locked block, and who is asking. A lock is a guard against slips, not security:
  it stops changes and never reading.
  - Who is asking is a setting, `set_access`, as `set_budget` is one:
    never in a transaction, a record or the file. It is one of three:
    0 someone who isn't the workbook's owner, 1 the owner, 2 the owner
    editing locked parts. Locks bind 0 and 1; only 1 and 2 lock and
    unlock. A new document, and one a file opens, start at 1: whoever
    holds a file owns that copy. The app sends 0 when its backend
    says the asker isn't the owner, and 2 while "Edit locked parts" is
    on. On the wire it is message 12 and carries the byte; a byte that
    is none of the three doesn't read. Its answer is a status.
  - A block is locked while its `_locked` property holds the value TRUE.
    FALSE, anything else, or a formula there locks nothing. Locking is
    `set_property` at `_locked` and unlocking is `remove_property`, each
    one undo step (R100). An operation at a block's `_locked` or inside
    it needs the owner (1 or 2), else it answers `owner_only`, and the
    block's own lock never stops it. `_locked` keeps its name and no
    key can take it, as R159 says of `_name`. A copy `copy_block` or
    `copy_blocks` makes has no `_locked`.
  - What a locked block takes from 0 and 1, and everything else in it
    answers `block_locked`: `set_value` at a cell of its `data` (a Grid
    cell, a Table cell, a List item, an Array element, or inside one)
    where no formula is stored now, an empty cell too; `insert_rows`,
    `delete_rows`, `insert_items` and `delete_items` at its `data` or
    inside it, and a new row may hold formulas; `copy_block` and
    `copy_blocks`; `copy_cells` out of it; and comments. So these answer
    `block_locked`: `set_formula` anywhere in it; `set_value` at a cell
    that holds a formula, at `data` itself or at any other property;
    `set_property`, `remove_property` and `rename_property`;
    `set_style`, `set_validation`, `set_line_style`, `set_line_size`
    and `set_line_validation`; `rename_block`, `move_block` and
    `remove_block`; `insert_lines` and `delete_lines`; `sort_rows`,
    `reorder_rows`, `set_filters`, `insert_field`, `delete_fields`,
    `rename_field` and `move_field`; and `move_cells` out of it or into
    it, since a move changes the formulas that read the cells.
  - `copy_cells` and `fill` into a locked block land values only. They
    answer `block_locked`, and nothing lands, when a cell they bring
    holds a formula, when a cell they would write holds one, or when a
    Table would gain a field. Otherwise each written cell takes the
    value and keeps its own style and validation; a blank source cell
    clears the value alone. A Table or a List still grows by rows.
  - A check runs before each operation, on the document as the
    operations before it left it, so a transaction is all or nothing as
    ever (R100).
  - `undo` and `redo` put a record back as it is, and no lock stops
    them: what a record holds was allowed when it was made. A record
    that changes a block's `_locked` or a sheet's lock (R222) needs the
    owner, else `owner_only`.
  - This adds the engine error kind `block_locked`, adds the engine
    error kind `sheet_locked` and adds the engine error kind
    `owner_only`, each after R199's.
- **R243.** A locked block's input fields. Adds to R221. A block's hidden
  property `_inputs` may hold a List of names of its Properties. While the
  block is locked, `set_value` at a Property the list names is allowed when
  the Property is there and holds no formula. Names compare without case
  (R27), and one that is `data` or starts with `_` counts for nothing. Every
  other change to the Property, and any change to `_inputs`, answers
  `block_locked`. Without `_inputs`, or when it holds anything but a List, no
  Property is open. When a block's `data` is an Object, a locked block takes
  no change in it or inside it. The engine treats no block kind differently:
  the app writes `_inputs` for its own kinds, and a plugin writes its own.
- **R244.** An input field's default. Adds to R243. A block's hidden property
  `_defaults` may hold an Object: its keys are names of the block's
  Properties, and each may hold a formula, that Property's default. While the
  block is locked, a Property that `_inputs` lists and that holds exactly its
  default's formula takes a `set_value`, as if it held no formula; and
  `set_formula` at a Property that `_inputs` lists, and that is there, is
  allowed when the formula is exactly its default's. So a default can be
  typed over, and brought back. Two formulas are the same when they read the
  same places in the same way, however their texts are spelled. Every other
  formula stays closed as R221 and R243 say, and so does `_defaults` itself.
  An entry that holds no formula, a name `_inputs` doesn't list, and a
  `_defaults` that isn't an Object open nothing. The engine brings no default
  back by itself: an empty value stays empty until the formula is set. The
  app writes `_defaults`, as it writes `_inputs`.
- **R222.** A locked sheet (R221).
  Adds to R217. A sheet holds whether it is locked; a new sheet is not.
  `set_sheet_locked` takes the sheet and locked or not, is an operation
  as R217's are, so one undo step, and needs the owner (R221), else
  `owner_only`. On a locked sheet, for 0 and 1 (R221), `rename_sheet`,
  `set_sheet_hidden`, `set_sheet_color`, `move_sheet` of that sheet and
  `remove_sheet` answer `sheet_locked`; another sheet still moves past
  it. Formulas read what is on a locked sheet as on any other, new
  formulas too. The lock guards the sheet, not the blocks placed
  on it: the engine never reads `_layout` (R15), so it doesn't know
  which they are. The app opens a locked sheet for nobody else, and the
  owner can lock those blocks as well.
- **R16.** Databases are plain Tables to the engine. Connections are deferred.

- **R137.** Properties people add, and `this`. A block's Properties are its keys
  that don't start with `_` (R14), other than `data`. Other blocks read one as
  `January.total` (R46); a formula inside the block reads it as
  `this.total`. `this`, in any spelling, starts a reference at the block
  that holds the formula, resolved when it is read, so a copied block's
  formulas read the copy; it is always written `this`. `this!B3` and
  `this[2]` step into its `data`, as after a block's name (R41). In a
  validation's or a look's formula it is the checked cell's block. A
  Name belongs to no block: `this` in a Name's formula answers
  `invalid_reference`. No block or Name can be called `this` in any
  spelling: it answers `invalid_block_name` (R13). A key may still be called
  `this`. The outline lists each block's Properties, in order (R27, R112).
  The engine doesn't refuse a `_` key: it can't tell the app's own keys from
  others, so the app refuses them.

- **R138.** `copy_block` duplicates a block. It takes the block, the copy's
  name and its `_layout` value, and answers the new block id (R108). The
  copy holds every property of the block, records whole (R31): styles and
  validation ids, row and column styles and sizes, and `_type` included;
  its `_name` and `_layout` are the ones given. References inside the copy
  that point at the copied block, by its name (`January!B3`,
  `January.total`), `this` (R137) or a plain cell, point at the copy; every
  other reference, and every Name, stays as it is. Comments are not copied:
  the copy starts with none. Results and spills are calculated, not copied.
  A missing block answers `missing_block`, a taken name `name_taken`, and a
  name R13 refuses `invalid_block_name`. The copy is one transaction and one
  undo step (R100).
- **R203.** `copy_blocks` duplicates several blocks in one step. Adds to R138 and R108; `copy_block`
  stays as R138 says. It takes a list, and for each block what `copy_block`
  takes: the block, its copy's name and its copy's `_layout` value. Each
  copy is made as R138 makes one: every property comes along, records
  whole, `_type`, `_return` (R156) and the block's Properties included;
  `this` (R137) and plain cells read the copy they are in; comments are not
  copied; results and spills are calculated. A reference inside a copy that
  points at any block of the list, itself included, points at that block's
  copy, so two copied blocks that read each other give two copies that read
  each other. A reference to a block that is not in the list, and every
  Name, stays as it is. The originals don't change. The answer lists the
  copies' ids in the order of the list. The operation makes several ids,
  so no "new #k" names it (R108): one that does answers
  `invalid_reference`; a block of the list can itself be given as "new #k".
  Nothing is copied unless every block can be: a missing block answers
  `missing_block`, a block listed twice `invalid_reference`, a name that is
  taken or given twice in the list (names are compared without case, R87)
  `name_taken`, and a name R13 refuses `invalid_block_name`. An empty list
  copies nothing. The group is one operation in one transaction, so one
  undo step (R100). On the wire: a count, then for each block its id (8
  bytes), the name and the `_layout` value, as `copy_block` writes them.

## Values

- **R20.** Every value has one of these kinds:
  | Kind | What it is |
  | --- | --- |
  | Empty | Nothing there. Not zero, not "". |
  | Literal | Text, number, boolean, date, time, datetime or duration. |
  | Error | An error kind, where it started, and the addresses it names: a cycle's slots (R83) or a spill's blockers (R85). |
  | Object | Text keys to values. Keys use letters, digits and `_` only, and can't start with a digit. |
  | List | Numbered items in order (R26). |
  | Array | A rectangle of values that can have gaps (Empty). |
  | Table | Rows under named fields. Each field has a stable field id. |
  | Grid | Cells on A1 coordinates. Only filled cells are stored. |
  A key that breaks the Object row's rule answers `invalid_name`; letters and
  digits are as in R13. A ragged Array answers
  `invalid_shape`. An Array has at most as many rows and
  columns as a Grid (R90) and at most 1,048,576 elements in all; anything
  larger answers `out_of_range`. It stores only its filled elements, so a large
  empty Array costs nothing.
- **R21.** A Grid can only be a block's `data` property. Nothing else can hold a
  Grid, and only the built-in grid block makes one. Plugins can never create a
  Grid. The engine allows a Grid only at a block's `data`
  and answers `grid_not_allowed` anywhere else. Which block may create a Grid
  is the host's check, not the engine's (R2).
- **R22.** Every other kind can be nested inside any other kind, to the depth
  limit (R90).
- **R23.** An Array can be typed by a person or returned by a formula. Its
  elements can be any kind, and each can hold a formula.
- **R24.** Values are shared by pointer: copying a long list or text does not
  copy its contents.
- **R25.** A Table's field names are unique within the table, compared without
  case, and can't be empty. An empty field name, or one with a
  space at the start or end, answers `invalid_name`; a row with the wrong number
  of cells answers `invalid_shape`.
- **R26.** A List is numbered items in order. Its numbering never skips:
  removing item 2 makes item 3 the new item 2. Any item, typed or returned by a
  formula, may be Empty. A List can have zero items.
- **R27.** An Object's keys keep the order they were added in. Keys ignore case:
  a key in another spelling is the same key. Setting `Data` on an Object that
  has `data` writes to the existing key, which keeps its first spelling.


## Slots

- **R30.** A slot is any place that holds a value: a grid cell, a table cell, a
  property, a list item, an array element, a named item.
- **R31.** A slot stores one record: its input (a literal value or a formula),
  its style id and its validation id. Moving, copying or deleting a slot moves
  the whole record. A grid cell holding only a style is a real slot
  and is kept.
- **R32.** Any slot can hold a formula.
- **R33.** A formula's result is never stored as typed data. It is calculated
  and kept in memory (R82).

## Addresses

- **R40.** Every slot has a numeric address: block id, then the property path as
  ids, then row and column, or field id and row. Formulas, the dependency graph,
  undo records and comments all use the same address. The ids in a property
  path are keys interned once per document and compared without case, so a key
  that is removed and later added again keeps the same id. A named item's slot
  is addressed the same way, starting from the named item's stable id instead
  of a block id.
- **R41.** Text like `Revenue!B3` or `Chart1.chart_type` is only for display.
  The engine builds it from the address when asked.
  - A block or named item name with a space is quoted with single quotes:
    `'Sales by region'!B3`. Other names are written as they are.
  - A property is `.key`. Keys are always plain (R20), so they are never quoted.
  - `Revenue!B3` is a cell of the block's Grid, `Sales[2]` an item of its List,
    `Sales[1][2]` an element of its Array (row, then column) and
    `Orders[Name][3]` a cell of its Table (field, then row). Each is the short
    form of the same text after `.data` (`Sales.data[1][2]`). Both forms are
    read; the short form is the one written.
  - The same steps go on inside any value: `Chart1.series[2]`,
    `Plan.cells[1][3].note`.
  - A field name that is not plain (letters, digits and `_`, not starting with
    a digit) is quoted with single quotes: `Orders['Unit price'][3]`.
  - The short form is used only right before a position or a cell. Before a
    key, `.data` is written out: `Box.data.x`.
  - A quote inside quotes is doubled, as in Excel: `'Bob''s list'`. A plain
    name in quotes (`'Revenue'!A1`) is read, and written without them.

  - Text that doesn't read as an address answers `invalid_reference`. So does
    a name with a character names can't hold (`Rev@nue!A1`), and a step that
    doesn't fit the value it lands on (`.key` on a List, `!B3` on data that
    isn't a Grid). A name nothing holds answers
    `missing_block`, a field the Table doesn't have `missing_field`, a key the
    Object doesn't have `missing_property`, and a position
    outside the value `out_of_range`, including a cell past the grid's limits
    however many letters it has (`ZZZZ1`). In a formula, each of these gives
    `#REF!` (R57).
  - Display text for a block with no `_name` answers `unnamed_block`. A stored
    address still reaches the block, because it uses the id.
  - Ranges and slices (`B3:C5`, `Series[2:5]`) are references, not slot
    addresses. The formula compiler reads them (R55); reading one as a slot
    address answers `invalid_reference`.
- **R42.** Grid references are by position, as in Excel. Inserting a row or
  column shifts them. Deleting rows or columns shifts the references after
  them; a reference into the rows or columns that were deleted is kept as it
  is, and reading it answers `deleted_reference` (`#REF!` in a formula, R57).
   A range shrinks the way Excel's does:
  deleting some of its lines takes them out of it, and it is marked deleted
  only when every line it covered is deleted. Lines inserted inside a range
  grow it; lines inserted before its first line move it. A single cell is a
  range of one line. Named references, comment anchors and formula
  references all move through the one span shift (`LineShift::span`).
   An insert that would push something
  stored past the Grid's edge (a cell, a row or column style or size, or a
  stored reference) answers `out_of_range` and changes nothing. An insert whose
  pushed-off tail holds nothing is carried out.
  An insert whose own new lines would reach past the Grid's edge answers
  `out_of_range`, even when nothing is pushed off. Inserting or deleting lines
  of a block with no `data` answers `missing_property`, and of `data` that
  isn't a Grid `invalid_reference`.
- **R43.** Table references use field ids, so renaming or moving a field never
  breaks them. Row references in tables are by current position.
- **R44.** Arrays and Lists are read by position, counting from 1:
  `Sales[1][2]`, `Series[2:5]`. Only a Grid uses A1.
- **R45.** A reference to a whole Object, List, Array or Table depends on
  everything inside it.
- **R46.** Every property of every block is readable from formulas by its path.
  There are no export lists.
- **R143.** Field names never need quotes. Everything
  between `[` and the first `]` is the field name, as typed: spaces, signs,
  apostrophes and leading digits included, so `Orders[Unit price][3]` reads
  the field `Unit price`. A Table's first bracket is always a field, so
  `Orders[2023]` reads the field `2023`; on a List or an Array `[2023]` is
  a position (R44). The quoted form `['Unit price']` still reads. A name
  containing `]` or starting with `'` is read and written only in the
  quoted form, `['Price]USD']`, with `'` doubled inside. Digits with a
  leading zero (`[007]`) are never a position, so they name a field.
- **R144.** Replaces R41's quoting of field names. A field name is written as it is, without
  quotes: `Orders[Unit price][3]`. Only a name R143 reads in the quoted form
  is written in quotes.

## Named items

- **R50.** A named item holds a reference, or a value of its own of any kind
  except a Grid. Named items have stable ids, so renaming one keeps every
  address to it; their names are in the R12 namespace and follow R13. A
  reference is one slot address (R40), or a range (R56) whose positions are
  all fixed; it shifts like a formula's range (R42). Reading a named range as
  a slot answers `invalid_reference` (R41); its values are read as a result.
   A named range with a relative position answers
  `invalid_reference`. A Grid as a
  named item's value answers `grid_not_allowed`. A reference is stored as it is, even when nothing is at its address;
  reading it gives `#REF!` (R57). Named items whose
  references lead back to themselves (A points at B, B at A) answer `cycle`
  when followed; in a formula that gives `#CYCLE!` (R83), not `#REF!`.


## Formulas

- **R55.** A formula is stored compiled: a small tree whose references are
  numeric addresses (R40). Its text is never stored. The text is rebuilt for
  display, tidily: the person's exact spacing is not kept.
  The grammar follows Excel's, for familiarity:
  - The text starts with `=`; the rebuilt text starts with it too. Text
    without it answers `invalid_formula`.
  - Literals: numbers, `"text"` with `""` for a quote, TRUE and FALSE, the
    error literals of R89, and array literals `{1,2;3,4}`. An array literal
    holds constants only: numbers (a leading minus is allowed), text,
    TRUE, FALSE and errors. A ragged one answers `invalid_formula`.
    A number too large to hold (`=1e999`) answers `invalid_formula`, as
    Excel does.
  - Operators, highest first: `:` (range); unary `-` and `+`; `%`; `^`;
    `*` and `/`; `+` and `-`; `&`; `= <> < > <= >=`. Binary operators are
    left-associative. Parentheses are kept as typed. Operators of one
    level in a row are stored as one flat chain, so a long `1+1+…` never
    makes the tree deep.
  - References use R41's text: `Revenue!B3`, `'Sales by region'!B3`,
    `Chart1.key`, `Orders[Name][3]`, `Sales[1][2]`, and a plain `B3` for a
    cell of the formula's own block's Grid. A plain cell in a named item's
    formula answers `invalid_reference`. A cell's shape with row 0 or
    a leading zero (`A0`, `A01`) answers `invalid_reference`: rows start at
    1. A quoted name that R13 forbids and nothing holds (`'A1'`, `'TRUE'`,
    `'123'`, `'A1'!B3`) answers `invalid_reference`.
  - Function calls `NAME(arg, arg)`. An argument can be left empty
    (`TESTFN(1,,2)`) and is written back that way. Text directly
    followed by `(` is always a function name, so `Name.key(1)` is the
    unknown function `NAME.KEY`. Function names may hold `.` and `_`, and
    unknown ones are stored uppercase.
  - Space intersection isn't supported.
  - Text that doesn't parse answers `invalid_formula`: a stray or missing
    token, an unclosed quote or bracket, or a wrong number of arguments.

  - Ranges: `B3:C5`, `Revenue!B3:C5`, whole columns `B:B`, whole rows `3:3`,
    a List's items `Series[2:5]`, an Array's rows `Arr[2:5]` (every column),
    a sub-rectangle `Arr[2:5][1:2]`, `Arr[2:5][1]` or `Arr[2][1:2]`, a Table
    field's rows `Orders[Name][2:5]`, and a whole field `Orders[Name]`, which
    grows with the table. Each is one range reference. `:` between anything
    else answers `invalid_formula`, except that both ends may name the same
    block: `Revenue!A1:Revenue!B3` is read and written `Revenue!A1:B3`.
     Range ends are put in
    order: `C5:B3` is stored and written `B3:C5`, and `Series[5:2]`
    `Series[2:5]`. Ends that cross only once resolved (a
    copied `$A$2:C3` pasted above row 2) cover the lines between them, as in
    Excel.
  - Grid references use `$` (`$A$1`, `A$1`, `$A1`). A relative part is stored
    as an offset from the formula's slot. A formula that isn't in a Grid cell
    measures its offsets from A1, so its relative references act as fixed
    positions written without `$`. Table, List,
    Array and property references are always absolute.
  - A reference that can't be stored as an address is refused with R41's
    kind: a field the Table doesn't have answers `missing_field`, a bracket on
    a value that isn't a List, Array or Table answers `invalid_reference`, a
    cell past the grid's limits answers `out_of_range`. A key or position
    that just isn't there yet is stored as it is, as in R50, and reads as
    `#REF!`. A missing key or a blank cell is
    "nothing there yet" for every step: `.key`, `[n]` and `[Field]` after it
    (`Chart1.series[2]`, `D9[1]`) are stored as written, since a later value
    can hold a List.
  - A name nothing holds is stored as an unresolved name, with its steps
    (keys, positions, cells and field names). It evaluates to `#NAME?`. When a
    block, table or named item takes that name, the reference binds to its id
    and each step is checked; a field binds to its field id. From then on a
    rename follows the id. A step that doesn't fit gives `#REF!` at
    evaluation; binding never refuses. Unresolved names are the only
    references held as text.
  - A step that doesn't fit what it steps into (after binding, or after the
    value changed) is written `#REF!` in the text, as a broken reference is. The stored
    reference keeps its steps, so undoing the change that broke it, or a
    value they fit, brings the text back.
  - Names are looked up without case (R87). Functions come from a function
    table the compiler is given (name, id, how many arguments); it doesn't
    own them. A name not in the table compiles to an unknown-function node,
    which gives `#NAME?`.
  - The rebuilt text has no spaces except one after each `,` between function
    arguments. Names take their current spelling; cell references, function
    names, TRUE, FALSE and error literals are uppercase. A number is the
    shortest text that reads back as exactly the same number: plain digits
    from 1e-7 up to 1e21, and the `1E+21` form outside that. Text, then tree, then text gives the same text again.
  - A broken reference (its lines deleted, its block or named item removed,
    or a relative position off the grid) is written `#REF!` in the text, as
    in Excel. The stored reference keeps its id and its deleted mark, so undo
    brings it back. A reference to a block with no `_name` answers
    `unnamed_block` for the text. A call whose
    function id the given table lacks is written `#REF!` in its place.

- **R56.** A formula filled across many slots that is the same relative to each
  slot is stored once and shared.
  Compiled trees are kept once per document by content, so the same formula
  typed or filled in many slots points at one tree.
- **R57.** When the engine can't find what a reference points at, the result is
  `#REF!`.
- **R58.** Volatile functions (`NOW`, `TODAY`, `RAND`) recalculate after every
  edit and whenever the app asks. The function table marks which functions
  are volatile; a formula that calls one anywhere in its tree is volatile.

  - The function table the engine is given says, for each function, how many
    arguments it takes, and for each argument whether it takes a value or a
    reference and whether it is evaluated eagerly or lazily (as IF needs). It
    also marks spilling functions (R84) and holds each function's code. A
    function without code answers `not_built`. A call whose id the table
    lacks gives `#REF!`, and an unknown function `#NAME?` (R55).
- **R59.** Formula functions are written one at a time, each against its
  contract in FORMULAS.md. The engine's other code never adds functions.
- **R59a.** Until a function is written, it has a **shape**: its name, the
  least and most arguments it takes (the most may be any number), and the
  flags R58 lists where the shape needs them (lazy or reference arguments,
  volatile, spilling). Every function the app knows by name has a shape,
  copied as data from the app's function list, and every shape has the same
  body, the **stub**: it returns its first argument as it is, evaluated the
  way the shape hands it over (a range gives its value, an Array or a List).
  A call with no arguments returns Empty. Too few or too many arguments fail
  R55's shape check (`invalid_formula`), and a name with no shape stays
  `#NAME?`. `SPILL` is a shape marked as spilling, so the spill mechanism
  works while its body is the stub. Each stub is replaced when its function
  is written.

- **R245.** Left-out functions show an error. Adds to R59a and R165.
  AVERAGEA, MAXA, MINA, STDEVA, STDEVPA, VARA and VARPA, which R165
  excludes, have no shape: a call shows `#NAME?` with the reason
  `unknown_name`, like every other name Grid doesn't have, never its first
  argument. The formula is kept as its text. A file that calls one opens as
  before and shows the error, and so does a workbook imported from Excel.

- **R148.** Arguments a function only inspects. A
  function can take an argument as `inspect`: it is handed where the
  argument points, never its value. ISREF and ISFORMULA take one. A
  reference written as the argument, in parentheses or not, is filed like
  any other, so inserted and deleted lines, Names, renames and edits reach
  the formula, but the calculation order doesn't count it as a read:
  `=ISREF(A1)` in A1 is TRUE, while `=ISREF(A1)+A1` still shows `#CYCLE!`
  (R83). A reference inside a calculation (`ISREF(A1+1)`) is read as ever.
  The function learns whether the argument is a reference and whether its
  slot (a range's first) holds a formula. Anything stored that a formula can
  point at is a reference: a cell or range even when it holds an error, a
  property, a block, a List item, an Array element, a Table cell or field,
  and a Name, whether it holds a reference or a value of its own. Not a
  reference: a value, a calculation, an array written in the formula, a
  function's answer, a deleted reference, a name nobody has, a
  property, item, row or field that isn't there, and `B3#` when B3 holds no
  formula (it is one when B3 does, whatever it answers). The argument's
  value can't be asked for (`invalid_reference`), so the stub (R59a) of a
  function whose first argument is an inspected reference returns Empty.

## Styles and validation

- **R60.** `styles` is one shared dictionary. Each look is stored once, with
  fonts, fills, borders, alignments, protections and number formats each kept
  once. A style id points at one look.
  A look is the set of its part ids. Adding a look that already exists answers
  its existing id. The engine doesn't interpret part fields: each part but the
  number format is an Object of properties. Two parts are the same when they
  have the same keys with the same values: keys compare without case (R27) and
  their order is ignored. The first spelling and order are kept. Numbers
  compare by their bits, with 0 equal to -0; NaN is never stored. Style ids
  start at 1, are never reused, and unused looks are kept for now. No style is the absence of an id. A slot, row, column or field
  pointing at a style id the dictionary doesn't have answers `missing_style`;
  id 0 is never stored and answers it too.
  An empty look, with no parts, answers `invalid_shape`: it never gets a style
  id, because no style is no id.
- **R61.** Number formats are format code text with up to four sections:
  positive;negative;zero;text. The engine checks only their shape and never
  formats a value.
  Sections are split on `;` outside double quotes, `[...]` and `\` escapes.
  The shape is right when there are no more than four sections, every quote
  and bracket is closed, brackets don't nest, and no `\` ends the code.
  Anything else answers `invalid_format`. A format is kept once, by its exact
  text. `_` and `*` take the next character,
  the same way `\` does: `_;` doesn't split a section, and a `_` or `*` that
  ends the code answers `invalid_format`. An empty section is allowed.

- **R62.** A value with rows and columns (Grid, Table, Array) can hold row
  styles and column styles. Rows and columns inserted into a Grid start with
  no style and no size; copying a neighbouring line's look is the app's job, in
  the same transaction (R100). A Table row's style and height move with the
  row. A Table column's style and width are kept by field id.
- **R64.** Only Grids and Tables have row heights and column widths. Lists and
  Arrays don't. Sizes are stored as whole 4 px units.
  A size is any whole number of 4 px units, 0 included. Whether sizes have a
  range is not ruled here.
- **R219.** The range of a size. Replaces R64's
  "Sizes are stored as whole 4 px units" and "A size is any whole number
  of 4 px units, 0 included", and R109's "in 4 px units". A row height or column width is a whole number of 8 px
  steps from 0 to 255, so 0 to 2,040 px. `set_line_size` with a larger
  size answers `out_of_range` and changes nothing. The engine has no
  smallest size: the app keeps its own (32 px columns, 16 px rows) and
  what a size of 0 means. A line with no size set has the app's default.
  The rest of R64 and R109 stands: Grids and Tables have sizes, Lists and
  Arrays don't, and the command's shape on the wire is unchanged (R112).
  Several `set_line_size` operations in one transaction are one undo
  step (R100), which is how a resize of many lines is sent.
- **R63.** A cell shows its own style, else its row's style, else its column's.
  For a Grid cell and an Array element, that is the row style, then the column
  style. For a Table cell, the row's style, then the field's style. Every other
  slot has only its own style. Asking for the shown style of a whole block,
  which isn't a slot, answers `invalid_reference`.
- **R65.** `validations` is one shared table of validation objects. A slot
  points at one by id.
  A validation object is stored as an Object, kept once by content as in R60,
  and its fields aren't checked when it is stored. Ids start at 1 and are
  never reused. Its fields:
  - `allow`: `any`, `whole`, `decimal`, `list`, `date`, `time`,
    `text_length` or `custom`: Excel's kinds only;
  - `op`: `between`, `not_between`, `equal`, `not_equal`, `greater`, `less`,
    `at_least` or `at_most`;
  - `min`, `max` and `value`: the limits. Each can be a formula (R32);
  - `options`: for a list, a List of values, or a reference whose values are
    the options;
  - `multiple`: several picks allowed. `op` then counts how many were picked;
  - `custom`: a formula. The value passes when its result is TRUE;
  - `required`: Empty fails. Without it, Empty passes;
  - `dropdown`, `input_message`, `error_message` and `style` (`stop`,
    `warning` or `info`). The engine only stores these four; they belong to
    the UI. A slot pointing at a validation id the table
  doesn't have answers `missing_validation`.
- **R66.** The engine checks validation. Whether a slot passes is calculated and
  kept in memory, like a formula result, and recalculates when its inputs change:
  the slot's value or any limit. The engine never
  refuses an edit because of validation: stopping a value is the app's job,
  through `style`. There is no `weekdays`, no text
  `format` (email, link, phone) and no `text` kind: only Excel's kinds are
  checked, and a field the check doesn't use is only stored. Relative grid parts in a validation
  formula are measured from the validated cell, as in Excel.
- **R67.** A comment is an Object anchored to an address. It holds a list of
  messages, and each message is an Object with at least content, person and
  timestamp. More fields can be added later; the engine only stores them.
  A comment has a stable id, never reused (R11). Comment ids start at 1, like
  style and validation ids, and id 0 is never stored. Its Object keeps the messages
  under the key `messages`, as a List of message Objects; other keys can sit
  beside it. A comment always has at least one message. A message missing `content`, `person` or `timestamp`, or holding
  Empty under one of them, answers `missing_property`. Only the keys' presence is checked, not their values' kinds. A comment id the document doesn't have answers `missing_comment`. The
  anchor is stored as it is, even when nothing is at it, as in R50. When Grid
  rows or columns are inserted or deleted, anchors move like named references
  (R42); an anchor in deleted lines is kept and marked deleted.

## Grids

- **R70.** A Grid is stored in slices one column wide and 1,024 rows tall. A
  slice exists only once something is in it. The height of 1,024 rows was
  confirmed by a local benchmark.
- **R71.** A slice keeps only its filled cells until it is mostly full. Then it
  keeps a seat for every row. The size and the threshold are confirmed by a
  benchmark. "Mostly full" is more than half: the 50% threshold was confirmed
  by a local benchmark.
  A slice goes back to keeping only its filled cells once it falls to half
  the threshold, so it doesn't switch on every edit.
- **R72.** Grids can't be sorted. To sort, put the data in a Table.
- **R73.** Tables sort and insert rows through a row order list, so rows don't
  move in memory. A sort by a field follows Excel's ascending order: numbers
  and dates, then text (case-folded, R87), then booleans, then errors. Empty
  always comes last, in both directions. The sort is stable. Descending
  reverses everything except Empty, which stays last. Within numbers and dates, kinds sort in this order: numbers; dates and
  datetimes on one timeline (a date counts as midnight); times; durations.
  Values of one kind, or on that timeline, compare directly. FALSE comes before
  TRUE. All errors sort as equal. Containers (Object, List, Array, Table) come
  after errors and before Empty, all equal to each other.
  `reorder_rows` with a list that doesn't name each position exactly once
  answers `invalid_shape`.
- **R140.** Table fields. `insert_field` adds an empty field with the
  name the app gives, before a position (from 1; one past the last puts it
  last); its id is the next unused one (R11), and the answer lists it as
  made, kind 7. `delete_fields` removes the fields with the ids given, each
  with its cells, column style and width; a Table keeps at least one field,
  so deleting every field answers `invalid_shape`. `rename_field` changes a
  field's name (R25: `name_taken`, `invalid_name`). `move_field` puts a
  field at a new position (from 1), with its cells, column style and width.
  A field id the Table doesn't have answers `missing_field`, a position past
  the end `out_of_range`, and an address that doesn't hold a Table
  `invalid_reference`. References name fields by id (R43): none is
  rewritten, a rename changes only the text they show, and one to a deleted
  field gives `#REF!` until undo puts the field back with its id. A later
  field with the same name has a new id, so it doesn't bring them back. Each
  operation goes in the change record as the Table's value before and after
  (R109). On the wire: a field id is 4 bytes, a position 4 bytes, a name
  text, `delete_fields`' ids a count then the ids.

## Dependencies and recalculation

- **R80.** The dependency graph is kept in memory and never saved. It maps
  each slot to the formulas that read it, using the addresses from R40.
  An edit recalculates exactly the slots it affects, in dependency order, and
  nothing else. A name nothing holds is filed under its name: when something
  takes it, the formulas waiting for it bind (R55) and recalculate. A shared
  formula (R56) has one tree but a result for each slot. Validation formulas waiting for a name bind and check again the same
  way.
  A formula's dependencies are fixed by its text, as in Excel: both branches of
  a lazy argument count, whichever one runs. So `=TESTIF(TRUE,1,A1)` in A1
  shows `#CYCLE!`.
- **R81.** Range references in Grids, Arrays and Table row slices are filed
  under the grid slices they cover (R70). A change only checks the ranges filed
  under its own slice. A List's items are filed the same way, as one column.
- **R82.** Formula results, spills and indexes are kept in memory. The file may
  save results so a large file opens fast, but they are always recalculable.
  When lines are inserted or deleted (R42), results, validation answers and
  spills move with their cells through the same shift, and read stale until
  the next recalculation; those in deleted lines go.
- **R83.** Cycles are caught wherever they happen. Every slot in the loop shows
  `#CYCLE!`, and the error lists them all. The loop's slots share one list.

  Strongly connected groups are found, not only the first loop a search walks
  into. A slot that reads a looping slot from outside the loop gets that
  slot's `#CYCLE!` value; it isn't part of the loop.
- **R84.** A spill is the formula slot's result, drawn over the slots next to
  it. Spilled values are never stored in those slots.
  Nothing spills by itself: a formula that returns an Array or a List keeps
  the whole value in its own slot. A result spills only when the person wraps
  it in the `SPILL` function, for example `=SPILL(TESTSEQ(5))`. `SPILL` is a formula function (R59); the engine gives the mechanism:
  the function table marks a function as spilling, and a spilling function's
  result is laid over the cells next to the formula's Grid cell, an Array as
  its rectangle and a List down one column.
  `SPILL` spills only in a Grid cell; anywhere else it returns its value
  unchanged: a spill never happens inside a List or an Object value, only in
  a Grid cell. Only an outermost `SPILL` spills: one inside a larger formula (`=1+SPILL(…)`) gives
  its value unchanged.
  `B3#` (and `Revenue!B3#`) reads the whole spill from its formula's cell, as
  in Excel: the value the spill holds. When B3 doesn't spill, or its spill is
  held back, it is `#REF!`. `#` follows a Grid cell only; anything else
  answers `invalid_formula`.
  A range that covers a spill's own cell reads it as the spill's first element,
  which is what the cell shows.
- **R85.** A spill never overwrites. Spilling into a slot that holds something
  gives `#SPILL!`, and the error names the blocking slots. A slot holds something when it holds a formula or a value that
  isn't Empty; a cell with only a style or validation doesn't block.
  A spill that would cross the Grid's edge gives `#SPILL!`, and a spill of an
  empty List or Array gives `#CALC!`. Of two spills that would overlap, the
  one whose formula's cell comes first in reading order (row, then column) is
  drawn, and the other gives `#SPILL!` naming it. Blocking slots are looked at
  before other spills. None of this depends on which was calculated first.

- **R142.** A spill that feeds itself (R85). A spilling formula whose spill would
  change a cell it reads, directly or through other cells and other spills,
  is a loop: its cell shows `#CYCLE!`, naming itself, and nothing spills. A
  cell its spill would change is one of its spill's cells other than its
  own, or a cell of a later spill that R85 blocks once this one is drawn.
  The formula is judged as if its own spill weren't drawn, so the answer
  doesn't depend on the order of calculation or on what the cells held
  before. Its area is held back, as a blocked spill's is: its cells read
  Empty, `B2#` is `#REF!`, and an edit inside the area looks again. A cell
  or an earlier spill in the way still gives `#SPILL!` first (R85). Undo
  recalculates, so the loop comes and goes with the change.

## Values in arithmetic

- **R86.** Empty counts as 0 in maths and as "" in text, like Excel. `COUNT` and
  `ISBLANK` still see it as Empty.
  Coercion follows Excel's, with no locale:
  - text that is a plain decimal number turns into that number; any other
    text gives `#VALUE!`;
  - TRUE is 1 and FALSE is 0 in arithmetic;
  - comparisons between different kinds follow the R73 sort order, and text
    comparison ignores case (R87);
  - errors pass through every operator, and the leftmost error wins;
  - dates, times, datetimes and durations follow the date maths table
    . `+` and `×` work either way round:
    | Operation | Gives |
    | --- | --- |
    | date ± days | date |
    | date − date | days, a number |
    | datetime ± duration | datetime |
    | datetime − datetime | duration |
    | time ± duration | time, wrapping at midnight |
    | duration ± duration, duration × or ÷ a number | duration |
    | duration ÷ duration | a number |
    Anything else is `#VALUE!`. Days are whole, since a date is a whole
    number of days (R88): a date plus a fraction of a day is "anything else".
    Dividing by zero is `#DIV/0!`. Joining one with `&` as text is not ruled
    here (the engine doesn't format, R2; see R237);
  - maths on Lists and Arrays works item by item, as in Excel: every operator, and unary `-` and `%`. A side of one row or
    one column is repeated across the other, and past the end of a shorter
    side an item is `#N/A`. Two Lists, or a List and a single value, give a
    List; anything with an Array gives an Array. A List counts as one column,
    and a range is read as an Array. An error inside stays in its item.
    Operators on Objects, Tables and Grids are not ruled yet;
  - in a comparison, Empty counts as the other side's zero: 0, "", FALSE, or 0
    of that kind against a date, time, datetime or duration.
- **R87.** Text comparisons and name lookups ignore case. Names and keys
  compare by Unicode default case folding, with no locale: `ΟΔΟΣ` matches
  `οδος`, and Turkish İ/i and I/ı stay distinct pairs (`I` matches `i`; `İ`
  and `ı` match neither).
- **R89.** Error kinds follow Excel (`#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`,
  `#NAME?`, `#NUM!`, `#N/A`, `#SPILL!`, `#CALC!`) plus our own (`#CYCLE!`). The
  list can grow, through this file.
  A request the engine doesn't carry out is answered with one of these engine
  error kinds: `not_built` (a later step builds it), `unspecified` (no rule
  covers it yet, P2), `name_taken`, `invalid_block_name`, `missing_block`,
  `missing_sheet`, `missing_field`, `grid_not_allowed`, `too_deep` and
  `out_of_range`. Also `missing_property`, `invalid_name` and `invalid_shape`
  , `invalid_reference` and `unnamed_block` (R41). Also `cycle` (R50) and `deleted_reference` (R42). Also `invalid_format` (R61), `missing_style` (R60), `missing_validation` (R65) and `missing_comment`
  (R67). Also `invalid_formula` (R55). Also `record_mismatch`
  (R104). Also `timeout` (R90).
- **R88.** Dates and times have no time zone. In memory they are numbers. In the
  binary file they are stored as numbers too, as in memory. The file format
  itself is deferred, so no file is written or read yet. In memory: dates are
  days since 1970-01-01; times are milliseconds since midnight; datetimes are
  milliseconds since 1970 with no time zone; durations are milliseconds.


- **R136.** Replaces R86's coercion of text and booleans in arithmetic and its
  cross-kind ordering in comparisons: calculation is strictly typed.

  - Text never turns into a number: `"2"+1`, `"2"*3`, `-"2"` and `"2"%` give
    `#VALUE!`, and so does text read from a slot. The stored value doesn't
    change: `"007"` stays text.
  - TRUE and FALSE never turn into numbers: `TRUE+1` gives `#VALUE!`.
  - Joining with `&` is unchanged: `"Total: "&5` gives text.
  - Empty is unchanged: 0 in maths, "" in text, and in a comparison the other
    side's zero (R86).
  - Dates, times, datetimes and durations follow the date maths table as
    before; its plain side is a number, never text or TRUE/FALSE.
  - Comparing different kinds: `=` gives FALSE and `<>` gives TRUE; `<`, `>`,
    `<=` and `>=` give `#VALUE!`. Number, text, boolean, date, time, datetime
    and duration are each their own kind, so a date against a number is a
    different kind. Text still compares without case (R87).
  - A condition (what IF, AND, OR and NOT read) takes only TRUE or FALSE.
    Empty counts as FALSE, an error passes through, and anything else gives
    `#VALUE!`. One shared helper reads it; the functions themselves follow
    R59.
  - Lists and Arrays still work item by item, and a type error stays in
    its own item. Errors still pass through, the leftmost first (R86, R89).
  - Sorting (R73) and validation checks (R66) still order different kinds as
    before: only the comparison operators change.
  - This differs from Excel: an imported sheet that relies on `"2"+1` or
    `TRUE+1` shows `#VALUE!`.
- **R141.** Errors that say why. An error
  value may carry a reason: a code (text), the function that set it, the
  argument (from 1, or 0 for none) and up to four plain values (literals:
  no containers, errors or Empty). Codes are free text: a function writer
  picks its own, and the app has a sentence for the codes it knows and a
  plain one for the rest. A function sets a reason with `Call::fail(kind,
  code)`, then `.argument(n)` and `.with(value)`; the engine fills in where
  the error started (the formula's slot) and the function's name. An error
  a function passes on keeps its reason and start. A reason never changes
  a result: error handling, comparisons, sorting and spills look only at
  the kind (R89). The engine sets two reasons itself: `a1_in_table` (an A1
  reference or range in a Table, R43, R44, with its text as written) and
  `unknown_name` (a function or name that doesn't exist, with its text).
  Every other error the engine makes has no reason. The engine sends codes
  and values; the app writes the sentence. Reasons are calculated, so they
  are never saved (R33) and undo brings them back by recalculating.
  Cell info's error detail adds, after the names, the reason (0, or 1 then
  the code as text, the function as Text or Empty, the argument as 4
  bytes, a count, then each value as a lone value) and the trace (a count,
  a byte that is 1 when steps were cut, then each address). The trace is
  the slots from the one asked about back to where the error started,
  found when cell info is asked, never while calculating: from each slot
  it steps to the anchor of the spill the slot shows, or else to the first
  reference of its formula, in reading order, that holds the same error.
  A range steps to its first slot in reading order holding it, a value
  read whole to the item inside it, `B3#` to the anchor, and a Name read
  through is a step of its own before where it points. A trace holds at
  most 32 steps: a longer one, or one that can't be followed to the start,
  keeps its first 31 and the start, and says it was cut.
- **R145.** Replaces R136's condition bullet for Lists and Arrays. A
  condition that is a List or an Array is read item by item: each item is
  TRUE, FALSE, Empty (FALSE), an error (passed through) or anything else
  (`#VALUE!`), a List or Array inside an item included. IF and NOT give one
  answer per item, in the condition's shape: a List for a List, an Array of
  the same size for an Array. An answer value that is a List or Array is
  matched item by item as maths is (R86): a single value is used for every
  item, one row or one column is repeated across the other, and past its
  end an item is `#N/A`. AND and OR read every item and give one answer: AND
  is TRUE when every item is TRUE, OR when any is, as Excel's do over a
  range. Nothing spills by itself (R84): the answers spill through `SPILL`.
  Shared helpers read it (`Call::conditions`); the functions follow
  R59. Objects, Tables and Grids as conditions are ruled by R164.
- **R146.** A validation on a whole line. A Grid's row or column, or a Table's
  field, can hold one validation id, stored once and kept by position as
  row and column styles are (R62), a field's by field id, so it covers rows
  added later. `set_line_validation` sets or clears it, as `set_line_style`
  does (R109); a Table's rows, an Array and any other value answer
  `invalid_reference`, a line past the edge `out_of_range`, an id not in the
  table `missing_validation`. A cell is checked against its own validation,
  else its row's, else its column's or field's. A Grid cell that holds
  nothing (no formula, an Empty value) isn't checked by its lines'
  validation, so a required column doesn't flag empty cells; a Table cell
  is, so a required field flags an empty one. The window's validations lane
  gives the validation that applies, a line's on its empty cells too. A
  validation whose fields don't fit them (for example, a limit of another kind) flags
  nothing: the cell passes. A line's validation goes in the
  change record: a Grid's line by line, a Table's as its slot's value
  before and after (R101).
- **R147.** A seventh question, `uses`. The page sends a validation id (4 bytes); the
  engine answers where it sits: a count, then each range in the reference
  shape. It reads the stored ids, not a window, so a block of any size
  answers. Blocks come in id order, then named items. Inside a value: a
  Grid's rows that hold it, then its columns (R146), each run of
  neighbouring lines as one range open to the end; then
  its cells as rectangles (each column's runs of rows, joined across
  neighbouring columns with the same run: few, though not always the
  fewest); a Table's fields in order, each the whole field open to the end
  when the field holds it, then its cells in runs of rows; a List's items
  in runs; an Array's elements as rectangles; any other slot as its own
  address. A range of one position is the address alone. It lists where the
  id is stored, not where it applies: a cell with its own validation under a
  line that holds this one is still inside the line's range. An id not in
  the table answers `missing_validation`.

- **R149.** `copy_cells` between Grids, Tables, Lists and Arrays. Either
  block's `data` may be a Grid, a Table, a List or an Array. Positions count
  from 0, rows then columns: a Table's columns are its fields in order, a
  List is one column. Records are copied whole (R31), formulas with their
  relative parts counted again from where they land (R55), and every target
  position ends up as its source, so a blank source clears its target. A
  Table pasted into a Grid brings its field names as a header row above
  its rows. Into a Table, columns go by position from the target field on;
  a column past the last field adds a field named after the source field
  when the Table doesn't have that name, else `Field N` by its position
  from 1, as the app names new fields, with N raised until the name is
  free; a row past the last row adds a row. Into a
  List only the first column goes, the rest is cut; items past the end are
  added. Into an Array everything is cut to the Array's size. A source
  rectangle past what is there, a List's column other than the first, or a
  target position past the end (a Table's rows or fields, a List's items,
  an Array's size) answers `out_of_range`. A paste into a Table, a List or
  an Array goes in the change record as the value before and after, as
  R140's Table operations do; into a Grid, cell by cell.
- **R204.** `fill` continues a rectangle of cells along one side, as a copy
  or as a series, in one step.
  Adds to R149. It takes the block, the source rectangle (rows and
  columns, from 0), a direction (down, up, right, left), a count of lines
  and a mode. The target is the `count` lines next to the source on that
  side, as wide as the source; it is written as `copy_cells` writes (R149),
  into a Grid, a Table, a List or an Array, so every target position is
  replaced, rows or fields are added where R149 adds them, and what R149
  refuses answers `out_of_range`, as does a fill up or left past the
  start. A count of 0 changes nothing. Each line of the source that runs
  along the direction (a column for down and up, a row for right and
  left) is continued on its own. Mode `copy` repeats the line: the cell
  `p` places on from the line's first cell is a copy of the source cell
  at `p` modulo the line's length, records whole (R31), formulas with
  their relative parts counted again (R55). Mode `series` follows Excel's
  AutoFill, the default for every case. A formula always copies, a blank stays blank, and so does
  anything not named here (TRUE and FALSE, errors, Objects, plain text).
  The other cells of a line are sorted by what they are, each kind one
  series whatever stands between its cells, and each cell keeps its
  place in the pattern: Numbers; Dates; date-times; times; durations;
  texts that count (the same text around a whole number at the end, or
  failing that at the start, of at most 15 digits); names of one
  built-in list (English months and days, long and short). A series of
  two or more Numbers, Dates, date-times, times or durations goes on by
  its common step, or, when the steps differ, along the least-squares
  line through them, rounded to 15 significant digits for Numbers and to
  the whole unit otherwise; Dates and date-times that fall on the same
  day of the month with one steady step in months go on by that many
  months (so also by years), cut to the month's last day. Times wrap at
  midnight. One Date or date-time alone goes on by a day and one time by
  an hour; one Number or duration alone repeats. A counting text goes on
  by the step of its numbers (by 1 alone), keeps its digits' width
  (`Item 01`, `Item 02`), shows a count below zero without its sign,
  turns `1st` into `2nd`, `3rd`, and goes round 1 to 4 after `Q`, `Qtr`
  or `Quarter`. A name goes on through its list, round and round, by the
  step of its places (by 1 alone), in the case given (all capitals, all
  small, or as the list spells it); `May` is the short month unless
  another long month name stands in the line. A record's other keys
  come from the source cell at the same place in the pattern. Up and
  left run the same series backwards. Mode `series_from_one` is `series`
  with one difference, for Excel's Ctrl-drag: a Number alone goes on by
  1. The engine works out no preview of a fill: the values exist once
  the fill is applied. A fill is one operation, so one transaction and
  one undo step (R100).
- **R246.** A fill has a last row in every kind of block. Adds to R204. In
  a Table or a List, which have no last row of their own, a fill down past
  row 1,048,576, a Grid's last row, answers `out_of_range`. The size of a
  fill is checked before anything is written, so one that is too big changes
  nothing. An Array still takes what fits (R149). Pasting and inserting rows
  have no such limit.
- **R150.** Sorting a Table by a field that holds formulas. `sort_rows` orders a formula by its result as
  last calculated, in R73's order, and each formula moves with its row, as
  every cell does; references into the Table stay by position (R43). A
  formula with no result yet (set earlier in the same transaction, or not
  reached by a recalculation cut short, R90) sorts as Empty, last.
- **R151.** List literals. `[` where a value starts opens a list literal: constants between
  `[` and `]`, split by commas, each one as an array literal's element may
  be. `[]` is the empty List. Anything else inside (a reference, a sum, a
  call, a nested list or array, a `;`, an empty item) answers
  `invalid_formula`. It evaluates to a List of those items, works item by
  item like any List, and counts as one nesting level (R90). The tidy
  text puts `, ` between items: `=["Base", "Upside"]`. The array constant
  `{1,2;3,4}` is unchanged and still makes an Array; a List and a
  one-row Array stay two kinds (R20).
- **R152.** Validation rules follow inserted and deleted lines. Replaces R65's "kept once by content"
  for validations: `add_validation` gives every object a new id, and equal
  rules are never merged; styles keep R60. When lines of a Grid are
  inserted or deleted, each place that holds a rule with a formula (a
  slot, a Grid's row or column, a Table's field) has the rule's references
  shifted as a cell formula's are (R42, R55), measured from that place: a
  cell from where it was and where it goes, a whole row or column from
  its line, with its relative parts across the line kept as they are (the
  row above stays the row above for every cell of a column), a Table's
  field and any other slot from its own origin. References into deleted
  lines become `#REF!`, which flags nothing (R146). When every place comes
  out the same, the rule changes under its id. When they differ, the
  places whose rule stays the same keep the id (else the first group, in
  document order, takes it), and each other group gets a new id with its
  rewritten rule, set on its places once the lines have moved: only the
  place that changed changes. A reference pushed past the edge answers
  `out_of_range` and nothing changes. The rewrites, the new ids and
  the shift are one change record, and undo withdraws the new ids (R100, R104). Places in deleted lines go with their lines.
- **R153.** Same-row references in a Table. `[@Start]`, or Excel's `[@[Start]]`, is the Start cell on
  the formula's own row of its Table; `Tasks[@Start]` is the same when the
  formula is in Tasks. It is kept by field and moves with its row, so an
  inserted, deleted or sorted row still reads its own cells; renaming the
  field shows the new name, deleting it reads `#REF!` until undone. Typed
  in a formula that isn't in a Table, `[@Start]` is refused: R153
  adds the engine error kind `outside_table` to R89's list, so the app can
  say it works only inside a Table. A field the Table doesn't have answers `missing_field`.
  `Tasks[@Start]` written outside Tasks has no row to match and reads
  `#REF!`. In a rule or a look the field is kept by name and read on
  the row of the cell being checked, so a field rule `>= [@Start]` checks
  each End against its own row's Start. The tidy text is `[@Start]`.
- **R154.** Cut and paste moves cells. `move_cells` takes what `copy_cells`
  takes, and the cells land as R149 puts them: whole records, with their
  styles and validations, into a Grid, a Table, a List or an Array, the
  same block or another. The source cells are left blank, except where the
  cells land on them. Every reference to a moved cell follows it: formulas,
  named items and comment anchors, whether the cell is a Grid's, a Table's,
  a List's or an Array's, and a Grid range all inside the moved cells moves
  with them into a Grid. A moved formula keeps reading what it read, so its
  relative parts are measured again from where it lands, and a reference to
  its old block's own cells names that block (`unnamed_block` when it has
  no name, R41); `[@Field]` taken out of its Table becomes that row's cell
  (R153). A reference to a cell the move writes over, or to one the target
  cuts off (a List's other columns, past an Array's size), reads `#REF!`,
  and so does a range all inside the cells written over; a comment on a
  cell written over goes. Any other range stays as it is, as in Excel.
  Validation rules follow too, place by place, as R152 does for lines
  : a cell's own rule is
  measured from where the cell is and where it lands, like the formula in
  it; a rule on a cell written over goes with it; a whole row's, column's
  or field's rule checks many cells, so only its references with no
  relative part follow. A rule whose places come out differently splits,
  and only the places that changed take the new rule. A look's formulas
  don't follow, as with lines (R152: looks keep R60). It is one
  transaction, so one undo step (R100).
- **R155.** Table filters. A Table keeps a
  list of filters, each a field id, an op and a value: `is`, `is_not`,
  `contains`, `more`, `less`, `filled` and `empty`. `set_filters` puts a
  new list in place of the old one, in one step; the filters go in the
  change record with the Table, as R140's Table operations do. A filter's
  field must be the Table's (`missing_field`), and its value must fit its
  op (`invalid_shape`): a literal for `is`, `is_not`, `more` and `less`,
  text for `contains`, Empty for `filled` and `empty`. Filters stay with
  their field by id, so moving or renaming it keeps them; deleting it
  removes them. A row shows when it passes every filter. A cell is read as
  it shows: a formula by its result as last calculated (R150), Empty when
  it has none yet. `is`, `more` and `less` compare as `=`, `>` and `<` do
  (R136), and a cell of another kind, an error, a container or an Empty
  cell never passes them; `is_not` passes exactly the cells `is` doesn't.
  `contains` passes text that holds the value's text, without case (R87);
  a number is never read as text, since the engine doesn't format (R2).
  `filled` passes any cell that isn't Empty, `empty` one that is. The
  rows shown follow the values: the outline answers each Table block's
  filters and the rows they hide by position, worked out as it is asked.
  Hiding changes nothing a formula reads: every function sees every row,
  and SUBTOTAL and AGGREGATE (R59) will skip the hidden ones.
  On the wire: the Table's address, a count, then for each filter its
  field id, the op as a byte (0 `is` to 6 `empty`, in the order above) and
  the value; the outline's block adds the same filter bytes and the
  hidden rows, a count then each row from 1.
- **R156.** What a bare block reference reads. A block's hidden property `_return` names
  what a reference to the block alone reads: `=Months`, bare `this` (R137),
  and a Name that points at the whole block (R50). When `_return` holds
  text, as stored and not as a formula's result, that names another
  property the block has (keys compare without case, R27), the reference
  reads that property, so `=Months` with `_return` `data` reads the List.
  Anything else (no `_return`, a property not there, `_return` itself, a
  number, a formula) reads the whole block as an Object, as before, and is
  never an error. Only the bare reference changes: `Months[2]`,
  `Months.total`, `Months!B3` and the address text (R41) read as they did.
  The engine treats no block kind differently: the app writes `_return`
  for its own kinds when it makes a block, and a plugin writes its own
  (R14). A bare reference is filed by what it reads (R80): the `_return`
  and the property it names, or the whole block when it reads the whole
  block. So `=this` in a block's other property is no cycle once
  `_return` names something else. When the `_return` changes, or the
  property it names comes or goes, the graph is filed again on the next
  recalculation, as for a Name. Duplicating a block copies its
  `_return` (R138), and undo puts it back (R101).
- **R157.** Every error value carries its reason.
  Adds to R141. Wherever an error value travels, its reason travels with
  it: in an evaluate answer (the formula bar preview), inside a List, an
  Array, a Table or an Object, and in a set_value's value. The error's
  bytes (R111) add the reason after where it started, as cell info writes
  it (0 for none). The window adds, after its lanes, a count, then for each
  filled cell whose error has a reason, its place among the filled cells
  (4 bytes, from 0) and the reason. A reason can also say the kind of
  value the function received, for one it can't show as a plain value: a
  function adds it with `.received(&value)`, which notes the kind of a
  container, an error or Empty and leaves a plain value to `.with`. The
  value itself is never kept. In a reason's bytes it is one byte after the
  values: 0 for none, else the kind's place in R20's list from 1 (Empty 1,
  Literal 2, Error 3, Object 4, List 5, Array 6, Table 7, Grid 8). The
  reason still never changes a result (R141).
- **R158.** Cell info answers any slot's flags. Adds to R112. After the spill, cell info writes the slot's
  flags byte, with the bits of the window's flags lane (1 stale, 2 fails
  validation, 4 under a spill, 8 has a comment, 16 is a formula), then the
  validation that applies to it in 4 bytes, 0 for none: the slot's own,
  else its row's or column's or its Table field's (R146), as the window's
  validations lane gives it. It works for every slot, so a Property, such
  as a form's field, answers whether it passes its validation (R66).
- **R159.** Renaming a property. The address
  ends in a key: a block's Property, or a key inside an Object value. The
  slot keeps its record and its place in the Object's order (R27). Every
  reference that steps through the key by name follows the new name:
  formulas anywhere (`Form1.growth`, `this.growth`, `Calc.growth` through a
  Name), validation rules (R152), Names holding a reference to the key or
  inside it, comments anchored there, and a block's `_return` that names it
  (R156). A reference that reaches the key only through a Name or through
  `_return` has no step to change. A formula that already named the new
  key, and read `#REF!`, reads it now. A key the Object doesn't have answers
  `missing_property`; a name another key has, ignoring case, `name_taken`;
  a name that isn't a plain key (R20), `invalid_name`. A block's `data`,
  `_name`, `_layout` and `_return` keep their names, and no key can take
  one (`invalid_name`). A change of case only changes the spelling: the
  key, and every reference, stays the same. It is one operation, so one
  undo step. On the wire: the address, then the name as text.
- **R160.** Evaluate with trial values.
  Adds to R112. An evaluate question can carry overrides: slots, each with
  a value it holds only for the time of the question. The engine sets them
  as `set_value` would, recalculates what they reach, evaluates the text,
  and reads each overridden slot's flags and validation as cell info gives
  them (R158), so a rule that reads the slot through other cells sees the
  trial value too. Then it puts the document back exactly as it was: no
  change record, no changes in any answer. An override that can't be set
  fails the question with its error, and nothing stays. On the wire the
  question adds, after its address, a count, then each override's address
  and value; the answer adds, after its value, a count, then each
  override's flags byte and its validation id in 4 bytes (0 for none), in
  the order asked. A count of 0 is evaluate as before.

- **R161.** Iterable values. Adds to R20 and R145. Lists and Arrays are iterable values;
  Grids and Objects are non-iterable values, so a function does not
  automatically traverse their contents. IF given an iterable condition
  produces the same size, as R145 specifies: a List of the same length or
  an Array of the same rows and columns. Functions with the same item-by-item
  role follow this shape rule. Whole Table classification, and whether this replaces 's
  IFERROR/IFNA growth exception, are still being clarified. This does not
  settle R145's open case about accepting whole-container conditions.

- **R162.** Adds to R161: a whole Table is non-iterable. Functions do not automatically traverse a whole Table's contents.

- **R163.** Replaces R161's pending IFERROR/IFNA growth exception; the
  iterable classification in R161/R162 remains. Item-by-item selection
  functions preserve the original iterable's kind and size. IFERROR and
  IFNA preserve their first argument's List length or Array dimensions;
  fallbacks do not enlarge or change the kind of that result. IF, IFS and
  SWITCH follow the same shape rule for their iterable selector. Scalars
  and singleton axes can repeat within that shape, and missing positions
  give `#N/A`. Scalar selection may still return the chosen whole value.
  Nothing spills automatically: only explicit outermost `SPILL` in
  a Grid cell requests placement in neighboring cells (R84).

- **R164.** Replaces R145's open case for whole-container Boolean conditions:
  a whole Object, Table or Grid used as a Boolean condition gives `#VALUE!`.
  These non-iterable values are not Booleans; functions do not inspect their
  contents or convert them to Boolean. The List/Array item-by-item behavior
  in R145/R163 remains. Other operators on whole containers are not ruled yet.

- **R165.** Adds to R136: function support must respect strong typing.
  Do not implement a function whose behavior violates that rule merely
  because Excel provides it. AVERAGEA, MAXA, MINA, STDEVA, STDEVPA, VARA
  and VARPA are excluded from. If a function proposed for
  exclusion has other useful behavior, explain concrete use cases and
  discuss a typed alternative or an explicit conversion before
  deciding it. A change of result type is not by itself implicit conversion:
  inspecting, counting and extracting typed values have distinct purposes.
  Existing function-specific approvals, including N under, remain;
  this rule approves no new conversion function or conversion behavior.


- **R166.** Adds to R165: deliberately requested explicit conversion is
  compatible with strong typing. N's approved Boolean-to-Number
  conversion remains useful, and explicit parsing of numeric Text through
  future VALUE/NUMBERVALUE work is approved in principle. Typed counting,
  inspection and extraction are also useful; a change of result type alone
  is not a reason to exclude a function. New parsing functions still need
  precise input, separator and failure contracts before implementation;
  this does not adopt Excel's full conversion rules. R136's implicit
  conversion ban and R165's seven A-variant exclusions remain.

- **R167.** Adds to R136 for criteria: criteria are
  scalar and typed. Bare numeric-looking Text stays Text; an explicit
  comparison string such as ">5" specifies a numeric condition, without
  converting stored data. Text matching is case-insensitive and supports
  wildcard patterns. Empty is distinct from empty Text; an error supplied
  as the criterion propagates. A List/Array criterion gives `#VALUE!`.
  Function details live in FORMULAS.md,.
- **R168.** Adds to R55/R80 for: corresponding data inputs
  must have identical rows and columns, else `#VALUE!`. A List is one column.
  No input is silently extended, so SUMIF(A1:A3,"Paid",B1) requires B1:B3
  explicitly. This preserves the existing static dependency rules rather
  than reading positions outside a written range.

- **R169.** Adds to R161/R162 for selection and rearrangement
  : TAKE, DROP and FILTER keep List inputs as Lists and Array
  inputs as Arrays. TRANSPOSE of a List makes a horizontal Array; scalar
  data is treated as a 1-by-1 Array. These functions preserve selected nested
  values whole instead of applying the F1/F2 Transform restriction; no nested
  contents are automatically traversed. Whole Grids, Objects and Tables stay
  non-iterable. Function details live in FORMULAS.md.
- **R170.** The lookup groundwork: functions read an
  argument by position with `Call::positions` (a Grid range, a List's items,
  an Array's rows or block or a Table field's rows read in place, nothing
  copied; any other argument is its value), search one row or column with
  `Positional::search`, and read the corresponding value, row or column
  with `get`, `row` and `column`, which never spill.
  - Matching is typed (R136): a key finds only values of its own kind, Text
    without case (R87), and an Empty key only Empty positions.
  - Exact, exact-or-smaller, exact-or-larger and wildcard matching (the
    R167 patterns, Text only). Nearest matches consider the key's own kind
    only.
  - Forward and reverse scans stop at the first match in their direction;
    of equal matches, forward gives the first and reverse the last.
  - Sorted searches halve data sorted kind by kind (numbers, dates,
    datetimes, times, durations, text, booleans, then errors and
    containers), ascending or descending, Empty last; they give what a
    forward scan gives. Sortedness is not checked. A wildcard key with a
    sorted search is refused (`wildcard_sorted`).
  - Errors and containers in the searched line never match and never stop
    a search.

- **R171.** Adds to R170: an index for repeated exact lookups. When a
  second exact forward or reverse search in one recalculation run reads the
  same column of a Grid range or Table field (32 positions or more, read in
  place), the run builds that column's index: each typed value's first and
  last position. Later exact searches there answer from it. The index is
  derived memory of one document: it exists only while a run lasts, never
  in history, records or the wire format. Evaluation only reads it and
  collects what it asks for (R131); the run builds between formulas. A
  result written anywhere in an indexed container drops its indexes, and
  every run starts and ends with none, so edits, moves, inserts, deletes,
  sorts and undo never meet an old one.

- **R247.** One lookup with many keys. Adds to R171. One call that
  searches the same column or row exactly for many keys may make an index of
  it for itself: once its searches have read as many positions as four times
  the line's length, the call indexes the line and answers its remaining keys
  from that. The index belongs to the call and ends with it, so nothing else
  sees it and no edit can come between. It also serves an evaluate question,
  which has no run. Every answer is what searching for each key alone gives.
  A formula whose references are worked out as it runs (R209) makes none, as
  it is rerun by what it read.

- **R172.** Lookup shapes, for the bodies
  built on R170:
  - Only the key (CHOOSE: the index) may be a List or Array; a List or
    Array in any other parameter gives `#VALUE!`.
  - One key gives one answer: the matched value, or, when the return range
    has several columns (several rows for a search along a row), the
    matched row (column) as an Array. A scalar key gives that answer itself.
  - A List key gives a List of answers, one per item; an Array key gives
    an Array of its own dimensions. When the answers are rows, an Array
    key of one column stacks them into one Array (key rows by return
    columns), and a List key keeps them as a List of Array rows; answers
    that are columns go side by side for an Array key of one row. Any
    other Array key with such answers gives `#VALUE!`. An empty key gives
    an empty result of its kind.
  - Each key is searched alone: its error, its `#N/A` or the fallback
    (used whole) sits at its own position and never fails the others.
  - The searched range is one row or column. The return range has the
    same length along the search axis, otherwise `#VALUE!`.
  - CHOOSE follows IF (R145): lazy branches, an iterable index item by
    item, collection branches lined up with it as maths lines up items
    (R86), so the result can be wider than the index.
  - The R170 API is enough: `Call::positions` read once per argument,
    `Positional::search` per key, and `get`, `row` or `column` for the
    answer. No engine addition.


- **R173.** Replaces R145's and R163's result size for IF, and states
  CHOOSE's (R172): their answer values that are Lists or Arrays line up
  with the condition (index) as maths lines up items (R86), and the
  result takes the size that gives: a side of one row or one column repeats
  across the other, past the end of a shorter side an item is `#N/A`.
  Lists and scalars alone give a List; anything with an Array gives an
  Array. Only answer values some item selects are evaluated, and only they
  size the result. IFS, SWITCH, IFERROR and IFNA keep R163.

- **R174.** extends the typed math contracts: first
  inputs transform Lists/Arrays one level under F1/F2, preserving kind and
  dimensions; secondary inputs (including ATAN2's y, chosen counts, radix,
  padding and ROMAN form) are scalar. GCD, LCM and MULTINOMIAL reduce all
  immediate Numbers across arguments, ignore Empty and reject non-number
  or nested items. Numeric transforms accept Numbers and existing R86 Empty;
  DECIMAL and ARABIC explicitly parse Text only. Out-of-domain or non-finite
  results give `#NUM!` and poles `#DIV/0!`; invalid Roman Text and ROMAN's
  numeric domain give `#VALUE!`, while invalid base Text gives `#NUM!`.
  Use Grid f64 arithmetic rather than forcing Excel's numerical artifacts;
  keep independent captures and record intentional differences separately.
  No placement without SPILL and no new engine capability.

- **R175.** The engine implements typed rankings, percentiles,
  moments, modes and paired statistics. Query values transform Lists/Arrays
  in their existing kind and size; datasets are read whole and settings are
  scalar, as FORMULAS.md's parameter table defines. Paired inputs
  match position counts rather than orientation, read row by row, and skip
  Empty pairs; non-numeric items and nested containers give #VALUE!. Existing
  errors retain their reasons. MODE.MULT returns a List in first-appearance
  order. Captures govern count/domain errors; f64 calculations and explicit
  SPILL follow /R84. No new engine capability is required.

- **R176.** The engine implements the 29 text functions
  over existing values and reads. Lengths, positions and SEARCH wildcard
  characters use extended grapheme clusters through unicode-segmentation.
  Primary text queries transform Lists/Arrays one level; FIND/SEARCH query
  their within_text argument. Their patterns and all other text/numeric/
  Boolean settings stay scalar. Joins reduce immediate items as ampersand
  represents them; TEXTSPLIT gives a List without a row delimiter and an
  Array with one, with Empty padding. Nothing places without SPILL.
  Text results are capped at 32,767 graphemes (#VALUE! beyond it). Explicit
  VALUETOTEXT/ARRAYTOTEXT conversion serializes R88's temporal kinds as fixed
  ISO text with no time zone; formats are detailed in FORMULAS.md.

- **R177.** The engine implements SORT, SORTBY, UNIQUE,
  CHOOSECOLS, CHOOSEROWS, HSTACK, VSTACK, TOCOL, TOROW, WRAPCOLS, WRAPROWS
  and EXPAND. They use R170 positional reads and preserve selected whole
  values, including nested values and original error reasons. Sorting is
  stable by R73, and uniqueness uses R170 typed key equality. Selectors
  keep the input's kind; CHOOSECOLS may select a List's one column only
  once. TOCOL and List-only VSTACK give Lists, TOROW one row, and other
  stacks, wraps and expansions give Arrays. New padding is Empty unless
  explicitly supplied. R90 limits and R84 explicit placement stay in
  force. FORMULAS.md, gives the full contract.

- **R178.** The engine implements the eleven array math
  functions in FORMULAS.md using existing typed reads and limits.
  SUMPRODUCT aligns equal shapes and the paired square sums align equal
  position counts. MDETERM and MINVERSE share a partial-pivot LU
  factorization. A zero pivot or a pivot below the rounding noise of
  its elimination corrections is singular. FREQUENCY gives a List,
  SERIESSUM maps only x, and matrix results are contained Arrays (R84).

- **R179.** The engine implements the 27 finance functions in
  FORMULAS.md. Eligible first arguments map over Lists and Arrays with
  contained results (R84). Schedules are consumed whole. Dated schedules
  pair matching position counts before skipping Empty pairs and use
  Dates (R88) with actual days over 365. RATE, IRR and XIRR share a
  bounded Newton and bracketing solver. Timing is 0 or 1 and VDB's
  optional switch is Boolean.

- **R180.** Local names. LET(name, value, …, result) and a
  LAMBDA's parameters are local names. A local name follows the spelling of
  Names: letters, digits and `_`, no leading digit, not all capitals and
  not `true`, `false` or `this`, so it never reads as a cell (`A1`) or a
  function (`SUM`); its case doesn't matter. Inside its LET or LAMBDA it
  hides a Name or block of the same spelling, except where `.`, `[` or `!`
  follows it, so `Orders[Amount]` still means the block. A LET name can't
  be written twice in one LET, and a LET ends with its result. LET values
  and a call's values are worked out once each, left to right, before the
  result. An error value nobody reads changes nothing, but a value past
  R90's limits fails the formula even when nothing reads it. A local name
  holds a value, never a reference. A value left out, in a LET or a call, is Empty, not 0, and
  ISOMITTED(name) is TRUE for it: ISOMITTED looks at the local name written
  in it and is FALSE for anything else. Optional parameters are written
  `[x]`. LAMBDA takes at most 253 parameters and LET 126 names.
- **R181.** Function values and calls. A value can be a
  function: a LAMBDA, or a built-in function's name written without
  brackets (`BYROW(data, SUM)`); its kind is Function (TYPE 128). It lives
  only while its formula is worked out: it is never stored, sent or kept,
  and it is no R20 kind. A function value is called by brackets after it:
  in place (`=LAMBDA(x, x*2)(5)`), by a local name, or after any call or
  bracket that gives one. A word in front of `(` is, in order: LET or
  LAMBDA; a built-in function, which always wins, as in Excel; a local
  name; a Name or block that could be one, called through the reference.
  That reference waits for the Name like any other (R55), so `=Tax(100)`
  written before a Name `Tax` exists reads `#NAME?` until it is made, and
  binds then. A word that can be neither stays an unknown function. A
  LAMBDA keeps the local names around it where it was written (closures)
  and works its references out from where its text was written: a Name's
  LAMBDA from the Name, as the Name itself would. A Name's LAMBDA may call
  itself by the Name's name. Calling with the wrong number of values gives
  `#VALUE!` (`wrong_argument_count`); calling a value that is no function
  gives `#VALUE!` (`not_a_function`), and an error passes through. An
  operator given a function gives `#VALUE!`. A formula whose own LAMBDA
  holds references is filed only by the Names it names; a formula reading
  a Name that holds a LAMBDA is filed by everything that LAMBDA reads, so
  a change to the cells it reads, or to the Name's LAMBDA, works out every
  caller again.
- **R182.** Functions left uncalled and calls too deep (within R90). A formula whose result is a function, at the top or as an
  item of a List or Array, gives `#CALC!` (`uncalled_function`) there. The
  result is filed and sent like any error. Function values call each
  other at most 1,000 deep, and one formula's calls use at most a set
  amount of the stack: 512 KB in the browser, where a plain self-call
  then goes about 280 deep and a heavier body less, and 1.5 MB on a native
  host. Past either, the call gives `#NUM!` (`calls_too_deep`, with how
  many calls deep it got); the engine never runs out of stack. Excel's
  limit is near 1,000 calls; a browser worker's own stack (about 1 MB in
  Chrome) runs out near 530 plain self-calls, so the browser keeps half.
  (Measured in Node and Chromium.)
- **R183.** The LAMBDA helpers. MAP, REDUCE, SCAN,
  BYROW, BYCOL and MAKEARRAY call a function value and keep one value from
  each call. Their data is read by position: a List is one column, an
  Array its rows and columns, any other plain value one position; an
  Object, Table or Grid is refused with `#VALUE!`, and data that is an
  error passes through. Each call's answer keeps one value at its
  position: a List, Array or other container there gives `#CALC!`
  (`one_value_per_position`), a function `#CALC!` (R182). Checks run in
  this order: refused data, sizes, data errors, the function, its
  parameter count.
  - MAP(data…, function) calls once per position with the value at that
    position of every input. Every input has the same rows and columns
    , a List of n matching an n × 1 Array, or `#VALUE!`
    (`sizes_differ`). The answer keeps the first input's kind and size:
    one value gives one value.
  - REDUCE([initial], data, function) and SCAN([initial], data, function)
    carry a value through the data row by row. Without an initial value
    the first call is given it left out (Empty; ISOMITTED is TRUE).
    REDUCE gives the last value, which may be anything; SCAN every step,
    in the data's kind and size.
  - BYROW(data, function) and BYCOL(data, function) give a List of one
    value per row or column, each passed as a one-row or one-column Array.
    Over a List, BYROW passes each item and BYCOL the whole List once.
  - MAKEARRAY(rows, columns, function) gives an Array whose element at
    each row and column, counted from 1, is the function's answer for
    them. The counts are scalar Numbers, truncated, at least 1
    (`count_below_one`) and at most R90's Array size (`#NUM!`).
  Everything stays in one cell until SPILL (R84).
- **R185.** Formulas are worked out on the engine's own stack (replaces
  R182's limits on how deep calls go; its `#CALC!` for a function left
  uncalled stands). Evaluation keeps its own stack of tasks and values in
  memory and never recurses on the host's stack, however a formula nests
  or recurses: a LAMBDA calling itself, directly, through a Name, through
  MAP, REDUCE, SCAN, BYROW, BYCOL or MAKEARRAY, or through a lazy argument
  (IFERROR, CHOOSE, IFS and the like). One formula's function calls go at
  most 100,000 deep, the same on every host; past that the call gives
  `#NUM!` (`calls_too_deep`, with how many calls deep it got). A built-in
  function that asks for an argument not worked out yet is run again once
  it is, so its code gives the same answer for the same arguments; a
  LAMBDA helper hands the engine its calls one at a time.
- **R186.** A recalculation runs in slices (replaces
  R90's paragraph on the time budget, whose other limits stand). The
  setting `set_budget` is now the slice length in milliseconds; none means
  one slice for the whole run. When a slice is used up, the run pauses
  between two steps, inside a formula too, and is kept: nothing it did is
  dropped or done again. The paused run owns what it needs, so it holds no
  part of the document, and questions are answered between slices.
  `continue` runs one more slice; with no paused run it starts one from
  the marks, which finds nothing to do when nothing is marked. An answer
  that ends with the run paused has the status `timeout` and its changed
  list follows, as before; each answer lists only its own slice's changes.
  While a run is paused, a formula reads stale when it is still marked or
  is downstream of one that is; until the engine has found what is
  downstream (once per run, in the next slices), every formula at or above
  the run's level reads stale. So no slot shows a value as final that the
  run could still change. `apply`, `undo` and `redo` cancel a paused run
  before they change anything: what it didn't settle stays marked, and the
  run after the edit starts from the marks. The end result always equals
  one run without slices over the same document. A record is made by its
  edit, never by a run, so undo stays one step per edit. The app's worker
  asks `continue` until the run is done; 4 ms slices are the recommended
  length (measured: a question waits at most about 4.4 ms; the cost is
  about 0.25%).
- **R187.** A time guard on each formula. While a slice length
  is set (the app drives the run, R186), a formula worked out for more than
  30 seconds, counted over every slice it took, pauses and holds the run. This adds the engine error kind `held`: the status of an
  answer that ends with the run held, followed by the changed list, then
  the formula's address and the milliseconds it ran (8 bytes). While held,
  `continue` does nothing more and answers `held` again; the formula and
  what reads it read stale; questions are answered. `keep_going` lifts the
  guard for that formula and the run goes on from the exact step where it
  stopped. `stop` gives the formula `#CALC!` with the reason `timed_out`
  and the milliseconds it ran, its readers go on with that, and the run
  goes on; the next time the formula is marked it is worked out afresh,
  with the guard again. An edit cancels a held run like any other (R186).
  `keep_going` and `stop` with nothing held act as `continue`. On the
  wire, `continue` is message 9, `keep_going` 10 and `stop` 11; each
  carries nothing and is answered like `recalc_volatile`. One built-in
  function's own work (one SUM over a million cells) isn't cut: the slice
  and the guard act after it.

- **R188.** The engine implements eleven older statistics names
  as the same functions as their modern names, with identical parameters,
  argument reads, types, shapes and errors. STDEV = STDEV.S, STDEVP =
  STDEV.P, VAR = VAR.S, VARP = VAR.P, COVAR = COVARIANCE.P, FORECAST =
  FORECAST.LINEAR, MODE = MODE.SNGL, PERCENTILE = PERCENTILE.INC,
  PERCENTRANK = PERCENTRANK.INC, QUARTILE = QUARTILE.INC and RANK =
  RANK.EQ. They may be passed as function values under R181. The formula
  printer keeps the name used. See FORMULAS.md,.

- **R189.** The engine implements twelve database functions
  under FORMULAS.md. The database and criteria use headers in their first
  row, or a Table's field names. Criteria reuse R167's typed matching,
  AND within a row and OR between rows. A blank condition matches
  anything. The selected field is scalar Text or a one-based Number.
  Numeric reductions and counting follow their plain functions' typed
  contracts. DGET gives one selected scalar, or the captured error for
  zero or multiple matches. Computed criteria under unknown headers
  give #VALUE! with a reason. No result places cells without SPILL.

- **R190.** The engine implements twenty engineering functions
  under FORMULAS.md. Fixed-width base conversions take Numbers for decimal
  input and Text digits for binary, octal and hexadecimal input; negatives
  use Excel's ten-digit two's complement. Bit operations take whole Numbers
  from 0 through 2^48−1. DELTA and GESTEP compare Numbers. CONVERT uses
  Excel's case-sensitive unit names and prefixes, with #N/A for unknown or
  incompatible units. Only the first argument transforms Lists/Arrays;
  settings stay scalar. Errors follow captured Excel cases and existing
  errors retain their reasons. Results stay contained until explicit SPILL.

- **R191.** Replaces R190 only for bit-shift boundary errors.
  Shift amounts truncate toward zero and must then be between -53 and 53,
  including when the Number being shifted is zero. A left shift whose
  result exceeds 2^48−1 gives #NUM!, including the large shifts for which
  Excel incorrectly returns zero. Captured Excel answers stay unchanged.

- **R206.** The 21 date/time functions follow their contract in
  FORMULAS.md. Date parameters accept Date and DateTime only;
  numeric serials and Time give `#VALUE!`. Time extraction also accepts
  Date (midnight), Time and DateTime. Invalid calendar values give `#NUM!`.
  The first input maps one level through Lists/Arrays, keeping kind, size
  and item errors (F1–F3); remaining controls are scalar, holidays are whole
  Date data with Empty ignored. Existing errors retain their reasons.
  DATE uses literal years 1–9999 and rolls months/days; TIME rolls at
  midnight. DATE, EDATE, EOMONTH and WORKDAY variants return Date, TIME
  returns Time, and the remaining functions return Number. Week modes,
  weekend codes, units and bases retain Excel's documented types and
  behavior, except DATEDIF MD uses the remaining actual days after the
  complete M months, with a clamped anniversary rather than Excel's
  negative or otherwise incorrect remainder. Shared Gregorian and day-count helpers
  implement bases 0–4 for reuse by; DAYS360's NASD treatment and
  YEARFRAC's US February treatment remain distinct where Excel differs.
  Results remain contained until explicit SPILL (R84).

- **R212.** The engine implements all 81 distributions, statistical tests and older names. First queried values map one level preserving List/Array shape; other controls stay scalar and cumulative is Boolean only. Tests read strict numeric data whole, ignoring Empty; paired T.TEST and PROB pair positions before skipping Empty and require equal counts (#N/A otherwise). Bessel orders and documented discrete counts truncate. Published numerical kernels are hand-written with direct tails and safeguarded inverse solvers; domain failures are #NUM!, bad types #VALUE!, and existing errors retain their origin/reason. Older names share the modern kernels and retain their documented argument order. f64 differences from unmodified Excel captures are recorded separately.

- **R205.** The engine implements GROUPBY and PIVOTBY, following their
  contract in FORMULAS.md. Group keys use typed
  lookup equality: Number 5 differs from Text "5", text ignores case with
  the first spelling retained, Empty has its own group, and key errors
  propagate. Groups sort in R73 order. Each aggregation calls a built-in
  function value or LAMBDA with the group's values as a List, following
  that function's strong typing. Corresponding row counts must match;
  filter_array is a column List/Array of Booleans of that row count.
  Numeric header, total, sort, relationship and relative-to modes follow
  their documented Excel contracts and independent captures, under S2/S5.
  Results are Arrays, including headers and totals, contained until an
  explicit outer SPILL. See FORMULAS.md,.

- **R209.** Reference-returning calls. A calculation has a transient
  result which is either a value or a resolved reference. References never
  become document values or wire values: a value consumer reads the result,
  and an inspecting consumer keeps its location without reading its cells.
  INDEX selects a reference when its input is one; a List or Array value
  selects values and keeps its kind for a selected whole axis. Zero selects
  an entire axis, positions truncate Number fractions, scalar settings reject
  containers and other kinds, and an out-of-bounds position gives #REF!.
  IF with a scalar condition preserves its selected reference. A colon joins
  two references within the same Grid into their enclosing rectangle.
  Metadata inspections make no value cycles; reference-returning calls file
  their controls and selected cells as reads, while source references remain
  filed for structural edits. ROW and COLUMN use positions within a block;
  a no-argument call requires a Grid cell. ROWS and COLUMNS count a reference,
  List or Array. ADDRESS uses the formula printer's quoting and only A1
  syntax. AREAS is one for a reference. FORMULATEXT prints the first cell's
  stored formula or gives #N/A. TRIMRANGE removes Empty outer lines only
  (empty Text is present); modes 0, 1, 2 and 3 mean neither, leading, trailing
  and both edges. An entirely Empty selected rectangle gives #CALC!.
  Existing errors retain their metadata and results stay contained (R84).
  This is the engine API designed under R148, not a wire extension.

- **R216.** Replaces R209 only for two capture-resolved edge cases. Under
  FORMULAS.md's S7, FORMULATEXT maps a
  multi-slot reference without reading the slots' values, retaining its
  supported reference geometry; one referenced slot gives scalar Text or
  #N/A. TRIMRANGE gives #REF! when requested trimming removes the entire
  extent, matching the fresh Excel captures. Modes 0,0 keep an entirely
  Empty reference unchanged. The earlier R209 text is retained.

- **R214.** The 28 bonds and securities functions follow their contract
  in FORMULAS.md. Date inputs use R206's Date/DateTime reader; numeric serials
  and other kinds give `#VALUE!`. Frequency and basis are scalar Numbers,
  with whole-number truncation, frequency 1/2/4 and basis 0–4 (the French
  depreciation functions support 0/1/3/4). ACCRINT's calc_method is Boolean.
  Only the first input maps one level over Lists/Arrays under F1–F3,
  retaining kind, size, positions and existing error provenance. COUPNCD
  and COUPPCD return native Dates; every other name returns Number. Coupon
  schedules share R206's Gregorian calendar and day counts, keeping their
  original month-end anchor. YIELD and the odd-coupon yields reuse R179's
  solver and return existing real roots rather than Excel convergence
  failures. Documented domains and accurate mathematics take precedence
  over verified Excel bugs; raw captures and individually
  justified differences stay in reference data. No wire, graph or temporal
  kind changes; results stay contained until SPILL (R84).

- **R210.** The engine implements SUBTOTAL and AGGREGATE, following their
  contract in FORMULAS.md. All codes
  exclude rows hidden by Table filters; no manually hidden rows exist.
  Function and option settings are scalar Numbers with the documented
  integer codes. SUBTOTAL's 1–11 and 101–111 use the same statistics today.
  AGGREGATE's 1–19 reuse the ordinary typed statistic implementations;
  14–19 take one dataset and a scalar k. Options 0–3 exclude source cells
  whose compiled formula contains a SUBTOTAL/AGGREGATE call (a known
  local built-in alias too), 4–7 include them;
  2/3/6/7 ignore Error values. Metadata and filter checks precede reading
  each source value. Excluded values create no value edge, while metadata,
  filter definitions and the needed filter-field values remain tracked.
  Reference-returning calls keep those source positions. Results are one
  Number (or the selected statistic's error), never an implicit spill.

- **R208.** The engine implements VALUE, NUMBERVALUE, DATEVALUE and TIMEVALUE
  as explicit Text conversions. Their contract in FORMULAS.md fixes the numeric
  grammar and locale: signed digits, grouping, decimal, exponent and percent,
  with scalar NUMBERVALUE separators using their first full Unicode scalar
  character; no currency, date or Boolean guessing or unconfigured-separator fallback.
  DATEVALUE accepts ISO calendar dates and returns Date; TIMEVALUE accepts
  hh:mm[:ss] and returns Time. Date/Time arithmetic reuses R206's Gregorian
  calendar and R88 native values. Bad syntax/types give #VALUE!, and existing
  errors keep their provenance. The first input maps one level preserving
  List/Array kind, size and item errors (F1–F3); results remain contained until
  SPILL. NumberSeparators is a temporary parser setting, not a new value kind
  or command. A later ruling leaves TEXT,
  FIXED and DOLLAR unavailable: calls report not_available_yet without reading
  their inputs rather than echoing the first input. No format-code reader, machine locale, wire
  kind or presentation computation is added.
- **R207.** The engine implements NOW, TODAY, RAND, RANDBETWEEN and
  RANDARRAY.
  The app supplies one RecalcContext for each new calculation: finite whole
  UTC milliseconds, a signed offset in minutes east of UTC, and a 64-bit seed.
  UTC and projected local wall time must remain within R88's calendar.
  NOW returns local DateTime and TODAY local Date, with no time zone stored.
  RAND returns a Number in [0,1). RANDBETWEEN maps only its first input,
  requires a scalar numeric upper bound, preserves the captured rounding of
  ordered fractional bounds and gives #NUM! when bottom exceeds top.
  RANDARRAY takes scalar controls and Boolean whole_number, returns a contained
  Array, and enforces documented min < max under. Whole-number Array
  bounds must be integral. Only explicit SPILL places values elsewhere.
  Random streams derive from the supplied seed, numeric slot position and
  an owned draw counter. A whole-formula retry starts the same stream again;
  a true slice or Keep going resumes its saved counter. New edits and undo
  receive new app inputs; questions, continuations and failed edits do not
  replace them. Inputs and counters are calculation state, never stored
  document values or undo records. The engine reads no wall clock or entropy.
  R112's existing Apply, Undo, Redo and RecalcVolatile command frames may append
  one part-1 section: f64 UTC milliseconds, i32 offset minutes, u64 seed,
  little-endian, with the existing 8-byte framing/alignment. Command and reply
  tags stay unchanged. Old contextless frames retain their original bytes;
  they reuse a previously supplied valid context. Before any is supplied,
  volatile bodies give #NUM! with missing_recalculation_context. Invalid
  context frames are refused before mutation. No context is accepted on
  questions, Continue, KeepGoing, Stop or Open. The app begins the first
  calculation after a successful Open with RecalcVolatile and journals it
  with its inputs. The Open replaces the previous journal; its first
  calculation is not a workbook edit.

- **R215.** The 26 complex functions use Text such as `"3+4i"`, without a new
  value kind. An actual Number is a real complex number; Boolean and temporal
  values give `#VALUE!`, malformed complex Text `#NUM!`. One parser and one
  printer serve every function; coefficients print up to 15 significant
  digits. Explicit `i` and `j` suffixes cannot mix (`#VALUE!`). The first
  input transforms one level, keeping List/Array kind, shape and item errors;
  later inputs stay scalar. IMSUM and IMPRODUCT instead reduce every immediate
  complex item in every argument, ignoring Empty and rejecting nested values.
  Existing errors keep their origin and reason. Results stay contained until
  explicit SPILL. Independently verified mathematical corrections follow,
  with differences recorded beside unchanged Excel captures.

- **R211.** uses Rust's Unicode regex syntax. REGEXTEST,
  REGEXEXTRACT and REGEXREPLACE map only their Text input over Lists and
  Arrays (F1–F3). Controls are scalar and errors retain their origin (R89).
  REGEXEXTRACT returns the first match, a List of all matches, or a List
  of capture groups from the first match. No match gives #N/A; an unmatched
  group is #N/A at its own position. Asking for groups from a pattern with
  none gives #VALUE!. REGEXREPLACE counts occurrences forward or backward,
  keeps the source when that occurrence is absent, and supports numbered
  and named capture substitution. All results stay contained (R84).
  Look-ahead, look-behind and backreferences are rejected with distinct
  reasons. Patterns have input and compilation limits. Repeated exact
  searches share a work budget per call so they cannot grow without bound
  inside a recalculation slot. The raw Excel captures and documented Grid
  differences are kept separately.

- **R213.** regression and forecasting follow.
  Regression reads complete typed rows, skips Empty training pairs and uses
  the shared LU solve. LINEST and LOGEST return 1 or 5 rows. TREND and
  GROWTH preserve an explicit single-predictor query, or return one result
  per row in a one-column Array when several predictors are supplied.
  Paired row counts and query predictor widths must match. ETS fits additive
  innovations on a uniform Number or Date timeline after applying the
  selected duplicate aggregation and gap completion. Queries preserve shape
  and take the timeline's kind. Settings remain scalar and typed. Results
  stay contained until explicit SPILL. Independent regression and published
  ETS calculations account for recorded Excel differences under.

## Edits and undo

- **R100.** One person's action is one transaction. A transaction is a list of
  operations from the command list, applied in order, all or
  nothing: if one fails, the document is exactly as it was and the answer is
  the first error (R89).
  A refused transaction leaves the document exactly as it was, the id
  counters of blocks, named items, sheets and comments and the style and
  validation tables included: the next add gets the id the refused one
  would have had. Internal caches, such as interned keys and compiled
  formula trees, may keep what they learned, because nothing outside can
  see them.
- **R101.** The app sends only the new values. The engine answers with the
  changed list (R107) and a change record: the before and after of
  everything the transaction stored: slot records (input, style id,
  validation id), properties with their key's place and spelling (R27),
  blocks, named items, sheets, comments, looks and validation objects added,
  names held unresolved (R55), line shifts with what a delete took out
  (R42), and line styles and sizes (R109). Changes that follow from another one are in it too: references bound
  when a name is taken (R55, R80) and references moved by a line shift (R42).
  It never holds results, which are recalculated (R33).
- **R102.** That answer is a sealed change record. The app stores it for undo
  and hands it back, but never reads inside it. It is a value in memory until
  the engine's language gives it bytes.
- **R103.** The engine never keeps old states.
- **R104.** `undo` applies a record backwards and `redo` forwards; each answers
  a new changed list. A record has to fit: before applying, the engine checks
  that the document holds the side the record starts from, "after" for undo
  and "before" for redo, one change at a time. If it doesn't, the engine
  answers `record_mismatch` and changes nothing, so a wrong stack in the app
  can't corrupt the document. Recalculation after an undo or redo is the same
  as after any edit.
  The fit check also covers names: a record that would put back a block,
  named item or sheet whose name something else has taken since doesn't
  fit. Every claim is checked before anything is put back, and a record
  that doesn't fit changes nothing.
  The same goes for ids still in use: a record that would withdraw a look or
  a validation object that a slot, row or column still points at doesn't
  fit, since that would leave a dangling id (R60, R65). Only an out-of-order
  undo can meet this. And "changes nothing" includes the order of a block's
  keys and of the sheets, which out of order may not be where the record
  says.
- **R105.** Undoing a remove brings back the same ids: block, named item,
  sheet, field, comment and key. Ids are never reused (R11), so nothing else
  can have taken them. Undoing an add frees nothing for reuse. A look or
  validation object the transaction added is withdrawn by undo: its id stays
  taken and redo puts it back under that id.
  Ids can't be taken again, but names can (R104). Withdrawing added looks and
  validation objects is accepted.
- **R106.** Settings are not edits. Setting the time budget (R90) and
  recalculating volatile functions now (R58) are commands of their own, never
  operations in a transaction, never in a change record, and never undone.

- **R107.** The changed list names the blocks touched; for each Grid, the
  rectangles of cells whose record or result changed, recalculation included,
  with the area of any spill drawn from them before and after (R84); the
  address of every other slot whose record or result changed (property
  paths, and named items by their address, R40); and the sheets and comments
  added, changed or removed. A line shift names its Grid from the first
  shifted line to the edge. It says whether recalculation finished inside the
  time budget (R90). The page uses it to decide what to read again.

  A named reference's result is what it points at, so the list names the
  named item (by its address) when that changes, through other named items
  too.
- **R108.** An operation can refer to something an earlier add in the same
  transaction created as "new #k", where k is that add operation's index in
  the transaction, counting from 0. It can stand wherever the operation takes
  a block, named item, sheet, comment, style or validation id: an address's
  root, a reference's target, and the style and validation ids of every slot
  the operation carries. The engine puts in the real id when it applies the
  operation, so the record holds real ids only. A "new #k" that doesn't
  point at an earlier add of that kind answers `invalid_reference`. "Add a
  block and fill it" is one transaction and one undo step (R100). An add that
  finds a look or validation object already there (R60, R65) counts: "new
  #k" is the id it answered.
  "new #k" means something only inside `apply`. A "new #k" id anywhere else
  answers `invalid_reference`; lookups that answer nothing rather than an
  error (`block`, `named_item`, `comment`, a style or validation) find
  nothing under it.
- **R109.** `set_line_style` sets or clears a row's or column's style id on a
  Grid, Table or Array (R62); `set_line_size` sets or clears a row's height or
  a column's width, in 4 px units, on a Grid or Table (R64). Each takes the
  address of the slot holding the value, an axis and a line. A Table's
  columns are its fields, by position; its rows by position too. A line past
  the value's edge answers `out_of_range`, a size on an Array
  `invalid_reference` (R64), and a style id not in the dictionary
  `missing_style`. They go in the change record like everything else (R101):
  a Grid's line by line, a Table's or Array's as its slot's value before and
  after.
- **R184.** `set_comment` changes a comment where it stands. It puts an Object in place of the comment's whole Object, as
  `set_property` does for a property (R31), and keeps the comment's id and
  anchor, even an anchor whose place was deleted (R42). One op covers a
  resolve or reopen (a key such as `resolved_by` beside `messages`), an
  edited message and a removed reply. R67 still holds: `messages` is a List
  of one message or more, each an Object with `content`, `person` and
  `timestamp`; no messages, an empty List or a message lacking a key
  answers `missing_property`, and anything but message Objects in the List
  `invalid_shape`. A comment id the document doesn't have answers
  `missing_comment`. The change record holds the comment before and after
  (R101), so it is one undo step.
- **R239.** A Table field may be calculated: it holds a formula, kept by
  field id, and every cell under it has that formula. `set_field_formula`
  sets, changes or removes it. Setting it replaces what the cells held;
  removing it leaves them Empty; each is one undo step. A row added by any
  operation is calculated. A write to a calculated cell answers
  `calculated_field`, and so does taking its content away with `move_cells`;
  its style and validation can change. `copy_cells`, `fill` and `move_cells`
  into a Table skip calculated cells, and answer `calculated_field` when every
  cell they would write is one. The field's formula is rewritten wherever a
  cell's formula is. In a locked block `set_field_formula` answers
  `block_locked`, and added rows are still calculated. This adds the engine
  error kind `calculated_field`.
- **R240.** Undo records for a Table's rows. Adds to R101. `insert_rows`
  and `delete_rows` go in the change record as the rows added or removed, each
  with its position, cells, style and height. `sort_rows` and `reorder_rows` go
  in as the change of order. `set_filters` goes in as the Table's filters before
  and after, which replaces R155's "the filters go in the change record with the
  Table, as R140's Table operations do". None of them records the rest of the
  Table. A record fits (R104) when the Table is there, has the fields and the
  number of rows the record starts from, and holds the rows or filters the
  record would take away; a change of order also checks that the rows stand in
  the order it starts from. Otherwise the answer is `record_mismatch` and
  nothing changes. R140's field operations, and pastes and fills into a Table
  (R149, R204), still record the Table's value before and after.
- **R241.** `PREVIOUS([@Field])` is the field's cell one row above the
  formula's own row, and `NEXT([@Field])` one row below. Adds to R153 and
  R154. A second argument, a whole number of 1 or more written in the formula,
  is how many rows. The first argument is one same-row field (R153) and nothing
  else. Any other argument answers `invalid_neighbour`. Both are references to
  one cell, kept by field and distance: they are known before anything is
  calculated and are never volatile. They count rows by position, those a
  filter hides included, so after a sort, an insert or a delete they read the
  new neighbour. Where there is no row they read Empty. Outside a Table they
  answer `outside_table`. In a rule or a look the field is kept by name, as
  R153 keeps it. A formula moved out of its Table keeps the cell it read, or
  `#REF!` when there was none. The tidy text is `PREVIOUS([@Field])` and
  `PREVIOUS([@Field], 12)`. This adds the engine error kind
  `invalid_neighbour`.
- **R242.** A Table that is a block's `data` may have an opening row: the
  block's hidden property `_opening`, an Object with one entry per field, `f`
  and the field's id. The place one above the first row, as `PREVIOUS` (R241)
  counts, is the field's entry there, or Empty when there is none. It is not
  one of the Table's rows: it has no position, and sorting, filters, ranges and
  row operations leave it alone. An entry holds a value or a formula of its
  own, also in a calculated field (R239).

## Commands

The command list (P4). Every command the engine takes is named here, and
only here, in code font.

Changing the document: `apply` (a transaction, R100), `undo` and `redo` (a
change record, R104), and `open` and `save` (a file's bytes, R112). The file
format is deferred (R88), so `open` and `save` answer
not built.

Settings, never in a transaction or a record (R106): `set_budget` and
`recalc_volatile`.

The operations a transaction holds (R100). Each slot operation takes an
address (R40):

- `set_value`: sets a slot's input to a value. Its style and validation stay
  (R31). A slot not there yet (a blank Grid cell, a new key) starts with
  neither.
- `set_formula`: sets a slot's input to formula text, which the engine
  compiles for that slot (R55). Its style and validation stay.
- `set_property` sets a property's whole record (R31), and `remove_property`
  removes it. The address ends in a key.
- `set_style` and `set_validation` set or clear a slot's style id or
  validation id (R60, R65).
- `add_block`, `rename_block`, `move_block` (sets the input of the block's
  layout property, R15) and `remove_block`.
- `add_name`, `change_name` (what it holds), `rename_name` and `remove_name`
  (R50).
- `add_sheet`, `rename_sheet` and `remove_sheet` (R10). Removing a sheet
  removes only its entry: the engine doesn't read a block's layout (R2), so
  blocks placed on it are the app's to move or remove in the same
  transaction.
- `add_comment`, `add_message` and `remove_comment` (R67).
- `insert_lines` and `delete_lines`: rows or columns of a block's Grid (R42).
- `insert_rows`, `delete_rows`, `sort_rows` and `reorder_rows`: a Table's rows
  (R73).
- `copy_cells`: copies a rectangle of Grid cells, whole records (R31), to a
  top-left cell of a Grid, for paste inside the app. Each target cell ends up
  as its source cell, so a blank source clears its target. A formula keeps
  its relative references as offsets from its slot (R55), so they move the
  way Excel's do; one that lands off the Grid gives #REF! (R55).
- `set_line_style` and `set_line_size`: a row's or column's style or size
  (R109).
- `add_style` and `add_validation`: a look or a validation object for its
  table (R60, R65). One already there answers its existing id and changes
  nothing.
- `copy_block`: duplicates a block under a new name, at a new layout (R138).
- `insert_field`, `delete_fields`, `rename_field` and `move_field`: a
  Table's fields (R140).
- `insert_items` and `delete_items`: a List's items. `insert_items` puts values before a position
  (one past the last puts them last); `delete_items` removes a count of
  items from a position, and later items move up (R26). References to items
  stay by position (R44, R55): none is rewritten, and a position past the
  end reads #REF! as any position outside the value does (R41). A position
  past the end answers out_of_range, an address that doesn't hold a List
  invalid_reference. Each goes in the change record as the List's value
  before and after. On the wire: a position 4 bytes, `insert_items`' values
  a count then the slots, `delete_items`' count 4 bytes.
- `set_line_validation`: a Grid row's or column's, or a Table field's,
  validation (R146). On the wire as `set_line_style`: the address, the axis,
  the line from 1 and the validation id, 0 for none.
- `move_cells`: moves a rectangle of cells, as cut and paste does (R154).
  On the wire as `copy_cells`.
- `set_filters`: puts a list of filters in place of a Table's (R155).
- `set_field_formula`: sets, changes or removes the formula of a Table's
  field (R239). On the wire: the Table's address; the field id, 4 bytes;
  then the formula as Text, or Empty to remove it (R111's kind byte, then
  the text). A Table with calculated fields travels as value kind 15: what
  kind 12 holds, with their cells Empty, then a count and each calculated
  field's id, 4 bytes, and formula text. In the outline each block ends,
  after its column looks (R229), with the calculated fields of its data's
  Table: a count, then each one's id, 4 bytes, and formula text. In the
  file such a Table is tag 64 (R195): its length, then what tag 14 holds,
  with their cells Empty, then a count and each calculated field's id and
  formula, a text id. So the format becomes 0.9 with a step that changes
  nothing (R231), and each formula is saved once.
- `rename_property`: renames a key where it stands; what reads it follows
  (R159).
- `set_comment`: puts an Object in place of a comment's, keeping its id
  and anchor (R184). On the wire: the comment id, 4 bytes, then the
  Object.
- `copy_blocks`: duplicates several blocks in one step; references
  between them point at the copies (R203).
- `fill`: continues a rectangle of cells along one side, as a copy or
  as a series (R204). On the wire: the block, 8 bytes; the first and last
  row and the first and last column, 4 bytes each; the direction, 1 byte
  (0 down, 1 up, 2 right, 3 left); the count, 4 bytes; the mode, 1 byte
  (0 copy, 1 series, 2 series from one).
- `set_sheet_hidden`, `set_sheet_color` and `move_sheet`: a sheet's
  hidden flag, tab colour and place in the tab order (R217). On the wire,
  each starts with the sheet id, 4 bytes; then `set_sheet_hidden` a byte
  (1 hidden, 0 shown), `set_sheet_color` the colour as Text or Empty
  (R111's kind byte, then the text), and `move_sheet` the place, 4 bytes,
  from 1.
- `set_sheet_locked`: locks or unlocks a sheet (R222). On the wire: the
  sheet id, 4 bytes, then a byte (1 locked, 0 not).
- `set_settings`: puts an Object in place of the workbook's settings
  (R224). On the wire: the Object, as R111 writes one.
- `add_named_style`, `set_named_style` and `remove_named_style`: the
  workbook's named styles (R225, R226). On the wire: `add_named_style`
  the name as text, then the look's style id, 4 bytes;
  `set_named_style` the named style's id, 4 bytes, the name, the look's
  style id; `remove_named_style` the named style's id. `add_style` ends
  with the id of the named style the look is based on, 4 bytes, 0 for
  none (R226).

Every adding operation answers the id it made, in order. A later operation
of the same transaction can name it as "new #k" (R108).

Running a recalculation in slices, never in a transaction or a record
(R186, R187): `continue`, `keep_going` and `stop`.

Who is asking, a setting as the first two are (R221): `set_access`.

## The engine's language

The layout below is the engine's byte language. Every number is little-endian.
Positions on the wire (rows, columns, items, elements, table rows, lines)
count from 1, as in display text (R44); 0 never reads as a position.

- **R110.** The engine and the app talk in one compact binary format, not
  JSON. One message is a 16-byte header, a text table, then the body:
  - header: `GE2`, the version byte (1, R120), the kind (2 bytes), flags (2
    bytes, 0), the request id (4 bytes), the body length (4 bytes: every
    byte after the header);
  - a request's kind is its message number (R112); its answer's kind is the
    same number plus `0x8000`. An answer carries its request's id. A message
    that doesn't read is answered with kind `0x8000` alone, the request id
    when the header is whole and starts with `GE2` (0 when it doesn't), and
    the status that fits: `unspecified` for bytes that don't read,
    `invalid_shape` for a value that can't be stored (an Empty Grid out of
    place, a number that isn't finite), `out_of_range` for a position or
    setting past its limits, `too_deep` for nesting past R90's limit, and
    `invalid_reference` for a reversed range;
  - the text table: a 4-byte count, count + 1 offsets of 4 bytes (the first
    is 0, each next one where a piece ends), then the UTF-8 bytes, padded with
    zeros to an 8-byte line. Everywhere else a piece of text is its 4-byte
    number in the table, and each piece is in the table once;
  - the body is sections. Each starts on an 8-byte line with an 8-byte frame
    (the content's length in 4 bytes, the part byte, three zeros) and is
    padded with zeros to the next line. An ask has one section per question,
    its part byte the question's number; every other message has one section
    of part 0;
  - every answer section starts with a status byte: 0 for ok, else the
    engine error kind (R89) by its place in that list, from 1. After
    `unspecified` come 4 bytes: the number of the unruled case it hit (P2). `not_built`
    names no part on the wire.
- **R111.** One value is a kind byte and its payload. Containers hold values
  inside them, down to the depth limit (R90):

  | Kind | Byte | Then |
  | --- | --- | --- |
  | Empty | 0 | nothing |
  | Number | 1 | 8-byte number |
  | Text | 2 | 4-byte text number |
  | Boolean | 3 | 1 byte, 0 or 1 |
  | Date | 4 | 4-byte signed days since 1970-01-01 |
  | Time | 5 | 4-byte milliseconds since midnight |
  | Datetime | 6 | 8-byte milliseconds since 1970, no zone |
  | Duration | 7 | 8-byte milliseconds |
  | Error | 8 | 1-byte error kind (by its place in R89's list, from 1: `#NULL!` 1, `#DIV/0!` 2; 0 is free), then where it started (an address) |
  | Object | 9 | count, then each key's text number and value, in order |
  | List | 10 | count, then each value |
  | Array | 11 | rows, columns, the count of filled elements, then each one's row, column and value |
  | Table | 12 | count of fields, each one's id and name, row count, then each row's values in field order |
  | Empty Grid | 13 | nothing; write-only |
  | Formula | 14 | the formula's text (a text number), inside a value or as a slot only |

  A number, datetime or duration that isn't finite (NaN, ±infinity) is
  refused with `invalid_shape`, since none is ever stored (R60), and -0 is
  read as 0.

  A Grid is never sent whole: the page reads it through windows (R112), and
  a Grid in an answer answers `invalid_shape`. The app makes a block's Grid
  with the write-only kind 13, an empty Grid, which the engine takes only as
  a block's `data`, in a `set_property` on `data` of a block. Anywhere else it
  answers `invalid_shape`. A value sent
  on its own (an evaluate answer) carries the flags byte first (R112). Inside
  a value, slots carry their inputs only; styles and validation ids inside
  containers aren't sent.

  A formula inside a value (a validation object's limits and `custom`, a
  property's value, a named value) goes as kind 14 and its text, both ways
  . On `apply` the engine compiles it before
  the value is stored, and text that doesn't compile refuses the
  transaction (`invalid_formula`, R100); an answer prints each stored
  formula back as its text (R55's tidy text). A formula in a validation
  object or a look is checked against a cell (R66): its text is
  written as if that cell were A1, a bare `B3` means the checked cell's own
  block, and the engine measures it from each cell it checks. Any other value can't hold a Grid on the wire, so a formula
  inside one never sits in a cell: its relative parts count from the first
  cell, as a named item's do. A bare `B3` there means the block the value
  is stored in; a named value or a comment is stored in no block, so its
  cells name their block (`Revenue!B3`). Kind 14 is a slot's input,
  never a value of its own: as a value (`set_value`, an evaluate answer) it
  answers `invalid_shape`. A cell's own formula still goes by `set_formula`
  and comes back through cell info.

  The reference shape, used everywhere (windows, cell info, resolve, find,
  edits, errors, changed lists): the root byte (0 none, 1 a block and its
  8-byte id, 2 a named item and its id in 8 bytes), the count of steps, each
  step (1 key: its text number; 2 item: position; 3 element: row, column; 4
  cell: row, column; 5 field: the field id, row), then 0, or 1 and a range's
  last position in the last step's shape (an item; a row and column; a
  field's row), or 2 and that last position with a 0 part where the range
  runs to the end of its line: a whole line or field, open to the end, from
  its first line (`A:A` is A1 then 0 rows and column 1; `2:3` is row 2,
  column 1 then row 3 and 0 columns; `Orders[Name]` is the field's row 1
  then 0), or 3 and nothing more: the spill of
  the cell the steps end at (`B3#`), or 4, an axes byte (1 the rows are one
  position, 2 the columns are; a clear bit is a span even when its ends are
  equal) and an element range's last position. Byte 4 is written only when
  byte 1 would read back differently, so `Prices[2:2][1:3]` and
  `Prices[2:2][3]` stay spans while `Prices[2][1:3]` keeps byte 1
  . Keys travel as text, so the page needs no table of key ids.
  A stored range goes as its first position and its last, and every
  reference sent comes back exactly: equal first and last element positions
  read as one position under byte 1, different ones as a span. Nothing the
  parser accepts answers `unspecified`; a deleted reference answers
  `deleted_reference`
  (R42). A reversed range (rows 9 to 2) is refused with
  `invalid_reference`, on the wire and in `apply`.

  Only `apply` gives keys their ids (R40). Every other request only looks
  keys up, so a key the document doesn't have is simply missing, and a
  question, or a refused or unreadable request, leaves the key table exactly
  as it was. A count, length or offset that doesn't
  fit its 4 bytes fails the message with `out_of_range`.
- **R112.** The page asks; the engine answers each request once, with the same
  request id, and never sends anything unasked. The six questions are
  `outline`, `window`, `cell_info`, `resolve`, `evaluate` and `find`.

  Messages, by number: 1 ask (a list of questions), 2 `apply` (a
  transaction), 3 `undo`, 4 `redo`, 5 `open`, 6 `save`, 7 `set_budget`, 8
  `recalc_volatile`. Questions, by number:

  | Question | Number | The page sends | The engine answers |
  | --- | --- | --- | --- |
  | outline | 1 | nothing | each block (id; its name as Text or Empty; its layout's value, which holds its sheet, R15; what its `data` holds: 0 nothing, 1 Grid, 2 Table, 3 anything else; that data's rows and columns; a Table's fields as id and name), each named item (id, name, 0, or 1 and a status and its reference), each sheet (id, name), each look (id, five parts each as 0 or 1 and an Object, the number format as Text or Empty), each validation object (id, Object), each comment whole: its id, its anchor (a status and a reference) and its Object, which holds its messages |
  | window | 2 | block id, first and last row, first and last column, the lanes wanted | see below |
  | cell info | 3 | an address | formula text as Text or Empty; each reference in it: start and end in UTF-16 units, its resolve status and shape; 0, or 1 and the error detail (kind, where it started, a cycle's or a blocked spill's addresses, the unbound names); 0, or 1 and the spill's first and last row and column and whether it is drawn |
  | resolve | 4 | reference text, the address it sits in | status (0 ok, 1 missing, 2 deleted, 3 not bound yet, 4 bad text), what it points at (0 nothing, 1 grid region, 2 table field, 3 whole table, 4 list items, 5 array region, 6 property, 7 named value, 8 block), the shape, rows and columns |
  | evaluate | 5 | formula text, the address it sits in | the flags byte and one value, without saving anything; stale when any result waits to be recalculated |
  | find | 6 | text, options (1 match case, 2 whole text, 4 search formulas too), where to look (an address, or none for the whole document) | each match: its address, the text it was in, start and end in UTF-16 units |

  A window holds the block's size (a Grid's used rows and columns; a Table's
  rows and fields), the row heights and column widths in view (count, then
  line and units), the table's fields in view (count, then id and name), the
  count of filled cells and a lanes byte. Then, each starting on an 8-byte
  line: positions (4 bytes each: the cell's place in reading order inside
  the window, from 0), kinds (1 byte each), values, and the lanes asked for, in this
  order: styles (4 bytes, the shown style, R63, 0 for none), flags (1 byte:
  1 stale, 2 fails validation, 4 under a spill, 8 has a comment, 16 is a
  formula), validations (4 bytes, 0 for none). A cell is filled when it is
  stored, lies under a drawn spill, carries a comment, or sits in a styled
  row or column. A window over a Grid past its limits, or of more than
  1,048,576 cells, answers `out_of_range`, so a styled line can't fill
  millions of cells; one over a value other than a Grid or a
  Table is open. All visible blocks come in one request, one section
  each, sharing one text table.

  Writing. A transaction is a count of operations, each its byte (its place
  in the operation list under "Commands", from 1) and its fields: addresses
  in the reference shape, block ids in 8 bytes, other ids in 4, style and
  validation ids in 4 bytes with 0 for none, an axis byte (0 rows, 1
  columns), a slot as a value with its style and validation ids, a named
  item's content as 0 and a slot or 1 and a reference, a look as five parts
  (0, or 1 and an Object) and a number format (0, or 1 and text),
  `set_line_size`'s size as a presence byte and 4 bytes. `set_formula`
  carries text; a formula inside a slot goes as kind 14. `undo` and
  `redo` carry a sealed record as a count and its bytes, `open` a file's
  bytes; `save` carries nothing; `set_budget` carries 0 or 1 and an 8-byte
  number of milliseconds; `recalc_volatile` carries nothing.

  Answers to `apply`, `undo`, `redo` and `recalc_volatile` carry, after the
  status, the changed list (R107): blocks (8-byte ids), cell rectangles (the
  Grid's address, then first and last row and column), property paths
  (addresses), sheets and comments (4-byte ids). An `apply` answer then
  carries the sealed record (count and bytes) and the ids made (count, then
  a kind byte, 1 block to 6 validation in the order of `Made`, and 8 bytes).
  When the time budget runs out the status is `timeout` and the rest still
  follows: the change is made, and the page asks again (R90). `open` and
  `save` answer `not_built`: the file format is deferred (R88).

  The sealed record is the engine's own: the app keeps it and hands it back
  as it came, never reading it. Its bytes end with a checksum; a record that
  was cut or changed answers `record_mismatch` (R104).
- **R113.** A debug printer turns any message, request or answer, into
  readable text, keys by their text, for tests and the debug overlay.
- **R139.** A window over a List or an Array, and a container's size in a
  window. Replaces R112's "0 for a container". A List is one
  column: item n is row n. An Array is its rows and columns. The request
  and the answer are a window's (R112). The size is the List's items by 1,
  or the Array's rows by columns; there are no row or column sizes and no
  fields. A window past the edge is cut to it, as a Table's is. A cell is
  filled when it holds a value, or has its own style, validation or
  comment, or, in an Array, sits in a styled row or column. Every lane
  applies, and an Array element's style shows its row's, then its
  column's (R63). Nothing spills inside a List or an Array (R84): a formula
  item that returns a container is sent as that container. A window over
  any other value answers `invalid_reference`. The outline sends a List's
  data as kind 4 and an Array's as 5. In every window, a container's 8-byte
  value seat holds its size, two little-endian u32s, rows first, written
  as raw bytes and never as a number: a List is items by 1, an Array rows
  by columns, a Table rows by fields, an Object entries by 1. Its whole
  value comes from `evaluate`.

Buffers move between the worker and the app without copying: the answer is
one block of bytes, and the page reads numbers in place.

## Files

- **R120.** Every file states its format version. An old file is upgraded
  before the engine opens it, never inside the engine.

- **R192.** The workbook file. Replaces R88's "the file format itself is
  deferred" and the "not built" of `open` and `save` (Commands, R112). One
  `.grid` file holds one document. It holds what the document means (R10):
  blocks with every property, named items, sheets, looks, validation
  objects, comments and the id counters, so ids are never reused across a
  save and an open (R11). It never holds history (R3), the dependency
  graph, compiled formulas, the calculation order, a paused run, key ids,
  the style dictionary's part tables or a Table's row seats: those belong
  to the engine and are built again on open. The engine writes and reads
  the file: `save` answers its bytes and `open` takes them (R199).
- **R193.** The container. A file is an 8-byte header, then chunks to the
  end, with nothing between or after them. The header is `GRID`, the major
  version (2 bytes) and the minor version (2 bytes); this rule makes
  version 1.0. A chunk is its tag (4 ASCII capitals or digits), a flags
  byte, a codec byte, its length before compression, its stored length,
  the stored bytes, and a CRC-32 (the one zlib and PNG use) of everything
  from the tag to the end of the stored bytes, so a flipped flag is caught
  too. Lengths are the only counts used for framing; nothing else repeats
  what another part says (F4). Numbers are little-endian. A count, length,
  id or position is an unsigned LEB128 varint of at most 10 bytes; a
  signed one is zigzagged first.
  - Flags: bit 0 must-understand (a reader that doesn't know the chunk
    refuses the file), bit 1 derived (worked out from the other chunks,
    so it can be dropped and rebuilt), bit 2 safe-to-copy (a reader that
    doesn't know the chunk may keep it after it edits the document, R197).
    Other bits are written 0 and ignored on read.
  - Codecs: 0 stored, 1 deflate (raw, RFC 1951). 1.0 has one codec.
    A new codec is a must-understand change: a chunk in a codec the reader
    doesn't know is a chunk it doesn't know. Readers learn a codec one
    release before writers use it. A writer stores a chunk as it is when
    deflate doesn't make it smaller. Bytes that don't inflate to exactly
    the length before compression are damage.
- **R194.** The chunks of 1.0, in this order: `TEXT`, `DOCU`, `LOOK`,
  `RULE`, `BLCK`, `NAME`, `CMNT`, `FMLA`, then `CELS` (none or more), then
  `RSLT` when results are saved. All but `RSLT` are must-understand. A
  chunk of 1.0 that is out of order, or there twice (except `CELS`), is
  damage.
  - `TEXT`: every text the other 1.0 chunks use, each once: a count, then
    each text's length and UTF-8 bytes. A text id is its place, from 0.
  - `DOCU`: the next unused id of blocks, named items, sheets, comments,
    looks and validation objects, then the sheets in order (count, then
    each id and name).
  - `LOOK`: the looks (count, then each style id and its six parts: a byte
    with bit n set for each part present, in R60's order font, fill,
    border, alignment, protection, number format, then each present part:
    an Object value, or the number format as a text id).
  - `RULE`: the validation objects (count, then each id and Object).
  - `BLCK`: the blocks by id (count, then each id, its count of
    properties, and each property's key and slot, in the block's key
    order, R27). A Grid's cells are in `CELS`; everything else is here.
  - `NAME`: the named items by id (count, then each id, name, and 0 and a
    slot for a value, or 1 and a reference).
  - `CMNT`: the comments by id (count, then each id, its anchor as a
    reference and its Object).
  - `FMLA`: the formulas of Grid cells (count, then each formula's text,
    and the row and column of the cell it is written for).
  - `CELS`: Grid cells (R196). One section holds whole blocks, about 64 KB
    of them before compression, so damage stays inside one section. The
    blocks' properties (name, `_layout`) are in `BLCK`, apart from their
    cells, so a later reader can open what is intact around a damaged
    section without a change to the file; 1.0 answers `damaged_file`
    .
  - `RSLT`: saved results (R198). Derived, neither must-understand nor
    safe-to-copy.
  Keys, names, sheet names, field names and every other text are text ids.
  Positions count from 1, as on the wire (R110). Ids keep their numbers.
  An address is its root (1 a block and its id, 2 a named item and its
  id), the count of steps, and each step as R111 lists them, a key by its
  text id. A reference is an address, its range part (0 none; 1 Grid
  cells: rows then columns, each 0 for every line or 1 and its first and
  last line; 2 items: first and last; 3 Array elements: rows then columns,
  each 0 and one position or 1 and a span; 4 a field's rows: the field id,
  then 0 for every row or 1 and the first and last; 5 a spill), then a
  byte that is 1 when the reference is marked deleted (R42). A line is 0
  and a position, or 1 and a zigzagged offset for a relative part (R55).
- **R195.** Values in the file. One slot is a tag byte and its payload:
  0 Empty; 1 a number (8 bytes); 2 TRUE; 3 FALSE; 4 text (a text id);
  5 a date, 6 a time, 7 a datetime and 8 a duration, each 8 bytes as in
  memory (R88); 9 an error: its kind as its text (`#N/A`, a text id), then
  0, or 1 and where it started (0, or 1 and an address), the addresses it
  names (count, then each), and its reason (0, or 1, the code, the
  function (0, or 1 and a text id), the argument, a count of values and
  each as a slot, and the received-kind byte of R157); 10 a formula: its
  text (a text id), compiled where the slot is; 11 an Object
  (count, then each key and slot, in order); 12 a List (count, then each
  slot); 13 an Array (rows, columns, the count of filled elements, then
  each one's row, column and slot; then its row styles and column styles,
  each a count then line and style id); 14 a Table (the next unused field
  id, the fields as count then id, name, style, width and validation; the
  rows in order as count then each row's style, height and its slots in
  field order; then the filters as count then field id, the op's byte
  (R155) and a slot); 15 a Grid, only as a block's `data` (its row styles,
  column styles, row heights, column widths, row validations and column
  validations, each a count then line and value; its cells are in `CELS`);
  16 a record with a style or a validation: the style id, the validation
  id (each 0 for none), then the slot's own tag and payload. In a Table's
  fields and rows, a style, size or validation is written plus one, 0 for
  none, since a size can be 0 (R64).
  Tags 17 to 63 are not used by 1.0, and a reader that meets one refuses
  the file as damage. Every kind added after 1.0 takes a tag from 64 up and
  writes its length after the tag, so an older reader can step over it
  (F5): it opens such a slot as `#VALUE!` with the reason `newer_kind`,
  and the chunk counts as one a save after an edit can't keep (R197).
- **R196.** Grid cells in `CELS`, in lanes. A section is the count of its
  blocks, then the byte length of each lane in this order: shape, rows,
  kinds, ints, floats, texts, formulas, styles, validations, others; then
  the lanes. Shape: each block's id, its count of filled columns, and each
  column's number and count of cells. Rows: each cell's row as the gap
  from the previous cell in its column. Kinds: one byte a cell: the kind
  in the low five bits (0 Empty, 1 a number in floats, 2 TRUE, 3 FALSE,
  4 text, 5 date, 6 time, 7 datetime, 8 duration, 9 formula, 10 a slot in
  others, and 16 to 25 a number that is a whole number of tenths,
  hundredths and so on: the scale, 0 to 9, plus 16, and the zigzagged
  digits in ints), bit 5 when the cell has a style (in styles) and bit 6
  when it has a validation (in validations). Texts: text ids. Formulas:
  each formula cell's `FMLA` index as the zigzagged step from the previous
  one in the section. Others: a slot (R195) for any value the lanes don't
  hold (an error, an Object, a List, an Array). A Grid formula is written
  once for every cell it fills, relative to its own cell (R56): opening
  compiles each `FMLA` entry once per block that uses it, as if typed in
  its cell there, and shares the tree.
- **R197.** Parts a reader doesn't know (F5, PNG's rule). A file of a
  newer major version answers `newer_file`; an older one is upgraded by
  the app first (R120), so the engine reads only major version 1. A newer
  minor version is read. A chunk the reader doesn't know answers
  `newer_file` when it is must-understand; otherwise it is kept. Until the
  document is edited, a save writes back every non-derived chunk of the
  opened file as it was, in its order, the unknown derived ones too, then
  results as the save asks: nothing the reader didn't understand changes.
  After an edit (an `apply`, `undo` or `redo` that was carried out), a
  save writes the document, then the unknown chunks that are safe to copy
  and not derived; it leaves out the rest, and the values of an unknown
  kind are saved as the `#VALUE!` they opened as. Unknown derived chunks
  are dropped without a word, since a newer app rebuilds them. `open`
  answers how many parts are at risk this way (unknown chunks that are
  neither derived nor safe to copy, and chunks that held a value of an
  unknown kind), so the app can warn before such a save; `save` answers how many it left out.
- **R198.** Saved results (F2). `save` with results adds `RSLT`: a stamp,
  then each Grid formula cell's result in the order `CELS` lists the
  formula cells (kinds and lanes as in R196, plus kind 31 for no result),
  then every other formula slot's result (count, then its address and
  slot), then the drawn and blocked spills (count, then the Grid's
  address, the formula cell, the last row and column, and 1 when drawn).
  A result still waiting to be recalculated (stale, R90), a function
  value (R181) or an engine error is saved as no result. The stamp is a
  64-bit FNV-1a hash over the tag, flags, codec and stored bytes of every
  non-derived chunk before it, then the engine's build fingerprint
  as text: a hash of the engine's source made when it is built, standing
  for the function table's version, since any change to a function's code
  changes it. `open` uses `RSLT` only when both match, and drops it
  otherwise; any app may drop it and recalculate. Results are first paint
  only: after `open` the document is not calculated, every formula reads
  stale (R90), and the app drives the first recalculation with `continue`
  (R186). Until then a formula slot with a saved result reads it, stale.
- **R199.** `save` and `open` on the wire (R112). `save` carries a byte:
  0 without results, 1 with. Its answer is the status, the file's bytes
  (count and bytes), then the count of parts it left out (4 bytes, R197).
  `open` carries the file's bytes. Its answer is the status, the file's
  major and minor version (2 bytes each), a results byte (0 the file had
  none, 1 used, 2 dropped: the stamp didn't match), the count of unknown
  parts kept and the count at risk (4 bytes each). A refused `open`
  changes nothing. One carried out puts the file's document in place of
  the old one, with every id as saved; the app starts its undo stack
  afresh (R102). Opening adds the engine error kind `not_a_grid_file` (no
  `GRID` header), adds the engine error kind `damaged_file` (a CRC that
  doesn't match, bytes cut short, a chunk that doesn't read, or a document
  R10 to R67 would refuse, such as two blocks with one name) and adds the
  engine error kind `newer_file` (R197), each after R89's list. The same
  document saves to the same bytes on the same engine build. On save,
  looks and validation objects that nothing points at, directly or
  through a look or validation object that is kept, are left out, and the
  others keep their ids; the counters keep them from being reused. A formula is saved as R55's text with full
  names and functions by name; an unknown function is kept as written and
  gives `#NAME?` (F3). A reference text can't hold (one to a block with no
  `_name`) is saved as `#REF!`, as R55 writes a broken one.
- **R200.** Golden files and the dump (F7, F8). Every format version keeps
  small `.grid` files written by it in `engine/tests/files/`, forever, and
  the engine's tests open every one with the current reader and compare
  the document with the file's checked-in description. The compatibility
  drill (a 1.0 reader with a 1.1 file and back) is a test. `tools/grid-dump`
  prints any `.grid` file as text: header, chunks with their flags, and
  each known chunk's contents.

- **R201.** Pre-release files. Replaces R193's "this rule makes version 1.0",
  R197's "the engine reads only major version 1" (it reads only major
  version 0), and R200's golden files kept forever, until launch. What R193 to R200 call
  1.0 is written as major version 0 and minor version 1 until Siffra
  launches 1.0; any change to the format before launch adds one to the
  minor version. Before launch there is no migration work: no upgraders
  (R120's chain stays empty), and a file of another pre-release version is
  read only as far as R197's rules already allow, otherwise refused with
  `damaged_file` or `newer_file`. Golden files (R200) are kept only for the
  current pre-release version and are written again when the format
  changes; the compatibility drill stays a test. At launch the format
  becomes major version 1, minor 0, and R200's golden files are kept
  forever from then on.

- **R202.** The file as built (detail of R194, R195, R196 and R198).
  Where R194 says a chunk holds an Object (`LOOK`'s parts, `RULE`,
  `CMNT`), it is tag 11's payload without the tag. `RSLT` is laid out as:
  the stamp (8 bytes), the engine's build fingerprint as text (length and
  UTF-8 bytes), its own text table (a length, then laid out as `TEXT`),
  since its texts are not in `TEXT`; then the kind bytes, one per Grid
  formula cell in `CELS` order (a length, then the bytes), then the lanes
  of R196 for those results (a length, then the lanes; the shape and
  rows lanes are empty); then the other formula slots and the spills as
  R198 lists them. A Grid formula is written once per text that reads
  the same at its `FMLA` cell: trees alike (R56) share an entry, and so
  do trees that print alike there, so an opened document saves to bytes
  that save to themselves. A formula in a Table cell, a List item or an
  Array element compiles at that slot, as `apply` compiles one set there,
  so `[@Field]` finds its row (R153).

- **R218.** Sheet state in the file (R194, R201).
  Tab order is `DOCU`'s order of sheets, as before. A new chunk `SHET`
  comes right after `DOCU` when any sheet is hidden or has a tab colour,
  and is left out otherwise: a count, then each such sheet in `DOCU`'s
  order: its id, a byte (bit 0 hidden, bit 1 a colour follows) and the
  colour as a text id. It is neither must-understand, derived nor
  safe-to-copy, so a reader from before it opens the file with every
  sheet shown and uncoloured, and a file without it reads the same way.
  A sheet listed that isn't in `DOCU`, listed twice or out of order, a
  byte of 0 or with another bit set, or an empty colour is damage. This
  change makes the format minor version 2 (R201); a 0.1 file opens as it
  did, since nothing else changed.

- **R220.** Sizes in the outline and in the file (R112, R194, R201). In the outline, each block adds, after its
  hidden rows, the row heights and then the column widths set on the Grid
  or Table at its `data`: for each a count, then each line's position (4
  bytes, from 1) and its size in 8 px steps (4 bytes), in order of
  position, as a window sends them. Every size set is sent, however far
  down, and nothing for a line with no size; a block whose `data` is
  neither sends two empty lists. A Table's rows and fields go by
  position. The file already holds sizes (R195, R202: a Grid's line
  lists and a Table's fields and rows), and its layout doesn't change;
  what a stored size means does (R219), so the format is minor version 3,
  and a size over 255 in a file is damage. No app wrote sizes before
  this, so 0.2 files open as they did.

- **R223.** Locks in the outline and in the file (adds to R112, R218 and
  R220, under R201). In the outline, each block adds, after its column
  widths, a byte that is 1 when it is locked (R221), and each sheet
  adds, after its colour, a byte that is 1 when it is locked (R222). An
  undo record holds a sheet whole, with its lock. In the file a block's
  `_locked` is a property and is saved as every property is (R194).
  `SHET` is written when any sheet is hidden, coloured or locked, and a
  sheet's byte gains bit 2, locked; a byte of 0 or with a higher bit set
  is damage. `SHET` stays not must-understand. This makes the format
  minor version 4 (R201); a 0.3 file opens as it did.

- **R224.** The workbook's settings. The document holds one settings Object, empty
  until it is set. The engine stores it and reads it nowhere: no
  reference reaches it, nothing in it is calculated, and the engine
  gives no key a meaning (the custom colours, the default font and size
  and the default Table look are the app's keys). `set_settings` puts a
  whole Object in its place and is an operation of a transaction, so one
  record entry holding the Object before and after, and one undo step.
  The Object holds constants only: Empty, literals, and Lists and
  Objects of those, within the nesting limit (`too_deep` past it). A
  formula, an error value, an Array, a Table, a Grid, or a slot with a
  style or validation id anywhere inside answers `invalid_shape` and
  changes nothing. Setting the Object it already holds writes no entry.
  Locks don't stop it (R221, R222): the settings belong to no block and
  no sheet. The outline (R112) ends with the settings Object. The
  changed list (R107) ends with one byte of workbook flags: bit 0 says
  the settings changed; a higher bit is not readable. In the file
  (R194) the settings are the chunk `SETT`, one Object, after `CMNT`,
  not must-understand, and written only when the Object isn't empty; an
  empty one in a file is damage. This makes the format minor version 5
  (R201); a 0.4 file opens as it did.

- **R225.** Named styles. The document holds a table of named styles. Each has
  an id, counted from 1 and never reused, a name, a look and whether it
  is removed. The look is a style id of the shared dictionary (R60), so
  a named style's look is stored as any look is. `add_named_style` takes
  a name and a style id and answers the new id; `set_named_style` takes
  the named style's id, a name and a style id and sets both;
  `remove_named_style` takes the id (R226). Each is an operation of a
  transaction and writes one record entry holding the named style before
  and after, so an edit is one undo step and no cell is rewritten,
  however many cells use the style. Setting the name and look it already
  has writes no entry. A name follows R50's rule for a named item's name
  (`invalid_name` when empty or with a space at either end) and compares
  without case (R27) among the named styles that aren't removed; one
  that is taken answers `name_taken`. The names are a list of their own:
  they aren't in the namespace of R12. A style id the dictionary doesn't
  have answers `missing_style`. This adds the engine error kind
  `missing_named_style` to R89's list: a named style id the table
  doesn't have, or, for `set_named_style` and `remove_named_style`, one
  that is removed. Locks don't stop these commands (R221, R222): a named
  style belongs to the workbook.

- **R226.** A look based on a named style, and removal. A look (R60) gains one more part: the id of
  the named style it is based on, or none. It is part of what the look
  is: two looks with the same parts and different bases are two looks,
  and a base with no part of its own is a look. `add_style` takes the
  base with the parts; a base the table doesn't have answers
  `missing_named_style`. The engine never merges a look with its base
  and gives the base no meaning: drawing the named style's look and then
  the cell's own parts is the app's. A named style's own look has
  no base, so there are no chains: `add_named_style` or
  `set_named_style` with a look that has one answers `invalid_shape`.
  `remove_named_style` marks the named style removed and changes nothing
  else: its look stays stored, every look based on it stays as it is,
  and the table keeps the entry, so every cell draws as before. Its name
  is free for another named style. A removed named style can't be set or
  removed again, and a new look can still be based on it, so a cell that
  had it can gain a part of its own. Undo and redo replay the entry as
  it is (R102). Out of stack order (R104), a record that would take away
  a named style some look is still based on doesn't fit, and a look a
  named style has counts as in use.

- **R227.** Named styles in questions, the outline and the file (adds to
  R112, R107 and R194, under R201). The question `named_style_uses`
  takes a named style's id and answers two counts, 8 bytes each: the
  slots whose look is based on it, then the rows, columns and fields
  whose look is. It walks the document when asked; an id the table
  doesn't have answers `missing_named_style`, and a removed one is
  counted as any other. In the outline each look adds, after its number
  format, its base as 4 bytes (0 for none), and after the settings comes
  each named style in id order: its id, its name, its look's style id
  and a byte that is 1 when it is removed. In the changed list, bit 1 of
  the workbook flags (R224) says a named style was added, changed or
  removed. An adding operation's made id has the kind byte 8. In the
  file, a look's bit set gains bit 6, based on a named style, followed
  after the number format by the named style's id; and the chunk `NSTY`,
  must-understand, after `LOOK`, holds the last named style id given,
  then each named style: id, name, look, and a byte 0 or 1 for removed.
  It is written when an id was ever given. Every named style's look is
  written, used by a cell or not. A named style that doesn't hold as
  R225 has it (an id of 0 or past the last given, a look the file
  doesn't have or one with a base, a name taken twice) is damage. This
  makes the format minor version 6 (R201); a 0.5 file opens as it did.
- **R228.** An empty limit of a range is no limit. Replaces
  R146's "a validation whose fields don't fit them flags nothing" for one
  case, and R146 stands for every other: with `op` `between`, a `min` or
  `max` that is missing or Empty (a formula that answers Empty too) no
  longer makes the validation a misfit. With a `min` only the value
  passes when it is at least `min`; with a `max` only, when it is at most
  `max`; with neither, the `op` checks nothing and only `allow` is
  checked, so a date rule with no limits passes every date and no
  number. `not_between` is the same range turned round: with a `min`
  only the value passes when it is under `min`, with a `max` only when it
  is over `max`, and with neither there is no range to keep out of, so
  again only `allow` is checked. The count of picks of a `multiple` list
  (R65) takes one limit the same way. A limit that is there but is an
  error, or of a kind the value can't be compared with, is still a
  misfit and flags nothing (R146), and so is a missing `value` of the
  other `op`s. Nothing changes in what is stored or sent.
- **R229.** Line looks in the outline (R112, R220, R223). In the outline,
  each block adds, after its locked byte, the style id each row holds
  itself and then the style id each column holds itself (R62), for the
  Grid, Table or Array at its `data`: for each a count, then each line's
  position (4 bytes, from 1) and its style id (4 bytes), in order of
  position, as the sizes go (R220). Every line that holds a look is sent,
  however far down, and nothing for a line with none; a block whose `data`
  is none of the three sends two empty lists. A Table's rows and fields go
  by position. It is the line's own look only: never a cell's own style,
  and never the look a cell ends up with (R64), which the window's styles
  lane and the shown style still answer. Nothing changes in what is
  stored or in the file.
- **R230.** A required line flags its empty Grid cells. Replaces one
  case of R146, "a Grid cell that
  holds nothing isn't checked by its lines' validation, so a required
  column doesn't flag empty cells", and R146 stands for every other. A
  Grid cell that holds nothing (no formula, an Empty value, or never
  written) and has no validation of its own fails when the validation it
  gets from its row, else its column, has `required` TRUE: `check`, the
  window's flags and the flags question say so, for every cell of the
  line, however far down. When that validation's `required` is FALSE,
  absent or not a TRUE or FALSE (a misfit, which flags nothing), the
  empty cell isn't checked, as before. The order stands: the cell's own
  validation, else its row's, else its column's, so an empty cell with
  its own validation is judged by that one alone, as it always was (it
  fails when that one is required), and a row's that allows blanks
  shields its cells from a required column's. `required` is a constant,
  so the engine answers these cells from the rule itself: no check is
  filed or run for an empty cell, and a required line costs nothing per
  empty cell. A Table's field checks every row, as before. Nothing
  changes in what is stored, on the wire or in the file.
- **R231.** Public beta files are upgraded. Replaces R201 in its "before
  launch there is no migration work: no upgraders (R120's chain stays
  empty)" and
  its "golden files are kept only for the current pre-release version and
  are written again when the format changes"; the rest of R201 stands: the
  format is major version 0 until Siffra launches 1.0, any change to
  it adds one to the minor version, and at launch it becomes 1.0. The
  first public beta version is 0.6. From it on, every change to the format
  adds one step to the upgrade chain (R120), from the version before to
  the new one, so a file written by any public beta version opens in every
  later one: `open` runs the steps from the file's minor version up to its
  own, in order, then reads the result as a file of its own version, and
  tells the app the version the file had (R199). A step is a pass over the
  file's chunks, bytes in and bytes out. It never sees the document, and
  the reader has no branches by version: this is how R120's "never inside
  the engine" is kept, while the chain ships with the engine so that no
  caller can skip it. A change an older file needs nothing for (a part
  that is only added) still adds a step, one that changes nothing, so the
  chain always has one step per version. A step that can't read its file
  answers `damaged_file` and nothing opens. Once a version is public its
  step is never changed or taken out. A file of this version or of a newer
  minor is not touched (R197 stands), and neither is a file older than
  0.6: it is pre-release and is read only as far as R197 allows, as R201
  had it. A save of an upgraded file writes this version, edited or not
  (R197's "as it was" then means as upgraded), and saved results that no
  longer match the upgraded chunks are dropped as stale ones are (R198).
  Golden files (R200) are kept for every version from 0.6 on, never
  changed and never deleted, and the tests open every one with the
  current reader and compare it with its description; they also fail when
  the minor version moves without a step added. Nothing changes on the
  wire or in today's files.
- **R232.** Two more reasons from the engine. Replaces R141's "The engine sets two reasons itself" and
  its "Every other error the engine makes has no reason"; the rest of R141
  stands. The engine sets four: `a1_in_table` and `unknown_name` as
  before; `missing_property`, on a reference to a property its block, Name
  or Object doesn't have when everything before it is there, with the
  property's name; and `not_a_spill`, on `B3#` when B3 is there and
  doesn't spill, with the cell as written. Both are `#REF!` as before, and
  a function that reads the reference gets the same error with its
  reason. A reference to something deleted has no reason. Every other
  error the engine makes has no reason.
- **R233.** A time plus a time is a time. Replaces
  R86's "Anything else is `#VALUE!`" for this one case; the rest of the
  date maths table stands. `time + time` answers a time, wrapping at
  midnight as a time plus a duration does, so `=A1+TIME(1,0,0)` adds an
  hour to the time in A1. A time minus a time, and a time with a date, a
  datetime or a plain number, are "anything else" as before.
- **R234.** The comparison operators see a number's first 15 significant
  digits. Adds to R86
  and R136; replaces nothing. `=`, `<>`, `<`, `>`, `<=` and `>=` between two
  numbers (Empty still counts as 0) compare the numbers rounded to 15
  significant digits, so `=0.1+0.2=0.3` is TRUE and `=0.1+0.2>0.3` is
  FALSE. The digits count from a number's first digit, so two small numbers
  are not equal for being close to zero. The numbers themselves don't
  change: maths goes on with every digit. Only the operators do this;
  sorting (R73), lookups (R170), criteria and validation checks (R66)
  compare as before.

- **R235.** A range of Table fields. Adds to R55's ranges and R143; replaces nothing.
  `Expenses[Price:Qty]` is every row of every field from Price to Qty, as
  an Array of rows by fields; `[3]` or `[2:5]` after it takes those rows.
  It is kept as its two end fields, by id (R43), and covers the fields
  that stand between them in the Table now: a field inserted or moved
  between them joins, one moved out or deleted leaves, and a renamed
  field shows its new name. The text is written leftmost field first. A
  deleted end reads `#REF!` until undo (R140). The text between `[` and
  `]` is one field when the Table has a field of that name (R143 stands);
  otherwise it is cut at the first colon that leaves a field on both
  sides, and with no such cut it stays one field name, as before. An end
  whose name holds a colon is read and written in R143's quoted form,
  `['Ratio 1:2':Total]`, and both ends are quoted when the Table also has
  a field named like the whole text. Excel's `Expenses[[Price]:[Qty]]` is
  not read; the importer rewrites it. The file gains a range part for it,
  so the format becomes 0.7 with a step that changes nothing (R231), and
  the wire's reference shape gains range end 5, a last field (R111).
- **R236.** A list of Table fields. Adds
  to R55's ranges, R143 and R235; replaces nothing. `Expenses[Price,Qty]`
  is every row of the fields named, side by side in the written order; a
  piece may be a range of fields (R235), and `[3]` or `[2:5]` after it
  takes those rows. Each field is kept by id (R43), so a renamed field
  shows its new name and a moved one keeps its place in the list; a range
  piece still follows the Table. A field may be named twice. A deleted
  field in the list, or a deleted end of a range piece, reads `#REF!`
  until undo (R140). The text between `[` and `]` is one field when the
  Table has a field of that name (R143 stands); otherwise commas cut it
  into pieces, then R235 reads each piece, and a piece that is neither a
  field nor a range answers `missing_field`. A name that holds a comma is
  read and written in quotes inside a list, `['Revenue, net',Cost]`, and
  every name is quoted when one needs it or when the plain text would
  read as something else. The file gains a range part for it, so the
  format becomes 0.8 with a step that changes nothing (R231), and the
  wire's reference shape gains range end 6: the last row, then the pieces
  (R111).
- **R237.** A date joined as text says to use TEXT. Adds to
  R86. Replaces R232's "The engine sets
  four" and its "Every other error the engine makes has no reason"; the
  rest of R232 stands. A date, time, datetime or duration on either side
  of `&` answers `#VALUE!` with the reason `use_text`, and so does one
  among what CONCAT, CONCATENATE or TEXTJOIN join, there with the
  function's name and the argument as any function's reason has them
  (R141). The engine does not format (R2). The engine sets five reasons
  itself: `a1_in_table`, `unknown_name`, `missing_property`,
  `not_a_spill` and `use_text`. Every other error the engine makes has no
  reason.
- **R238.** TEXT and FIXED are written by the host's formatter. Replaces R208's
  "leaves TEXT, FIXED and DOLLAR unavailable" for TEXT and FIXED; DOLLAR
  stays unavailable. Adds to R2 and R86.
  The engine still has no formatter (R2). It asks its host for the text of
  a value in a format code, the way it asks for the clock, and the host
  answers with the formatter cells are drawn with. In the browser that is
  a second import of the wasm, `env.format`. An engine whose host gave no
  formatter answers TEXT and FIXED `#N/A` with `not_available_yet`.
  `TEXT(value, [format])` answers Text. The format is Text holding a
  format code, the same a cell stores (R61). A code that is not a format
  for the value answers `#VALUE!` with the reason `bad_format`: a date,
  time, datetime or duration takes a date or time code and a Number a
  number code, never the other's, and `[Relative]` is never one,
  since a text can't hold "3 days ago". With no format, a value read from
  one cell is written as that cell shows it, by the cell's format (the
  style it shows, R63, then the named style its look is based on, R226);
  any other value, the items of a range included, is Automatic. A formula
  that calls TEXT with no format is worked out again on every
  recalculation, as a volatile one is (R58): a format is no input the
  graph files. Text with no format is itself, TRUE and FALSE are `TRUE`
  and `FALSE`, Empty is empty Text, and an error comes back as it is. A
  List or Array is written item by item, one level, keeping its kind and
  size (as R208's parsers); a Grid, Table or Object answers `#VALUE!`.
  `FIXED(number, [decimals], [no_commas])` rounds in the engine as ROUND
  does (2 decimals when left out; negative rounds left of the point; more
  than 127 answers `#VALUE!`) and is written through the same formatter,
  with thousands separators unless `no_commas` is TRUE.

## Limits (for now)

- **R90.** These limits can change before the model is settled:
  - nesting up to 64 levels deep. Each Object, List, Array, Table or Grid adds
    one level, and the block Object is level 1;
  - a Grid up to 1,048,576 rows × 16,384 columns;
  - an Array up to a Grid's rows and columns, and 1,048,576 elements in all
    ;
  - formulas up to 8,192 characters; a longer one answers `out_of_range`
    ;
  - formula nesting up to 64 levels. Each group, function call, array literal
    and unary operator in a chain (`-`, `+`, `%`) adds one level. Deeper
    answers `too_deep`, checked while reading, before going deeper
    ;
  - a recalculation time budget is a setting, not a fixed limit. The app can set
    it, change it, or turn it off. When it runs out,
    recalculation stops between slots, drops the unfinished work and answers
    `timeout`; the app asks again. Only the stale marks stay: a slot not yet
    recalculated keeps its last result and is marked stale, and every read
    says whether its result is stale, so no slot shows an old value as if it
    were current. Nothing of the stopped run is kept to carry on from; the
    next recalculation works its order out afresh from the stale marks.
    Volatile functions recalculate only after an edit or when the app asks
    (R58): the engine never recalculates, or sends anything, unasked.

- **R134.** Replaces R90's nesting limit: nesting goes up to 16 levels deep,
  counted as in R90 (each Object, List, Array, Table or Grid adds one level,
  and the block Object is level 1). Deeper answers `too_deep`. R90's other
  limits stay as they are, formula nesting (64) included.
- **R135.** Replaces R81: the graph has two levels. A block graph has one
  link for each pair of blocks (or named items) where one reads the other.
  Under each link, a section holds that reader's entries, as a small tree that
  follows the value's path, with a "whole" list at each level (R45). Ranges
  and cells of Grids, Arrays and Table rows, and a List's items as one
  column, are filed by column as sorted row ranges; a range wider than 64
  columns goes in one list of its own. A change checks only the ranges in its
  own column that hold its row. Formulas filled down a column or across a row
  of a Grid that read in one shape are one group, one entry per reference; a
  lone formula has its own entries. A formula whose result comes out the same
  doesn't mark its readers: the recalculation stops there (R80: only what an
  edit affects).

## Threads

- **R130.** One calculation thread for now, in the browser and on desktop. The
  engine runs off the UI thread in both (a Worker in the browser, its own thread
  on desktop).
- **R131.** Parallel calculation is planned: it's what Pro sells. From the
  start, the engine has no global state, calculation reads the document without
  changing it, and results are collected and written back afterwards. That way
  parallel calculation needs no locks while it runs.
- **R132.** Thread-safe sharing is a build switch. The browser build uses the
  cheaper single-thread pointers; the desktop Pro build uses thread-safe ones.
  The single-thread build never pays for parallel features.
- **R133.** Parallel recalculation is built after the engine runs in the app, and is measured against the single-thread build.

## Open questions

Cases no rule decides yet. The engine answers `unspecified` with the
question's number (P2), which also goes on the wire (R110). A question a
later rule answered keeps its number, so old answers still read.

49. A date, time, datetime or duration joined with `&` as text (R86).
    Answered by R237: `#VALUE!` with the reason `use_text`.
51. Operators on Objects, Tables and Grids (R86). Lists and Arrays work item
    by item (R86); whole containers as conditions are ruled by R164.
53. A spill whose own cells feed it back. Answered by R142.
54. Validation objects that don't fit the fields (R65): an `allow` or `op`
    that isn't listed, a missing `allow`, a missing `op` or limit the check
    needs, a limit that is an error or can't be compared, a flag that isn't
    TRUE or FALSE, and `text_length` on a value that isn't text. R146: such
    a validation flags nothing.
62. Copying into or out of a Table, an Array or a List. Answered by R149.
63. A message that doesn't read: a bad header, length, kind, section, value,
    reference or operation (R110). Answers `unspecified` under `0x8000`,
    with the request id when the header reads.
65. A date that isn't a whole number of days, or a time that isn't a whole
    number of milliseconds inside a day, in a value written out (R111): it
    doesn't fit its 4 bytes.
67. A stored range with relative parts in the reference shape (R111). The
    parser never stores one.
72. Sorting a Table by a field that holds formulas (R73). Answered by R150.
73. An address that steps into a formula's result, such as `Notes.x[1]` when
    `x` holds a formula that returns a List (R41, R33): a formula slot stores
    no result, so the address has nothing to walk.
