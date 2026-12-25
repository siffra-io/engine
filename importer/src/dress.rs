//! Looks, validation and comments put on the blocks (step 5), after the
//! values and formulas. What Grid has an exact form for comes across; the
//! rest is counted by reason, so the report can list it.

use std::collections::HashMap;

use crate::cut::{Cut, Rewritten};
use crate::engine::Session;
use crate::parts::Validation;
use crate::read::Book;
use crate::refs::{self, Area, Piece};
use crate::regions::Box2;
use crate::report::Report;
use crate::sizes::{COLUMN, ROW, Sizes};
use crate::wire::{Block, Op, Value};
use crate::{habits, names};

/// Days from Excel's day 0 (1899-12-30) to 1970-01-01.
const EPOCH: f64 = 25_569.0;

/// Puts the looks, validations and comments on the blocks. `blocks` are
/// the engine ids of `cut.blocks`; `saved` is when the workbook was last
/// saved, the time each comment carries.
pub fn dress(
    session: &mut Session,
    book: &Book,
    cut: &Cut,
    blocks: &[u64],
    grid_names: &HashMap<String, String>,
    saved: f64,
    report: &mut Report,
) {
    looks(session, book, cut, blocks, report);
    freeze(session, book, cut, blocks, report);
    for (index, sheet) in book.sheets.iter().enumerate() {
        // Lines with a size of their own, within the filled area.
        let sizes = Sizes::of(&sheet.parts);
        let used = cut.used(index);
        report.looks.sized.0 += (used.columns.0..=used.columns.1)
            .filter(|&c| sizes.column(c) != COLUMN)
            .count();
        report.looks.sized.1 += (used.rows.0..=used.rows.1)
            .filter(|&r| sizes.row(r) != ROW)
            .count();
        let hidden_columns: u32 = sheet
            .parts
            .columns
            .iter()
            .filter(|c| c.hidden)
            .map(|c| c.last - c.first + 1)
            .sum();
        let hidden_rows = sheet.parts.rows.iter().filter(|r| r.hidden).count();
        if hidden_columns > 0 {
            report.looks.left.add_many(
                "hidden column (shown)",
                hidden_columns as usize,
                sheet.name.clone(),
            );
        }
        if hidden_rows > 0 {
            report
                .looks
                .left
                .add_many("hidden row (shown)", hidden_rows, sheet.name.clone());
        }
        if sheet.parts.merged > 0 {
            report.looks.left.add_many(
                "merged cells (each cell on its own)",
                sheet.parts.merged,
                sheet.name.clone(),
            );
        }
        validations(session, book, cut, blocks, grid_names, index, report);
        comments(session, cut, blocks, index, sheet, saved, report);
    }
}

/// How many of a Grid's first lines are frozen, when the sheet's first
/// `frozen` ones are and the Grid covers `lines`. None when it ends with the
/// frozen part or before it, so nothing of it would scroll.
fn frozen_in(frozen: u32, lines: (u32, u32)) -> u32 {
    if lines.1 >= frozen {
        frozen.saturating_sub(lines.0)
    } else {
        0
    }
}

/// Excel freezes a sheet's first lines. A Grid that starts in them and goes
/// on past them keeps its own part of them in view: the counts the app reads
/// in the block's hidden `_look`. This writes the whole `_look`: anything else
/// the import ever puts there must be merged with it.
fn freeze(session: &mut Session, book: &Book, cut: &Cut, blocks: &[u64], report: &mut Report) {
    let mut ops = Vec::new();
    // Whether a sheet's frozen rows and columns reached a Grid.
    let mut reached = vec![(false, false); book.sheets.len()];
    for (planned, &id) in cut.blocks.iter().zip(blocks) {
        let (rows, columns) = book.sheets[planned.sheet].parts.frozen;
        let rows = frozen_in(rows, planned.area.rows);
        let columns = frozen_in(columns, planned.area.columns);
        let look: Vec<(String, Value)> = [("frozen_rows", rows), ("frozen_columns", columns)]
            .into_iter()
            .filter(|&(_, count)| count > 0)
            .map(|(key, count)| (key.to_string(), Value::Number(f64::from(count))))
            .collect();
        if look.is_empty() {
            continue;
        }
        report.looks.frozen.0 += usize::from(rows > 0);
        report.looks.frozen.1 += usize::from(columns > 0);
        reached[planned.sheet].0 |= rows > 0;
        reached[planned.sheet].1 |= columns > 0;
        ops.push(Op::SetProperty {
            block: Block::Id(id),
            key: "_look".into(),
            value: Value::Object(look),
        });
    }
    for (sheet, reached) in book.sheets.iter().zip(reached) {
        let frozen = sheet.parts.frozen;
        if sheet.cells.is_empty() {
            continue;
        }
        for (lines, there, reason) in [
            (
                frozen.0,
                reached.0,
                "frozen rows (no block goes on below them)",
            ),
            (
                frozen.1,
                reached.1,
                "frozen columns (no block goes on past them)",
            ),
        ] {
            if lines > 0 && !there {
                report.looks.left.add(reason, sheet.name.clone());
            }
        }
    }
    for (_, why) in session.apply_each(&ops) {
        report
            .refused
            .add(why.name(), "a Grid's frozen lines".into());
    }
}

