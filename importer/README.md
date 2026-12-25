# importer

Turns Excel workbooks into `.grid` workbooks. Excel is import only (D1),
and the engine never reads xlsx (P5), so this is its own package: it reads
the workbook, cuts each sheet into blocks, rewrites each formula for its
block, and builds the document inside the engine through the engine's own
language (R112), the way the app does. The engine writes the `.grid` file.

```sh
pnpm importer <file or folder>... [--out <folder>] [--summary <file.jsonl>] [--jobs <n>] [--limit <n>]
pnpm importer:test
```

With `--out`, each workbook's `.grid` and its report (`<name>.report.txt`)
are written there. `--summary` writes one JSON line per workbook. The
scoreboard is printed at the end:

- **Converted**: the share of formulas that import and compile, with what
  the importer left out and what the engine refused, by reason.
- **Same answers**: the share of formula results equal to the last result
  Excel saved, with the rest by cause (below).
- **Speed**: the workbook with the most formulas, by stage.
- **Blocks**: blocks per sheet.

## What it does today (step 1)

- Reads values and formulas with calamine. For xlsx it moves each shared
  formula from its anchor cell, as Excel does; calamine 0.38 moves it from
  the top-left of the range, which is wrong when the anchor isn't there.
- Cuts each sheet into blocks (step 3, below).
- Every block says it is the app's Grid (`_type`, `grid-studio.grid`): a block
  without a `_type` opens in the app as a plugin's, with no cells drawn.
- Each Excel sheet becomes a sheet; the first one is the app's `main`. Each
  block's `_layout` places it where its cells sat, 112 by 32 px a cell, and
  shows at most 10 columns and 20 rows before it scrolls.
- Keeps frozen rows and columns: a Grid that starts in the sheet's frozen
  part and goes on past it gets its own share of them, as `frozen_rows` and
  `frozen_columns` in the block's `_look` (`parts.rs`, `dress.rs`). A frozen
  part no Grid crosses is listed in the report. xlsx only.
- Builds through `apply` transactions. Values and formulas go in chunks; a
  refused chunk is split in halves until the refused operation stands alone,
  and that cell keeps its last value.
- Reads every formula's result back with `window` and compares it with
  Excel's saved result. A different result is put down to one cause, first
  match wins:
  1. it reads a cell whose result already differs;
  2. a Grid rule: an empty cell stays empty where Excel shows 0, Excel
     rounds a tiny difference to 0, a function refuses text in a range,
     or an empty key finds empty cells (R170);
  3. it calls a function that is still the stub (R59a), or one Grid
     doesn't have;
  4. it calls NOW, TODAY or RAND;
  5. a missing rewrite: a defined name that didn't come across, `#VALUE!`
     from strict types (R136), TRUE counted as 1;
  6. otherwise the importer.
- Writes a report per workbook: what was rewritten, left out, refused and
  different, with examples, and what isn't brought across yet.

## The cut (step 3)

In five passes (`tables.rs`, `shape.rs`, `cut.rs`):

