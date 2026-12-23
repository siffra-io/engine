# The .grid file format

> This is the design note behind the `.grid` file, written before it was
> built. The exact layout is [SPEC.md](../engine/SPEC.md) R192–R201 and R231.
> Since then: formula results *can* be saved, as a derived chunk, when the
> app asks; the format stays version 0.x until 1.0, so "1.0" below reads as
> "the first released version"; and from version 0.6 on, every format change
> ships an upgrade step.

## Recommendation

Save a Siffra workbook as **one binary file made of tagged chunks**, each compressed with deflate. Every chunk says whether an older app can skip it, keep it, or must refuse the file. That one rule is what lets us add features for years without breaking old files or old apps.

On 13 real Excel workbooks the file came out at **about 1/10 the size of the xlsx** (1.3 MB against 13.9 MB in total). Fill-heavy sheets shrink about 100 times. It was built along with three alternatives, and all 169 round trips came back exact.

The file stores only what you made: values, formulas as text, blocks, names, looks and validations. It never stores the engine's internals or computed results. On open the engine calculates everything, which our new sliced recalc keeps smooth.

## What Excel got wrong, and our rule for each

Excel's real mistake isn't XML or zip. It made the file a copy of its own internals, so every quirk became a promise it had to keep forever.

| Excel did | What went wrong | Our rule |
| --- | --- | --- |
| Saved its internals (1900 leap-year bug, shared-string and style indexes, calc chain) | Every internal quirk became permanent | **F1.** Save only what you made, never engine internals |
| Saved the formula and its last result, plus a calc order file | They drift apart, then "We found a problem with some content" | **F2.** Results aren't saved in 1.0. Anything derived later is optional and safe to drop |
| New functions saved as `_xlfn.XLOOKUP` so older Excel shows #NAME? | Formula text depends on the app version | **F3.** Formulas are plain text with full names. An unknown function is kept as typed and shows #NAME? |
| Counts and sizes that must agree with each other | One mismatch and the file is "corrupt" | **F4.** Nothing is stored twice |
| Extensions bolted on later (extLst, mc:Ignorable) | Complex, and every reader handles them differently | **F5.** Every part says from day one whether an old app may skip it, keep it, or must refuse the file |
| Verbose XML that has to be parsed whole | Slow to open, heavy on memory | **F6.** Compact binary, compressed in sections, each with its own checksum |
| A 6,000-page spec in two variants | Nobody implements all of it | **F7.** One short spec, one variant. A file saved by every version stays in the repo and is opened by every later version, forever |
| One big jump (.xls to .xlsx) | Two formats to support for decades | **F8.** Small upgrade steps (v1 to v2 to v3) run before the engine opens the file |

## What the file looks like inside

![file layout · header, 4 chunks in 1.0, later chunks](file-format-layout.png)

The order is fixed: words first, then blocks and names, then formulas, then cells. Names have to arrive before the formulas that use them; the other way round, opening was 40× slower in the test. Formulas filled down a column are stored once, which is where most of the size saving comes from.

## How old and new versions get along

Each chunk carries three flags, borrowed from PNG, which has opened every image ever saved since 1996:

- **Must understand.** An older app that doesn't know this chunk refuses the file and says "This file uses a feature from a newer Siffra; update to open it." It never opens a file it might get wrong.
- **Derived.** Something that can be rebuilt, such as a thumbnail. An older app drops it.
- **Safe to copy.** An older app may keep the chunk when it edits the file. Without this flag, it keeps the chunk only if nothing was edited, and warns before saving that newer parts will be lost.

The same idea works inside values. Every value kind added after 1.0 carries its own length, so an old app can step over it and keep it untouched.

The engine developer ran a drill with a "v1" and a "v2" app. All seven checks passed:

1. v2 opens a v1 file. A small upgrade step runs first, outside the engine.
2. v1 opens a v2 file. It keeps v2's new value kind (Money) and new chunks (comments, thumbnail) without understanding them.
3. v1 saves without edits, and v2 still reads Money and the comments back. No byte was lost.
4. v2 saving its own file without changes gives the identical bytes.
5. v1 edits cells. It drops the comments (anchored to cells, so not safe to copy) and the thumbnail (derived), keeps Money, and warns first.
6. v1 refuses a must-understand chunk (merged cells) with the "update to open it" message.
7. A flipped byte is caught by the chunk's checksum.

The first real use of this rule is the `SHET` chunk, added in version 0.2 (Nov 30, 2026). It holds which sheets are hidden and each sheet's tab colour, and is written only when some sheet has either. It is not must-understand, so files saved by 0.1 open unchanged, and an app from before it opens a 0.2 file with every sheet shown and no tab colours. Tab order needed no new chunk: it is the order the sheets are already saved in.

Version 0.3 (Dec 16, 2026) changes a unit and no layout. A row height or column width is saved as a whole number of 8 px steps, from 0 to 255 (0 to 2,040 px); before, the number counted 4 px. A file with a larger size is refused as damaged. No app had saved sizes before 0.3, so older files open the same.