fn looks(session: &mut Session, book: &Book, cut: &Cut, blocks: &[u64], report: &mut Report) {
    // One engine style per distinct look, made only for looks in use.
    let mut style_of: HashMap<usize, u32> = HashMap::new();
    let mut distinct: HashMap<String, usize> = HashMap::new();
    let mut adds: Vec<Op> = Vec::new();
    let mut add_of: HashMap<usize, usize> = HashMap::new();
    let mut close: HashMap<&'static str, usize> = HashMap::new();
    let mut left: HashMap<&'static str, usize> = HashMap::new();
    let mut sets: Vec<(usize, u32, u32, usize)> = Vec::new();
    // The first cell of each reason, as its example.
    let mut example: HashMap<&'static str, String> = HashMap::new();
    let s = &mut report.looks;
    for (index, sheet) in book.sheets.iter().enumerate() {
        for &(row, column, id) in &sheet.styled {
            let converted = &book.looks[id];
            let Some((block, r, c)) = cut.place(index, row, column) else {
                // An empty cell outside every block: no cell to put it on.
                s.outside += 1;
                continue;
            };
            s.styled += 1;
            for reason in &converted.dropped {
                *left.entry(reason).or_default() += 1;
            }
            for reason in &converted.close {
                *close.entry(reason).or_default() += 1;
            }
            for reason in converted.dropped.iter().chain(&converted.close) {
                example
                    .entry(reason)
                    .or_insert_with(|| crate::excel_address(&sheet.name, row, column));
            }
            if !converted.dropped.is_empty() {
                s.partly += 1;
            } else if !converted.close.is_empty() {
                s.close += 1;
            } else {
                s.exact += 1;
            }
            if converted.look.is_empty() {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(slot) = add_of.entry(id) {
                let key = format!("{:?}", converted.look);
                let at = *distinct.entry(key).or_insert_with(|| {
                    adds.push(Op::AddStyle {
                        parts: converted.look.parts.clone(),
                        format: converted.look.format.clone(),
                    });
                    adds.len() - 1
                });
                slot.insert(at);
            }
            sets.push((block, r, c, id));
        }
    }
    for (reason, n) in left {
        s.left.add_many(reason, n, example[reason].clone());
    }
    for (reason, n) in close {
        s.near.add_many(reason, n, example[reason].clone());
    }
    // Styles one by one, so one the engine refuses leaves the rest.
    let mut made: Vec<Option<u32>> = Vec::with_capacity(adds.len());
    for add in &adds {
        match session.apply(std::slice::from_ref(add)) {
            Ok(ids) => made.push(ids.first().map(|&id| id as u32)),
            Err(why) => {
                report.refused.add(why.name(), format!("style {add:?}"));
                made.push(None);
            }
        }
    }
    for (&id, &at) in &add_of {
        if let Some(style) = made[at] {
            style_of.insert(id, style);
        }
    }
    let ops: Vec<Op> = sets
        .into_iter()
        .filter_map(|(block, row, column, id)| {
            Some(Op::SetStyle {
                block: Block::Id(blocks[block]),
                row,
                column,
                style: *style_of.get(&id)?,
            })
        })
        .collect();
    for (_, why) in session.apply_each(&ops) {
        report.refused.add(why.name(), "a cell's look".into());
    }
}

/// Excel's validation kind as Grid's `allow`.
fn allow(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "none" | "" => "any",
        "whole" => "whole",
        "decimal" => "decimal",
        "list" => "list",
        "date" => "date",
        "time" => "time",
        "textLength" => "text_length",
        "custom" => "custom",
        _ => return None,
    })
}