1. **Excel tables** (Insert > Table) become blocks of their own range.
2. **Islands**: filled cells joined to their eight neighbours. A column or
   two on the right edge that runs on through blank bands (two rows or
   more holding only that column) comes off, and the rest is cut again. A
   header row with a blank row or two under it joins the data below. Parts
   with a blank row or two between them join when their columns line up and
   their kinds agree, unless the lower part starts with a row of text
   (a new table's title or field names). Across a blank column or two, a
   narrow left part (labels) joins, and so does a part with the same top
   and bottom rows, unless both have the same columns of kinds (the same
   table repeated).
3. **Shape**: a title (one text cell over a wider island) is taken off and
   names the block; other single cells sticking out of the top, bottom or
   sides come off too. Two tables stacked with no gap (a row of text
   headers right after a row of numbers) are split, and so are tables side
   by side with no gap (column kinds repeating, `side_by_side`).
4. **Crumbs**: a lone text cell up to two rows above a block names it. Two
   or more label and value pairs standing alone are glued into one
   "Inputs" Grid, placed right of the sheet; formulas read them there.
5. **References**: a range that reads across blocks joins them (counted),
   except a range given whole to SUM, COUNT, COUNTA, AVERAGE, MAX, MIN or
   PRODUCT: it is written as one part per block (`split.rs`), since the
   blank cells between them count for nothing.

A text cell that becomes a name is not a cell any more, and nothing reads
it. The report counts each pass under "Rewritten" (`cut: ...`).

`cut-score` scores the cut against DECO's hand-marked tables (Koci and
others, 2019), precision and recall, exact and at overlap 0.9 (`--dump`
writes each sheet's blocks as JSON lines, `--misses` the tables missed):

```sh
cargo run --release --manifest-path importer/Cargo.toml --bin cut-score -- \
  <rangeAnnotations.csv> <enron folder>
```

DECO has no licence, so it stays out of git: pass the path of your own copy
of its `rangeAnnotations.csv`.

## Rewrites (step 2)

Each is counted in the report under "Rewritten".

- **Dates and times** (`types.rs`): a number in a date or time format
  becomes a Date (whole serial), a Time (under a day), a DateTime, or a
  Duration (`[h]:mm` formats). Excel's 29 February 1900 (serial 60) stays a
  Number; serials before it are moved one day, as Excel counts them.
- **Numbers typed as text** in a column of numbers (four in five values,
  at least three) become Numbers. Text with a leading zero stays text.
- **Switches** (`habits.rs`): a 0 or 1 given to a TRUE/FALSE switch
  (VLOOKUP's last argument and the others in FORMULAS.md) becomes FALSE or
  TRUE.
- **Comparisons counted as numbers**: `--(A1>5)` and `(A1>5)*B1`
  become `N(A1>5)`. Any other `--` is kept and flagged.
- **Defined names** (`names.rs`) become workbook Names holding their
  definition as a formula. Names are letters and digits, never all
  capitals: `DDENA_USERS` is `DdenaUsers`. Formulas are rewritten to the new
  name. A name over whole columns holds its filled part. Excel's own names
  (print area, filter range), names pointing at `#REF!` or another workbook,
  and a sheet-only name repeated on another sheet are listed, not made.
- **Implicit intersection** (`intersect.rs`): in a formula written before
  dynamic arrays, a column used as one value (`=B2:B9*2`, or a name over a
  column) means the cell in the formula's own row. Rewritten only next to
  arithmetic or a comparison, and only inside functions that take single
  values, since array formulas can't be told apart.
- **OFFSET by numbers**: `OFFSET(A1,2,1)` becomes `B3`. Grid has no OFFSET
  on purpose; any other OFFSET is kept and flagged.
- **`_xlfn.`** prefixes are dropped.
- NOW and TODAY calculate at the time of the import (R207).

The list of functions still on the stub is read from
`engine/src/formulas/shapes.rs` at build time (`build.rs`). PLACEHOLDER until the
engine can say which functions are built.

## Layout

- `read.rs`: the workbook's cells, values and formula text.
- `refs.rs`: references in Excel formula text, and moving a formula.
- `regions.rs`, `cut.rs`: blocks, and formula text rewritten for them.
- `types.rs`, `habits.rs`, `names.rs`, `intersect.rs`: the step 2 rewrites.
- `tables.rs`, `shape.rs`: the step 3 cut; `bin/cut-score.rs` scores it.
- `wire.rs`: the requests and answers of the engine's language it uses.
- `engine.rs`: one engine, chunked transactions, windows, open and save.
- `compare.rs`: same answers, and the causes.
- `report.rs`: the report, as text and as one JSON line.
- `bin/grid-import.rs`: the command line and the scoreboard. The core has
  no threads and reads no files, so it can run in the browser later.

## Corpus

The Enron corpus (Hermans and Murphy-Hill, 2015; CC BY 4.0): 15,929 files,
`spreadsheets.7z` from
https://figshare.com/articles/dataset/Enron_s_Spreadsheets_and_Related_Emails_A_Dataset_and_Analysis/1221767.