From the public beta on, older files are upgraded (Dec 19, 2026). The format stays version 0.x and may still change in breaking ways, but version 0.6 is the first public beta version, and every format change after it ships one upgrade step, from the version before to the new one. When a file opens, the steps from its version up to the current one run in order, and then the file is read as a current file. So a workbook saved by any beta version opens in every later one. A step only rewrites the file's chunks: it never sees the document, and the reader has no branches by version. The steps ship with the engine, so no app can skip them. A change that older files need nothing for still gets a step, one that changes nothing, so there is always one step per version. Files older than 0.6 are pre-release and get no upgrade. Golden files are kept for every version from 0.6 on, never changed and never deleted, and the tests open each one with the current reader. Version 1.0 still waits for launch with real customers.

Version 0.7 (Dec 20, 2026) is the first change after the beta began, and the first upgrade step. A Name can now point at a range of Table fields, such as `Expenses[Price:Qty]`, saved as its two end fields. Older files have no such reference, so the step from 0.6 to 0.7 changes nothing. Formulas in cells needed no change: they are saved as text.

Version 0.8 (Dec 20, 2026) adds the list of Table fields, such as `Expenses[Price,Qty]` or `Expenses[Jan:Mar,Total]`. A Name that points at one saves its pieces in the written order, each a field or the two ends of a range. Older files have no such reference, so the step from 0.7 to 0.8 changes nothing.

Version 0.9 (Dec 23, 2026) adds calculated Table fields. A field's formula is saved once, with the Table, and not in each row. Such a Table is the first value kind added after the beta that carries its own length, so a 0.8 app steps over it. Older files have no calculated fields, so the step from 0.8 to 0.9 changes nothing.

One codec in 1.0, deflate. A new codec later is itself a must-understand change: apps learn to read it one release before any app writes it.

## File size and speed

![Lab run · 10 Enron corpus workbooks + 3 repo fixtures, no formatting](file-format-sizes.png)

The Enron workbooks come from the Enron spreadsheet corpus (Hermans and
Murphy-Hill, 2015), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/),
from <https://figshare.com/articles/dataset/Enron_s_Spreadsheets_and_Related_Emails_A_Dataset_and_Analysis/1221767>.

The saving comes mostly from storing a filled-down formula once: outages has 175,568 formulas but only 186 different ones. A workbook where nearly every formula is different (notification) shrinks only 1.3×. The test workbooks have no formatting; looks add one more column of numbers per cell, which compresses the same way.

Across all 13, the other designs came to 16.2 MB for the zip of JSON and 21.7 MB for SQLite, against 1.3 MB for chunks.

Opening speed barely depends on the format. 80 to 95% of opening is the engine building the document. The largest test book opens in about 45 ms in the browser engine, the messiest in about 230 ms, and JSON is 3 to 7× slower. Saving takes 2 to 270 ms. The format adds about 100 KB to the app, or nothing if we use the browser's own deflate.

## Pros, cons and what we rejected

| Option | Pros | Cons |
| --- | --- | --- |
| **Chunks + deflate (recommended)** | Smallest practical file, fastest save, every rule built in. Deflate is in every language and built into the browser, so it adds 0 KB. About 300 lines of code | Not readable by eye: we need a small `grid dump` tool for debugging |
| Same parts inside a zip | Same size and speed, and any unzip tool can list it | Zip repeats its own headers (the F4 problem) and brings options like zip64 and encryption. Adds 290 KB to the app |
| Zip of JSON (xlsx with JSON) | Anyone can read it | 1.2× the xlsx overall, up to 4× with many blocks. Opens 3 to 7× slower and uses up to 6× the memory. JSON readers can change the last digit of a number |
| SQLite | Proven for decades | The biggest, 1.6× the xlsx. Adds 940 KB to the app. Its strengths (random access, saving in place) don't help, because the engine loads everything anyway |
| A log of every edit | Easy history | Our edit commands will change. Replaying old commands forever is the worst trap for compatibility |

The biggest con of the recommendation is honesty about first open. With no saved results, a big workbook calculates when it opens. The app stays usable while it does (sliced recalc), and cells fill in as they finish. If that becomes a problem, results can come back in a 1.x as a derived chunk, without breaking any file.

## Your decisions

1. **The container:** chunks + deflate, with the three flags. *Recommended.*
2. **Results in the file:** not in 1.0, and only the slot for them is reserved. *Recommended.* The other choice is to save results now, for an instant first view, at the cost of files up to 5× bigger that go stale whenever a function changes.
3. **A file extension:** for example `.grid`. This one is yours to name.

## What building it takes

- **Engine:** open and save, plus one new command, "add a block with this id", since ids are never reused and real files have gaps. It goes into MODEL.md as rules, with golden files checked in CI. Roughly one engine ticket.
- **App:** Open, Save and Save as, the "update to open it" message, and the "newer parts will be lost" warning. These need a short design pass first.
- **Not covered yet:** where files live (on your computer, in the cloud, or both). That is a separate conversation from the format.

The engine developer's full numbers and code are kept with the project's own files, outside this repository.