fn operator(op: &str) -> Option<&'static str> {
    Some(match op {
        "" | "between" => "between",
        "notBetween" => "not_between",
        "equal" => "equal",
        "notEqual" => "not_equal",
        "greaterThan" => "greater",
        "lessThan" => "less",
        "greaterThanOrEqual" => "at_least",
        "lessThanOrEqual" => "at_most",
        _ => return None,
    })
}

/// A validation formula for cells of one block: a literal, or the formula
/// rewritten. Formulas with relative references are left out: Excel
/// measures them from the range's first cell, and one rule is shared by
/// every cell it covers.
fn formula(
    text: &str,
    book: &Book,
    cut: &Cut,
    grid_names: &HashMap<String, String>,
    sheet: usize,
    block: usize,
) -> Result<Value, &'static str> {
    let text = text.trim().trim_start_matches('=');
    let pieces = refs::read(text).map_err(|_| "validation formula not read")?;
    let relative = pieces.iter().any(|p| match p {
        Piece::Ref(found) => match found.area {
            Area::Cells { rows, columns } => {
                !(rows.0.fixed && rows.1.fixed && columns.0.fixed && columns.1.fixed)
            }
            Area::Columns(a, b) | Area::Rows(a, b) => !(a.fixed && b.fixed),
        },
        Piece::Text(_) => false,
    });
    if relative {
        return Err("validation formula with relative references");
    }
    match cut.rewrite(book, &pieces, sheet, block, &mut (0, 0)) {
        Rewritten::LeftOut(_) => Err("validation formula not read"),
        Rewritten::Text(t) => {
            let (t, _) = names::rename(&t, grid_names);
            let (t, _) = habits::rewrite(&t);
            Ok(Value::Formula(t))
        }
    }
}

/// A limit: a number in the rule's kind, or a formula.
#[allow(clippy::too_many_arguments)]
fn limit(
    text: &str,
    allow: &str,
    book: &Book,
    cut: &Cut,
    grid_names: &HashMap<String, String>,
    sheet: usize,
    block: usize,
) -> Result<Value, &'static str> {
    if let Ok(n) = text.trim().parse::<f64>() {
        return Ok(match allow {
            "date" if n.fract() == 0.0 => Value::Date((n - EPOCH) as i32),
            "time" if (0.0..1.0).contains(&n) => Value::Time((n * 86_400_000.0).round() as u32),
            "date" | "time" => return Err("date or time limit with a fraction"),
            _ => Value::Number(n),
        });
    }
    formula(text, book, cut, grid_names, sheet, block)
}

/// Excel's validation as Grid's validation object, for cells of one block.
fn object(
    v: &Validation,
    book: &Book,
    cut: &Cut,
    grid_names: &HashMap<String, String>,
    sheet: usize,
    block: usize,
) -> Result<Vec<(String, Value)>, &'static str> {
    let allow = allow(&v.kind).ok_or("validation of another kind")?;
    let mut out = vec![("allow".to_string(), Value::Text(allow.into()))];
    let text = |t: &str| Value::Text(t.to_string());
    match allow {
        "any" => {}
        "list" => {
            let f = v.formula1.as_deref().ok_or("list with no options")?;
            let f = f.trim();
            let options = if let Some(inner) = f.strip_prefix('"').and_then(|f| f.strip_suffix('"'))
            {
                Value::List(
                    inner
                        .split(',')
                        .map(|item| match item.trim().parse::<f64>() {
                            Ok(n) => Value::Number(n),
                            Err(_) => Value::Text(item.to_string()),
                        })
                        .collect(),
                )
            } else {
                formula(f, book, cut, grid_names, sheet, block)?
            };
            out.push(("options".into(), options));
            out.push(("dropdown".into(), Value::Boolean(!v.hide_dropdown)));
        }
        "custom" => {
            let f = v.formula1.as_deref().ok_or("custom rule with no formula")?;
            out.push((
                "custom".into(),
                formula(f, book, cut, grid_names, sheet, block)?,
            ));
        }
        _ => {
            let op = operator(&v.operator).ok_or("validation operator")?;
            out.push(("op".into(), text(op)));
            let first = v.formula1.as_deref().ok_or("rule with no limit")?;
            let first = limit(first, allow, book, cut, grid_names, sheet, block)?;
            if matches!(op, "between" | "not_between") {
                let second = v.formula2.as_deref().ok_or("rule with no limit")?;
                let second = limit(second, allow, book, cut, grid_names, sheet, block)?;
                out.push(("min".into(), first));
                out.push(("max".into(), second));
            } else {
                out.push(("value".into(), first));
            }
        }
    }
    if let Some(p) = v.prompt.as_deref().filter(|p| !p.is_empty()) {
        out.push(("input_message".into(), text(p)));
    }
    if let Some(e) = v.error.as_deref().filter(|e| !e.is_empty()) {
        out.push(("error_message".into(), text(e)));
    }
    // Excel without an error alert takes any value: Grid's info style
    // takes it too, with a note.
    let style = match v.error_style.as_str() {
        _ if !v.show_error => "info",
        "warning" => "warning",
        "information" => "info",
        _ => "stop",
    };
    out.push(("style".into(), text(style)));
    Ok(out)
}

