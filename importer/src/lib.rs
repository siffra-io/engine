//! The Excel importer: an Excel workbook in, a `.grid` workbook out.
//!
//! The engine never reads xlsx (P5, D1: Excel is import only). This
//! package reads the workbook, cuts each sheet into blocks, rewrites each
//! formula for its block, and builds the document inside the engine through
//! the engine's own language (R112), the way the app talks to it. The
//! engine then writes the `.grid` file.
//!
//! Nothing is dropped silently: every import answers a report of what was
//! rewritten, what was left out and why, and how many formulas give the
//! answer Excel saved.
//!
//! The core reads and writes bytes only, with no threads and no files, so
//! it can run in the browser later. The command line (`grid-import`) reads
//! the files.

pub mod arrays;
pub mod compare;
pub mod cut;
pub mod dress;
pub mod engine;
pub mod habits;
pub mod intersect;
pub mod keys;
pub mod locals;
pub mod looks;
pub mod names;
pub mod parts;
pub mod read;
pub mod refs;
pub mod regions;
pub mod report;
pub mod shape;
pub mod sizes;
pub mod split;
pub mod tables;
pub mod types;
pub mod wire;

use std::collections::{BTreeMap, HashMap};

use compare::Cause;
use cut::{Cut, Rewritten};
use read::Plain;
use refs::Piece;
use report::Report;
use wire::{Block, Op, Value};

/// The app's grid (AGENTS.md): column width, row height, the box's own
/// letters band and number column, and the most a new block shows before it
/// scrolls.
const BAND: f64 = 32.0;
const SHOWN_COLUMNS: usize = 10;
const SHOWN_ROWS: usize = 20;

/// What one import gives.
pub struct Imported {
    /// The `.grid` file.
    pub grid: Vec<u8>,
    pub report: Report,
}

/// A clock in milliseconds, for the report's times. The core has none of
/// its own, so it runs anywhere.
pub type Clock = fn() -> f64;

/// What a formula cell became.
struct FormulaCell {
    sheet: usize,
    row: u32,
    column: u32,
    block: usize,
    at: (u32, u32),
    /// The Text pieces of the Excel formula: words, operators, constants.
    plain: String,
    reads: Vec<(usize, regions::Box2)>,
}

fn value_of(plain: &Plain) -> Value {
    match plain {
        Plain::Number(n) => Value::Number(*n),
        Plain::Serial(n) => types::serial(*n),
        Plain::Duration(days) => Value::Duration((days * types::DAY_MS).round()),
        Plain::Text(t) => Value::Text(t.clone()),
        Plain::Boolean(b) => Value::Boolean(*b),
        Plain::Error(e) => Value::Error(compare::error_kind(e)),
    }
}

/// A cell's address as Excel writes it: `'Sheet 1'!B3`.
pub fn excel_address(sheet: &str, row: u32, column: u32) -> String {
    let plain = sheet.chars().all(|c| c.is_alphanumeric() || c == '_');
    let sheet = if plain {
        sheet.to_string()
    } else {
        format!("'{}'", sheet.replace('\'', "''"))
    };
    format!("{sheet}!{}{}", refs::letters(column), row + 1)
}

/// The `_type` of a Grid in the app.
const GRID_TYPE: &str = "grid-studio.grid";
/// The operations that make one block.
const BLOCK_OPS: usize = 5;

fn layout(planned: &cut::Planned, sheet: &str, sizes: &sizes::Sizes) -> Value {
    let area = planned.area;
    let number = |n: f64| Value::Number(n);
    let columns: Vec<f64> = (area.columns.0..=area.columns.1)
        .map(|c| sizes.column(c))
        .collect();
    let rows: Vec<f64> = (area.rows.0..=area.rows.1).map(|r| sizes.row(r)).collect();
    let shown = |lines: &[f64], most: usize| lines.iter().take(most).sum::<f64>();
    Value::Object(vec![
        ("x".into(), number(BAND + sizes.x(area.columns.0))),
        ("y".into(), number(BAND + sizes.y(area.rows.0))),
        (
            "width".into(),
            number(BAND + shown(&columns, SHOWN_COLUMNS)),
        ),
        ("height".into(), number(BAND + shown(&rows, SHOWN_ROWS))),
        ("sheet".into(), Value::Text(sheet.to_string())),
        (
            "columns".into(),
            Value::List(columns.into_iter().map(number).collect()),
        ),
        (
            "rows".into(),
            Value::List(rows.into_iter().map(number).collect()),
        ),
    ])
}

