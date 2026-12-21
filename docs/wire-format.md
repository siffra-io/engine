# Engine Wire Format

> This is the design note behind the wire format, written before it was
> built. The exact bytes are [SPEC.md](../engine/SPEC.md) R110–R113, the
> engine's `engine/src/wire/` and the client's `js/src/wire/`, checked byte
> for byte by the fixture test. Since then:
>
> - There are more questions: `uses` lists where a validation is stored and
>   `named_style_uses` where a named style is used.
> - Two more value kinds: **13 Empty Grid** (write-only, makes a block's Grid)
>   and **14 Formula** (formula text inside a value or a slot) (R111).
> - An **Error** value also carries its reason after where it started (R141,
>   R157).
> - More requests: `continue`, `keep_going`, `stop` and `set_access`; an
>   answer's kind adds `0x8000` (`js/src/wire/codes.ts`).
> - The time budget is sliced recalculation (R186): a run pauses after a
>   slice and the app sends `continue`; a formula running past 30 s is held
>   and the app sends `keep_going` or `stop` (R187).
> - The status byte covers every engine error and a transaction holds many
>   more operation kinds (`js/src/wire/codes.ts`) than section 7 lists.
> - `open` and `save` carry a `.grid` file (R192–R201).

How the engine and the app talk (R110–R113). Every message is one block of
bytes moved between the worker and the page without copying. The page reads
only the parts it draws, when it draws them.

The write side, the "what changed"
list and five questions were added; four extras were cut to keep it simple.
Section 10 lists what was cut and why.

## In short: what happens, step by step

| When | The page sends | The engine sends back |
| --- | --- | --- |
| You open a file | open, with the file's bytes, then "outline" | Every block, name, sheet, style and comment, but no cells yet |
| The board draws | "window" for each visible block, all in one request | For each block: which cells are filled, their values, styles and flags |
| You click into a cell to edit | "cell info" for that cell | Its formula text, with each reference's position, so the editor can colour them |
| You type a formula | "evaluate" while you type | The value it would give, without saving anything |
| You press Enter | a transaction: "set A4 to =B1*2" | What changed (which cells and blocks), plus a sealed undo record |
| The page redraws | "window" again, for the blocks that changed | The new values |
| You press Undo | the sealed record it kept | What changed, then the page redraws the same way |
| A chart needs its data | "resolve Revenue!B3:C5", then "window" for that region | What the reference points at, then the values |

Sections 1 to 9 show how each of these messages is laid out in bytes. Section
10 lists what we left out on purpose.

## 1 · Every message has the same three parts

A fixed 16-byte header, a table holding every piece of text once, then the
body. Numbers are little-endian, which is what every browser and desktop CPU
uses, so reading them costs nothing.

Header, 16 bytes:

| `G E 2 v` | kind | flags | request id | body length |
| --- | --- | --- | --- | --- |
| 4 bytes | 2 | 2 | 4 | 4 |

"GE2" marks the format, then the version byte (R120). "kind" says which
command or answer this is; "request id" pairs an answer with its command.

The whole message: `header | text table | padding | body`. The body is made of
sections, and each section starts on a multiple of 8 bytes so a list of numbers
can be read in place as a `Float64Array`, with no copy.

## 2 · Text is written once and pointed at

The text table lists every string in the message. Everywhere else, text is a
4-byte number pointing into it. A column of "North" written a thousand times
costs one copy of the word and a thousand small numbers.

The text table is a count, then where each string starts and ends, then the
words as UTF-8 bytes. For example: count `3`, offsets `0 5 10 15`, then
`North South Sales`.

Elsewhere in the body, `#0 #0 #1 #0` reads as North, North, South, North. The
page turns `#0` into a word only when it draws that cell.

## 3 · Six questions, asked together

One request holds a list of questions. Each one gets its own section in the
answer, sized for that question alone. Every answer section starts with a
status byte: ok, or the engine error kind (R89) that explains why not.

| Question | The page sends | The engine answers | Used by |
| --- | --- | --- | --- |
| outline | nothing | Every block (id, name, sheet, layout, grid size, table fields), the named items, the sheets, the style and validation tables, and each comment's anchor. | Opening a file, the board, the inspector, autocomplete of names |
| window | block, rows, columns, lanes wanted | The cells in view (section 4) | Drawing |
| cell info | one address | Formula text with each reference's span and address; error detail (where it started, a cycle's slots, what blocks a spill, an unbound name); the spill's rectangle | Editing a cell, error tips, spill outline |
| resolve | reference text, and where it sits | Status, what it points at, the address, first and last positions, size (section 6) | Charts, forms, plugins, the formula editor |
| evaluate | formula text, and where it sits | One value, without saving anything | Live preview while typing, the selection's SUM and count |
| find | text, options, where to look | Each match: address, the text, where in the text it matched | The find bar. Replace is a normal edit. |