fn overlap(a: Box2, b: Box2) -> Option<Box2> {
    let rows = (a.rows.0.max(b.rows.0), a.rows.1.min(b.rows.1));
    let columns = (a.columns.0.max(b.columns.0), a.columns.1.min(b.columns.1));
    (rows.0 <= rows.1 && columns.0 <= columns.1).then_some(Box2 { rows, columns })
}

fn validations(
    session: &mut Session,
    book: &Book,
    cut: &Cut,
    blocks: &[u64],
    grid_names: &HashMap<String, String>,
    sheet: usize,
    report: &mut Report,
) {
    let used = cut.used(sheet);
    for v in &book.sheets[sheet].parts.validations {
        // The cells it covers, by block, within the sheet's filled area.
        let mut by_block: HashMap<usize, Vec<(u32, u32)>> = HashMap::new();
        for range in &v.ranges {
            let Some(area) = overlap(*range, used) else {
                continue;
            };
            for row in area.rows.0..=area.rows.1 {
                for column in area.columns.0..=area.columns.1 {
                    if let Some((block, r, c)) = cut.place(sheet, row, column) {
                        by_block.entry(block).or_default().push((r, c));
                    }
                }
            }
        }
        for (block, cells) in by_block {
            report.looks.validated.0 += cells.len();
            if !v.show_error {
                report.looks.near.add_many(
                    "validation with no error alert (info, which notes a wrong value)",
                    cells.len(),
                    book.sheets[sheet].name.clone(),
                );
            }
            let entries = match object(v, book, cut, grid_names, sheet, block) {
                Ok(entries) => entries,
                Err(reason) => {
                    report.looks.left.add_many(
                        reason,
                        cells.len(),
                        format!("{} {:?}", book.sheets[sheet].name, v.formula1),
                    );
                    continue;
                }
            };
            let id = match session.apply(&[Op::AddValidation { object: entries }]) {
                Ok(ids) if !ids.is_empty() => ids[0] as u32,
                Ok(_) | Err(_) => {
                    report.looks.left.add_many(
                        "validation the engine refused",
                        cells.len(),
                        format!("{} {:?}", book.sheets[sheet].name, v.formula1),
                    );
                    continue;
                }
            };
            let ops: Vec<Op> = cells
                .iter()
                .map(|&(row, column)| Op::SetValidation {
                    block: Block::Id(blocks[block]),
                    row,
                    column,
                    validation: id,
                })
                .collect();
            let refused = session.apply_each(&ops).len();
            report.looks.validated.1 += cells.len() - refused;
        }
    }
}

fn comments(
    session: &mut Session,
    cut: &Cut,
    blocks: &[u64],
    sheet: usize,
    book_sheet: &crate::read::Sheet,
    saved: f64,
    report: &mut Report,
) {
    for c in &book_sheet.parts.comments {
        report.looks.comments.0 += 1;
        let Some((block, row, column)) = cut.place(sheet, c.row, c.column) else {
            report.looks.left.add(
                "comment on an empty cell outside every block",
                book_sheet.name.clone(),
            );
            continue;
        };
        // Excel starts a note with its author's name.
        let content = c
            .text
            .strip_prefix(&format!("{}:", c.author))
            .map_or(c.text.as_str(), |t| t.trim_start_matches(['\n', ' ']))
            .to_string();
        let message = vec![
            ("content".to_string(), Value::Text(content)),
            ("person".to_string(), Value::Text(c.author.clone())),
            ("timestamp".to_string(), Value::DateTime(saved)),
        ];
        match session.apply(&[Op::AddComment {
            block: Block::Id(blocks[block]),
            row,
            column,
            message,
        }]) {
            Ok(_) => report.looks.comments.1 += 1,
            Err(why) => report.refused.add(why.name(), "a comment".into()),
        }
    }
}