/// Imports one workbook from its bytes. `name` is only for the report.
/// `now` is the time NOW and TODAY calculate at, in milliseconds since 1970
/// UTC; without it they give an error.
pub fn import(
    bytes: &[u8],
    name: &str,
    clock: Clock,
    now: Option<f64>,
) -> Result<Imported, String> {
    let started = clock();
    let book = read::read(bytes)?;
    let mut report = Report {
        file: name.to_string(),
        sheets: book.sheets.len(),
        ..Report::default()
    };
    report.times.read = clock() - started;
    if book.local_names > 0 {
        report.rewritten.add_many(
            "a sheet's own name written out on its sheet",
            book.local_names,
            String::new(),
        );
    }
    if book.array_cells > 0 {
        report.rewritten.add_many(
            "array formula over several cells: one INDEX per cell",
            book.array_cells,
            String::new(),
        );
    }
    for other in &book.other_sheets {
        report
            .not_imported
            .add("chart or dialog sheet", other.clone());
    }
    let mark = clock();
    let (defined, mut failed_names, formulas) = prepare(&book, &mut report);
    let name_reads: Vec<refs::Formula> = defined.iter().map(|(_, _, f)| f.clone()).collect();
    let (mut cut, stats) = Cut::shaped(&book, &formulas, &name_reads);
    for (label, n) in [
        ("cut: Excel table made a block", stats.tables),
        ("cut: island split into stacked tables", stats.splits),
        ("cut: title or label made a block's name", stats.titles),
        (
            "cut: label and value pairs glued into an Inputs block",
            stats.glued,
        ),
        (
            "cut: blocks joined because a range reads across them",
            stats.merged,
        ),
    ] {
        if n > 0 {
            report.rewritten.add_many(label, n, String::new());
        }
    }
    let mut grid_names: HashMap<String, String> = HashMap::new();
    // Every Excel name gets a Grid name, even one that won't be made, so a
    // formula never reads a block that happens to share its name.
    for n in defined.iter().map(|(n, _, _)| n).chain(&failed_names) {
        if let std::collections::hash_map::Entry::Vacant(slot) = grid_names.entry(n.to_lowercase())
        {
            slot.insert(names::grid_name(n, &mut cut.taken));
        }
    }
    // The cells each defined name reads, so a formula reading a name that
    // reads a differing cell counts as following it.
    let name_rects: HashMap<String, Vec<(usize, regions::Box2)>> = defined
        .iter()
        .map(|(n, _, formula)| {
            let rects = formula
                .iter()
                .flatten()
                .filter_map(|p| match p {
                    Piece::Ref(found) => {
                        let target = cut::sheet_index(&book, 0, &found.sheet)?;
                        Some((target, cut::rect_of(&found.area, &cut.used(target))))
                    }
                    Piece::Text(_) => None,
                })
                .collect();
            (n.to_lowercase(), rects)
        })
        .collect();
    report.blocks = cut.blocks.len();
    report.blocks_per_sheet = vec![0; book.sheets.len()];
    for b in &cut.blocks {
        report.blocks_per_sheet[b.sheet] += 1;
    }

    // What each cell becomes.
    let mut value_ops: Vec<(usize, u32, u32, Value)> = Vec::new();
    let mut formula_ops: Vec<(usize, u32, u32, String)> = Vec::new();
    let mut formula_cells: Vec<FormulaCell> = Vec::new();
    let mut kept: Vec<(usize, u32, u32, Value)> = Vec::new();
    for (index, sheet) in book.sheets.iter().enumerate() {
        report.cells += sheet.cells.len();
        let used = cut.used(index);
        // Per block column: how many values are numbers, and how many text.
        let mut kinds: HashMap<(usize, u32), (usize, usize)> = HashMap::new();
        for cell in sheet.cells.iter().filter(|c| c.formula.is_none()) {
            let Some((block, _, column)) = cut.place(index, cell.row, cell.column) else {
                continue;
            };
            let entry = kinds.entry((block, column)).or_default();
            match &cell.value {
                Some(Plain::Number(_)) => entry.0 += 1,
                Some(Plain::Text(_)) => entry.1 += 1,
                _ => {}
            }
        }
        for (cell, formula) in sheet.cells.iter().zip(&formulas[index]) {
            let Some((block, row, column)) = cut.place(index, cell.row, cell.column) else {
                continue;
            };
            let address = || excel_address(&sheet.name, cell.row, cell.column);
            let Some(formula) = formula else {
                let Some(v) = &cell.value else { continue };
                // A number typed as text, in a column of numbers.
                if let Plain::Text(t) = v
                    && let Some(n) = types::number_text(t)
                    && kinds
                        .get(&(block, column))
                        .is_some_and(|&(numbers, texts)| types::number_column(numbers, texts))
                {
                    report.rewritten.add(
                        "number typed as text, in a column of numbers",
                        format!("{} {t:?}", address()),
                    );
                    value_ops.push((block, row, column, Value::Number(n)));
                    continue;
                }
                value_ops.push((block, row, column, value_of(v)));
                continue;
            };
            report.formulas += 1;
            let text = cell.formula.as_deref().unwrap_or_default();
            let prefixes = text.matches("_xlfn.").count() + text.matches("_xlws.").count();
            if prefixes > 0 {
                report
                    .rewritten
                    .add_many("_xlfn. prefix dropped", prefixes, address());
            }
            let rewritten = match formula {
                Err(unread) => Rewritten::LeftOut(unread.label()),
                Ok(pieces) => {
                    let empty = |f: &refs::Found| {
                        let Some(target) = cut::sheet_index(&book, index, &f.sheet) else {
                            return false;
                        };
                        let refs::Area::Cells { rows, columns } = f.area else {
                            return false;
                        };
                        let cells = &book.sheets[target].cells;
                        cells
                            .binary_search_by_key(&(rows.0.at, columns.0.at), |c| (c.row, c.column))
                            .map_or(true, |at| {
                                cells[at].value.is_none() && cells[at].formula.is_none()
                            })
                    };
                    match keys::wrap(pieces, empty) {
                        Some((wrapped, n)) => {
                            report.rewritten.add_many(
                                "empty key read as 0, as Excel does (R170)",
                                n,
                                address(),
                            );
                            cut.rewrite(&book, &wrapped, index, block, &mut report.references)
                        }
                        None => cut.rewrite(&book, pieces, index, block, &mut report.references),
                    }
                }
            };
            match rewritten {
                Rewritten::LeftOut(reason) => {
                    report
                        .left_out
                        .add(reason, format!("{} ={text}", address()));
                    if let Some(v) = &cell.value {
                        value_ops.push((block, row, column, value_of(v)));
                    }
                }
                Rewritten::Text(grid_text) => {
                    let (grid_text, renamed) = names::rename(&grid_text, &grid_names);
                    if renamed > 0 {
                        report.rewritten.add_many(
                            "defined name read as a workbook Name",
                            renamed,
                            address(),
                        );
                    }
                    let (grid_text, habits) = habits::rewrite(&grid_text);
                    let (grid_text, placed) = habits::positions(
                        &grid_text,
                        i64::from(cell.row) - i64::from(row),
                        i64::from(cell.column) - i64::from(column),
                    );
                    if placed > 0 {
                        report.rewritten.add_many(
                            "ROW() or COLUMN() counted from the sheet",
                            placed,
                            address(),
                        );
                    }
                    if habits.else_zero > 0 {
                        report.rewritten.add_many(
                            "IF with no else in a SUM: FALSE made 0",
                            habits.else_zero,
                            address(),
                        );
                    }
                    if habits.dates > 0 {
                        report.rewritten.add_many(
                            "date written as text in maths made a DATE (R136)",
                            habits.dates,
                            address(),
                        );
                    }
                    if habits.years > 0 {
                        report.rewritten.add_many(
                            "DATE with a two-digit year: 1900 added, as Excel does",
                            habits.years,
                            address(),
                        );
                    }
                    if habits.criteria > 0 {
                        report.rewritten.add_many(
                            "number written as text in criteria made a number",
                            habits.criteria,
                            address(),
                        );
                    }
                    if habits.switches > 0 {
                        report.rewritten.add_many(
                            "0 or 1 switch made FALSE or TRUE",
                            habits.switches,
                            address(),
                        );
                    }
                    if habits.counted > 0 {
                        report.rewritten.add_many(
                            "comparison counted as a number given to N",
                            habits.counted,
                            address(),
                        );
                    }
                    if habits.flagged > 0 {
                        report.rewritten.add_many(
                            "-- with no exact Grid form, kept (check it)",
                            habits.flagged,
                            address(),
                        );
                    }
                    let pieces = formula.as_ref().ok().map(Vec::as_slice).unwrap_or_default();
                    let plain: String = pieces
                        .iter()
                        .filter_map(|p| match p {
                            Piece::Text(t) => Some(t.as_str()),
                            Piece::Ref(_) => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    let named = compare::words(&plain)
                        .into_iter()
                        .filter_map(|w| name_rects.get(&w.to_lowercase()))
                        .flatten()
                        .copied()
                        .collect::<Vec<_>>();
                    let reads = pieces
                        .iter()
                        .filter_map(|p| match p {
                            Piece::Ref(found) => {
                                let target = cut::sheet_index(&book, index, &found.sheet)?;
                                let used = if target == index {
                                    used
                                } else {
                                    cut.used(target)
                                };
                                Some((target, cut::rect_of(&found.area, &used)))
                            }
                            Piece::Text(_) => None,
                        })
                        .chain(named)
                        .collect();
                    formula_ops.push((block, row, column, grid_text));
                    if let Some(v) = &cell.value {
                        kept.push((block, row, column, value_of(v)));
                    } else {
                        kept.push((block, row, column, Value::Text(String::new())));
                    }
                    formula_cells.push(FormulaCell {
                        sheet: index,
                        row: cell.row,
                        column: cell.column,
                        block,
                        at: (row, column),
                        plain,
                        reads,
                    });
                }
            }
        }
    }
    if cut.text_left_out.get() > 0 {
        report.rewritten.add_many(
            "range added up without its text cells",
            cut.text_left_out.get(),
            name.to_string(),
        );
    }
    report.times.cut = clock() - mark;

    // The document, through the engine's language.
    let mark = clock();
    let mut session = engine::Session::new();
    session.context = now.map(|utc| wire::Context {
        utc_millis: utc.trunc(),
        offset_minutes: 0,
        seed: 1,
    });
    let sheet_ops: Vec<Op> = book
        .sheets
        .iter()
        .map(|s| Op::AddSheet {
            name: s.name.clone(),
        })
        .collect();
    let sheet_ids = match session.apply(&sheet_ops) {
        Ok(ids) => ids,
        Err(_) => {
            // One sheet name the engine doesn't take: plain names instead.
            report.rewritten.add(
                "sheet renamed",
                "every sheet: a name the engine refused".into(),
            );
            let plain: Vec<Op> = (1..=book.sheets.len())
                .map(|n| Op::AddSheet {
                    name: format!("Sheet {n}"),
                })
                .collect();
            session
                .apply(&plain)
                .map_err(|e| format!("sheets refused: {}", e.name()))?
        }
    };
    let sheet_key = |index: usize| -> String {
        if index == 0 {
            "main".to_string()
        } else {
            format!(
                "sheet-{}",
                sheet_ids.get(index).copied().unwrap_or_default()
            )
        }
    };
    let sizes: Vec<sizes::Sizes> = book
        .sheets
        .iter()
        .map(|s| sizes::Sizes::of(&s.parts))
        .collect();
    let mut block_ops = Vec::with_capacity(cut.blocks.len() * BLOCK_OPS);
    for planned in &cut.blocks {
        let k = Block::New(block_ops.len());
        block_ops.push(Op::AddBlock);
        block_ops.push(Op::RenameBlock {
            block: k,
            name: planned.name.clone(),
        });
        block_ops.push(Op::MakeGrid { block: k });
        block_ops.push(Op::MoveBlock {
            block: k,
            layout: layout(planned, &sheet_key(planned.sheet), &sizes[planned.sheet]),
        });
        // Which of the app's bodies draws the block: without it the app
        // takes the block for a plugin's and shows no cells.
        block_ops.push(Op::SetProperty {
            block: k,
            key: "_type".into(),
            value: Value::Text(GRID_TYPE.into()),
        });
    }
    let block_ids = match session.apply(&block_ops) {
        Ok(ids) => ids,
        Err(_) => {
            // Block by block, so one refused name doesn't stop the rest.
            let mut ids = Vec::new();
            for (n, ops) in block_ops.chunks(BLOCK_OPS).enumerate() {
                let local: Vec<Op> = ops.iter().map(|o| renumber(o, Block::New(0))).collect();
                let id = match session.apply(&local) {
                    Ok(made) => made[0],
                    Err(why) => {
                        let fallback = format!("Block {}", n + 1);
                        report.rewritten.add(
                            "block renamed",
                            format!("{} -> {fallback} ({})", cut.blocks[n].name, why.name()),
                        );
                        let mut again = local.clone();
                        again[1] = Op::RenameBlock {
                            block: Block::New(0),
                            name: fallback,
                        };
                        session
                            .apply(&again)
                            .map_err(|e| format!("block refused: {}", e.name()))?[0]
                    }
                };
                ids.push(id);
            }
            ids
        }
    };
    let ops: Vec<Op> = value_ops
        .into_iter()
        .map(|(b, row, column, value)| Op::SetValue {
            block: Block::Id(block_ids[b]),
            row,
            column,
            value,
        })
        .collect();
    for (at, why) in session.apply_each(&ops) {
        if let Op::SetValue { value, .. } = &ops[at] {
            report.refused.add(why.name(), format!("value {value:?}"));
        }
    }

    // Workbook Names, before the formulas that read them. A Name may read
    // another, so those refused are tried again while any goes in.
    let mut name_ops: Vec<(String, Op)> = Vec::new();
    for (n, text, formula) in &defined {
        let grid = grid_names[&n.to_lowercase()].clone();
        let rewritten = match formula {
            Err(unread) => Rewritten::LeftOut(unread.label()),
            Ok(pieces) => {
                // A whole column or row becomes its filled part: a Name's
                // value is calculated and kept, and a whole line of a Grid
                // is a million cells.
                let mut clipped = false;
                let pieces: Vec<Piece> = pieces
                    .iter()
                    .map(|p| match p {
                        Piece::Ref(found) if !matches!(found.area, refs::Area::Cells { .. }) => {
                            clipped = true;
                            let used = cut::sheet_index(&book, 0, &found.sheet)
                                .map(|s| cut.used(s))
                                .unwrap_or_default();
                            let rect = cut::rect_of(&found.area, &used);
                            let end = |at| refs::End { at, fixed: true };
                            Piece::Ref(refs::Found {
                                sheet: found.sheet.clone(),
                                area: refs::Area::Cells {
                                    rows: (end(rect.rows.0), end(rect.rows.1)),
                                    columns: (end(rect.columns.0), end(rect.columns.1)),
                                },
                            })
                        }
                        other => other.clone(),
                    })
                    .collect();
                if clipped {
                    report.rewritten.add(
                        "defined name over whole columns or rows: its filled part",
                        format!("{n} ={text}"),
                    );
                }
                cut.rewrite(&book, &pieces, 0, usize::MAX, &mut (0, 0))
            }
        };
        match rewritten {
            Rewritten::LeftOut(reason) => {
                report
                    .not_imported
                    .add(&format!("defined name: {reason}"), format!("{n} ={text}"));
                failed_names.push(n.clone());
            }
            Rewritten::Text(body) => {
                let (body, _) = names::rename(&body, &grid_names);
                let (body, _) = habits::rewrite(&body);
                name_ops.push((
                    n.clone(),
                    Op::AddName {
                        name: grid,
                        formula: body,
                    },
                ));
            }
        }
    }
    loop {
        let ops: Vec<Op> = name_ops.iter().map(|(_, o)| o.clone()).collect();
        let refused = session.apply_each(&ops);
        let went_in = ops.len() - refused.len();
        if refused.is_empty() || went_in == 0 {
            for (at, why) in refused {
                let (n, op) = &name_ops[at];
                if let Op::AddName { name, formula } = op {
                    report.refused.add(
                        &format!("defined name: {}", why.name()),
                        format!("{n} as {name} {formula}"),
                    );
                }
                failed_names.push(n.clone());
            }
            break;
        }
        let again: Vec<usize> = refused.iter().map(|(at, _)| *at).collect();
        name_ops = again.into_iter().map(|at| name_ops[at].clone()).collect();
    }
    report.names = defined
        .iter()
        .filter(|(n, _, _)| !failed_names.contains(n))
        .count();
    report.times.values = clock() - mark;

    let mark = clock();
    let ops: Vec<Op> = formula_ops
        .into_iter()
        .map(|(b, row, column, text)| Op::SetFormula {
            block: Block::Id(block_ids[b]),
            row,
            column,
            text,
        })
        .collect();
    let refused = session.apply_each(&ops);
    report.times.formulas = clock() - mark;
    let mut refused_cells = vec![false; formula_cells.len()];
    let mut instead = Vec::new();
    for (at, why) in refused {
        refused_cells[at] = true;
        let cell = &formula_cells[at];
        if let Op::SetFormula { text, .. } = &ops[at] {
            report.refused.add(
                why.name(),
                format!(
                    "{} {text}",
                    excel_address(&book.sheets[cell.sheet].name, cell.row, cell.column)
                ),
            );
        }
        let (b, row, column, value) = kept[at].clone();
        if !matches!(&value, Value::Text(t) if t.is_empty()) {
            instead.push(Op::SetValue {
                block: Block::Id(block_ids[b]),
                row,
                column,
                value,
            });
        }
    }
    session.apply_each(&instead);
    report.converted = formula_cells.len() - refused_cells.iter().filter(|r| **r).count();

    // Same answers.
    let mark = clock();
    let mut results: HashMap<usize, HashMap<(u32, u32), wire::Drawn>> = HashMap::new();
    let mut reasons: HashMap<(usize, (u32, u32)), wire::Why> = HashMap::new();
    let mut wanted: Vec<bool> = vec![false; cut.blocks.len()];
    for (i, cell) in formula_cells.iter().enumerate() {
        if !refused_cells[i] {
            wanted[cell.block] = true;
        }
    }
    for (b, planned) in cut.blocks.iter().enumerate() {
        if !wanted[b] {
            continue;
        }
        let rows = planned.area.rows.1 - planned.area.rows.0 + 1;
        let columns = planned.area.columns.1 - planned.area.columns.0 + 1;
        match session.cells(block_ids[b], rows, columns) {
            Ok((cells, whys)) => {
                results.insert(b, cells.into_iter().map(|(r, c, v)| ((r, c), v)).collect());
                for why in whys {
                    reasons.insert((b, (why.row, why.column)), why);
                }
            }
            Err(why) => report
                .refused
                .add(why.name(), format!("reading block {}", planned.name)),
        }
    }
    // Per sheet, per column, the rows of formulas whose results differ.
    let mut differing: Vec<BTreeMap<u32, std::collections::BTreeSet<u32>>> =
        vec![BTreeMap::new(); book.sheets.len()];
    let mut seen = Vec::new();
    // Per sheet, per column, the rows holding text.
    let texts: Vec<BTreeMap<u32, std::collections::BTreeSet<u32>>> = book
        .sheets
        .iter()
        .map(|sheet| {
            let mut columns: BTreeMap<u32, std::collections::BTreeSet<u32>> = BTreeMap::new();
            for c in &sheet.cells {
                if c.formula.is_none() && matches!(c.value, Some(Plain::Text(_))) {
                    columns.entry(c.column).or_default().insert(c.row);
                }
            }
            columns
        })
        .collect();
    for (i, cell) in formula_cells.iter().enumerate() {
        if refused_cells[i] {
            continue;
        }
        let sheet = &book.sheets[cell.sheet];
        let excel = sheet
            .cells
            .binary_search_by_key(&(cell.row, cell.column), |c| (c.row, c.column))
            .ok()
            .and_then(|at| sheet.cells[at].value.as_ref());
        let empty = wire::Drawn::Empty;
        let grid = results
            .get(&cell.block)
            .and_then(|cells| cells.get(&cell.at))
            .unwrap_or(&empty);
        report.compared += 1;
        if compare::same(excel, grid) {
            report.same += 1;
        } else {
            seen.push((i, excel.cloned(), grid.clone()));
            differing[cell.sheet]
                .entry(cell.column)
                .or_default()
                .insert(cell.row);
        }
    }
    // Names whose formula changes on its own (NOW, TODAY, RAND).
    let volatile_names: Vec<String> = book
        .names
        .iter()
        .filter(|(_, f)| {
            compare::calls(f).iter().any(|c| {
                matches!(
                    c.as_str(),
                    "NOW" | "TODAY" | "RAND" | "RANDBETWEEN" | "RANDARRAY"
                )
            })
        })
        .map(|(n, _)| n.clone())
        .collect();
    for (i, excel, grid) in seen {
        let cell = &formula_cells[i];
        let follows = cell.reads.iter().any(|(sheet, rect)| {
            differing[*sheet]
                .range(rect.columns.0..=rect.columns.1)
                .any(|(column, rows)| {
                    rows.range(rect.rows.0..=rect.rows.1).any(|&row| {
                        !(row == cell.row && *column == cell.column && *sheet == cell.sheet)
                    })
                })
        });
        // A range holding text, which Grid's aggregates refuse and
        // Excel's skip.
        let text_in_range = cell.reads.iter().any(|(sheet, rect)| {
            (rect.rows.0 != rect.rows.1 || rect.columns.0 != rect.columns.1)
                && texts[*sheet]
                    .range(rect.columns.0..=rect.columns.1)
                    .any(|(_, rows)| rows.range(rect.rows.0..=rect.rows.1).next().is_some())
        });
        let cause = if follows {
            Cause::Follows
        } else if text_in_range && grid == wire::Drawn::Error(siffra_engine::ErrorKind::Value) {
            Cause::GridRule("text in a range a function adds up")
        } else {
            compare::own_cause(
                &cell.plain,
                excel.as_ref(),
                &grid,
                &failed_names,
                &volatile_names,
                reasons.get(&(cell.block, cell.at)),
            )
        };
        let text = match &ops[i] {
            Op::SetFormula { text, .. } => text.as_str(),
            _ => "",
        };
        report.differs.add(
            &cause.label(),
            format!(
                "{}: Excel {} | Grid {} | {text}",
                excel_address(&book.sheets[cell.sheet].name, cell.row, cell.column),
                report::show_plain(excel.as_ref()),
                report::show_drawn(&grid)
            ),
        );
    }
    report.times.compare = clock() - mark;

    let mark = clock();
    let saved = parts::modified(bytes).or(now).unwrap_or(0.0);
    dress::dress(
        &mut session,
        &book,
        &cut,
        &block_ids,
        &grid_names,
        saved,
        &mut report,
    );
    report.times.looks = clock() - mark;

    let mark = clock();
    let grid = session
        .save(true)
        .map_err(|e| format!("save refused: {}", e.name()))?;
    report.times.save = clock() - mark;
    report.grid_bytes = grid.len();
    report.times.total = clock() - started;
    Ok(Imported { grid, report })
}

/// The same operation with its block given as `block` (for a one-block
/// transaction of the [`BLOCK_OPS`] that make a block).
fn renumber(op: &Op, block: Block) -> Op {
    match op {
        Op::RenameBlock { name, .. } => Op::RenameBlock {
            block,
            name: name.clone(),
        },
        Op::MakeGrid { .. } => Op::MakeGrid { block },
        Op::MoveBlock { layout, .. } => Op::MoveBlock {
            block,
            layout: layout.clone(),
        },
        Op::SetProperty { key, value, .. } => Op::SetProperty {
            block,
            key: key.clone(),
            value: value.clone(),
        },
        other => other.clone(),
    }
}

/// A defined name: Excel's name, its formula text, and the formula read.
type Defined = (String, String, refs::Formula);

/// Reads the defined names and every formula, with Excel's implicit
/// intersection and OFFSET by numbers written out. Answers the names that
/// come across, those that don't, and each sheet's formulas by cell.
#[allow(clippy::type_complexity)]
fn prepare(
    book: &read::Book,
    report: &mut Report,
) -> (Vec<Defined>, Vec<String>, Vec<Vec<Option<refs::Formula>>>) {
    // Defined names: Excel's own (print area, filter range) are left out.
    let mut defined: Vec<(String, String, refs::Formula)> = Vec::new();
    // Names that don't come across: formulas reading them give #NAME?.
    let mut failed_names: Vec<String> = Vec::new();
    for (n, text) in &book.names {
        if n.starts_with("_xlnm.") {
            report
                .not_imported
                .add("Excel's own name (print area, filter range)", n.clone());
            continue;
        }
        let text = text.trim_start_matches('=');
        if text.contains("#REF!") {
            report
                .not_imported
                .add("defined name pointing at #REF!", format!("{n} ={text}"));
            failed_names.push(n.clone());
            continue;
        }
        // A name made for one sheet only can repeat across sheets; Grid
        // Names are workbook-wide, so the first one wins.
        if defined.iter().any(|(d, _, _)| d.eq_ignore_ascii_case(n)) {
            report.not_imported.add(
                "defined name repeated for another sheet (the first is kept)",
                format!("{n} ={text}"),
            );
            continue;
        }
        defined.push((n.clone(), text.to_string(), refs::read(text)));
    }

    // Formulas read for their references, after Excel's implicit
    // intersection is written out.
    let lines: HashMap<String, intersect::Line> = defined
        .iter()
        .filter_map(|(n, _, f)| Some((n.to_lowercase(), intersect::Line::of(f)?)))
        .collect();
    let formulas: Vec<Vec<Option<refs::Formula>>> = book
        .sheets
        .iter()
        .map(|s| {
            s.cells
                .iter()
                .map(|c| {
                    let text = c.formula.as_deref()?;
                    let (text, n) = intersect::names(text, c.row, c.column, &lines);
                    if n > 0 {
                        report.rewritten.add_many(
                            "name over a column used as one value: the cell across (implicit intersection)",
                            n,
                            excel_address(&s.name, c.row, c.column),
                        );
                    }
                    let read = refs::read(&text).map(|pieces| {
                        let (pieces, n) = intersect::references(pieces, c.row, c.column);
                        if n > 0 {
                            report.rewritten.add_many(
                                "column used as one value: the cell across (implicit intersection)",
                                n,
                                excel_address(&s.name, c.row, c.column),
                            );
                        }
                        let (pieces, done, left) = habits::offsets(pieces);
                        if done > 0 {
                            report.rewritten.add_many(
                                "OFFSET by numbers: the range it points at",
                                done,
                                excel_address(&s.name, c.row, c.column),
                            );
                        }
                        if left > 0 {
                            report.rewritten.add_many(
                                "OFFSET by a cell: kept, Grid has no OFFSET (check it)",
                                left,
                                excel_address(&s.name, c.row, c.column),
                            );
                        }
                        pieces
                    });
                    Some(read)
                })
                .collect()
        })
        .collect();
    (defined, failed_names, formulas)
}

/// One sheet's blocks under each cut.
pub struct SheetCuts {
    pub sheet: String,
    pub old: Vec<regions::Box2>,
    pub new: Vec<regions::Box2>,
    /// The new cut before references join blocks.
    pub before_reads: Vec<regions::Box2>,
}

/// Each sheet's blocks under the old cut and the new one, without building
/// anything: for scoring the cut (step 3).
#[allow(clippy::type_complexity)]
pub fn cuts(bytes: &[u8]) -> Result<Vec<SheetCuts>, String> {
    let book = read::read(bytes)?;
    let mut report = Report::default();
    let (defined, _, formulas) = prepare(&book, &mut report);
    let name_reads: Vec<refs::Formula> = defined.iter().map(|(_, _, f)| f.clone()).collect();
    let old = Cut::islands(&book, &formulas, &name_reads);
    let (new, stats) = Cut::shaped(&book, &formulas, &name_reads);
    let boxes = |cut: &Cut, sheet: usize| -> Vec<regions::Box2> {
        cut.blocks
            .iter()
            .filter(|b| b.sheet == sheet)
            .map(|b| b.area)
            .collect()
    };
    Ok(book
        .sheets
        .iter()
        .enumerate()
        .map(|(i, s)| SheetCuts {
            sheet: s.name.clone(),
            old: boxes(&old, i),
            new: boxes(&new, i),
            before_reads: stats.before_reads[i].clone(),
        })
        .collect())
}