Functions for autocomplete aren't asked for: both sides are built from one
shared list of function names.

## 4 · A window is a list of filled cells and its lanes

The answer to a window question starts with the block's size, the row heights
and column widths in view, and a table's fields. Then comes one list of
positions for the cells that have something to draw, followed by one lane per
kind of information, each with one entry per filled cell. Empty cells cost
nothing. A full window costs 4 bytes more per cell than sending every seat,
about 4 KB a screen, and there is only one shape to build.

Example: a 4 × 3 window with 3 filled cells (North in A1, 1,250 in B1,
`#DIV/0!` in D3). Cells are counted in reading order, so North is 0, 1,250 is
1 and the error is 11.

| Lane | Cell 0 | Cell 1 | Cell 11 | Size |
| --- | --- | --- | --- | --- |
| positions | 0 | 1 | 11 | 4 bytes each |
| kinds | text | number | error | 1 byte each |
| values | `#0` | 1250 | 2 | 8 bytes each: a number, a text number, a date or an error kind |
| styles | 0 | 7 | 0 | 4 bytes: the shown style (R63) |
| flags | | stale | | 1 byte of bits |

The page names the lanes it wants, and the engine sends only those. All visible
blocks come in one request, one section each, sharing one text table, so every
block redraws in the same frame.

| Lane | Per filled cell | Asked for |
| --- | --- | --- |
| kinds, values | 1 + 8 bytes | Always |
| styles | 4 bytes | When drawing |
| flags | 1 byte | When drawing. Bits: stale, fails validation, under a spill, has a comment, is a formula. |
| validations | 4 bytes | When the page shows validation: the chevron, the input message |

A cell that is empty but has a style, a comment or a validation counts as
filled, because the page has something to draw. New lanes can be added later
without changing the others.

## 5 · Anywhere else, a value is a kind byte and its payload

Outside a window (a property, a formula's result, a list) a value is written
as one kind byte followed by what that kind needs. Containers hold more values
inside them, down to the 64-level limit (R90).

| Kind | Byte | Then | Example |
| --- | --- | --- | --- |
| Empty | 0 | nothing | `00` |
| Number | 1 | 8-byte number | `01 · 1250.0` |
| Text | 2 | 4-byte text number | `02 · #0 → "North"` |
| Boolean | 3 | 1 byte, 0 or 1 | `03 · 01` |
| Date | 4 | 4-byte days since 1970-01-01 | `04 · 20760` |
| Time | 5 | 4-byte milliseconds since midnight | `05 · 34200000` |
| Datetime | 6 | 8-byte milliseconds since 1970, no zone | `06 · …` |
| Duration | 7 | 8-byte milliseconds | `07 · 5400000` |
| Error | 8 | 1-byte error kind, then where it started (an address) | `08 · 02 · Revenue!B3` |
| Object | 9 | count, then key text number and value, for each key in order | `09 · 2 · #4 01 … · #5 02 …` |
| List | 10 | count, then each value | `0A · 3 · …` |
| Array | 11 | rows, columns, then each filled element with its position | `0B · 2 · 2 · …` |
| Table | 12 | fields (id and name), row count, then rows | `0C · …` |

A Grid is never sent whole. The page asks for windows of it (section 4). Every
value sent on its own also carries the flags byte, so a single answer can say
it is stale.

## 6 · One reference shape, used everywhere

A reference is a block id, a path of keys, and a position, with an optional
last position for a range. Keys travel as text numbers, so the page never
needs a table of key ids. The same shape is used in windows, cell info,
resolve, find, edits and errors.

| Reference | Block | Path | Position kind | Position | Last position |
| --- | --- | --- | --- | --- | --- |
| `Revenue!B3:C5` | block 12 | `"data"` | cell | row 3, col 2 | to 5, 3 |
| `Orders[Name][3]` | block 5 | `"data"` | field | field 41, row 3 | |
| `Chart1.series[2]` | block 9 | `"series"` | item | 2 | |

**Resolve** answers with this shape plus a status (ok, missing, deleted, not
bound yet, bad text), what it points at (grid region, table field, whole
table, list items, array region, property, named value, block) and the size.
`Revenue!B3:C5` answers: ok, grid region, the reference above, 3 × 2.

## 7 · Every change is one transaction

One person's action is one transaction (R100): a list of operations, applied
together. The page sends only the new values (R101).

| Command | What it carries |
| --- | --- |
| transaction | A list of operations: set a value (a value from section 5); set a formula (its text; the engine compiles it); set or remove a property, a style id, a validation id; add, rename, move or remove a block, a named item, a sheet, a comment; insert or delete rows or columns, sort or reorder table rows; copy a region to an address (paste inside the app); add a style or validation to its table |
| undo / redo | A sealed change record, handed back as it came |
| open / save | The file's bytes. An Excel file is turned into commands by the importer outside the engine (R120). |
| settings | The time budget (R90), and "recalculate volatile functions now" (R58) |

## 8 · The engine says what changed; the page reads again

Every answer to a transaction or an undo carries a changed list: the blocks
touched, the rectangles of cells that changed, and the property paths that
changed. The page asks again for the windows it shows that overlap. The engine
never sends anything unasked. When the time budget runs out, the engine drops
the unfinished work and answers `timeout`; the cells it didn't reach stay
marked stale, and the page simply asks again.

A transaction answer is: `header | status | changed: blocks, cell rectangles,
paths | sealed undo record (the app never reads it)`. "Undo edit in Revenue"
is written by the app from the action it sent; the record needs no label.

## 9 · From the worker to the canvas

1. **Engine (worker)** writes the answer straight into one block of bytes.
2. **Transfer**: the block changes owner; no bytes are copied (R112).
3. **Page (main thread)** reads numbers in place while drawing; text only when
   shown.

A debug printer turns any message into readable text for tests and the debug
overlay (R113).

## 10 · Four ideas we dropped, with examples

Each one saved a little speed or space but added a second way of doing
something. All four can come back later as an extra piece, without changing
anything above.

| Idea | Example | What happens instead | Cost of dropping it |
| --- | --- | --- | --- |
| **Merging overlapping reads** | A chart asks for A1:A100 and a form asks for A1:A50 at the same moment. | Both get their own answer: 100 values for the chart, 50 for the form. Nothing works out that they overlap. | 50 values sent twice, about 0.5 KB. Formulas never cross to the page, so they aren't affected. |
| **Two shapes for a window** | A full table of 1,000 cells, and a nearly empty sheet with 20 filled cells. | Both use the same shape: a list of which cells are filled, then their values. The full table costs 18 KB instead of 14 KB; the empty sheet costs almost nothing. | About 4 KB more for a full screen. In return there's one shape to build and test, with no "half full" switch. |
| **A formulas lane** | A "show formulas" view, where every cell shows its formula instead of its result. | The app has no such view. When you edit A4, the page asks for A4 alone and gets its formula with coloured references (cell info, section 3). | Nothing today. If a "show formulas" view is added, it becomes one more lane. |
| **A comments lane** | The pins on cells that have comments. | The outline lists every comment with its cell, and the flags lane marks "has comment" on each cell. | Nothing. The pins are drawn from those two. |
| **A label on undo records** | The menu says "Undo edit in Revenue". | The app writes that text itself, because it knows what you just did. The engine's record stays a sealed box. | Nothing. The "what changed" answer also names the blocks. |

## What you'd be agreeing to

- **One format, both ways.** Commands and answers use the same header, text
  table, values and reference shape.
- **Six questions.** outline, window, cell info, resolve, evaluate and find.
  Anything new is a seventh question, not a change to these.
- **Windows are filled cells plus lanes.** The page names its lanes. The engine
  sends the shown style, so the page never works out the cascade.
- **Change, then read again.** Edits answer with what changed and a sealed undo
  record. The page re-reads what it shows.

