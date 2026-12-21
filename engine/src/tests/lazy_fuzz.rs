//! R42: the lazy line shift (`grid_lag.rs`) against the eager rewrite it
//! replaces. The same random transactions, undos and redos run on two
//! documents, one rewriting every moved formula when lines move (the code
//! before, kept here), one letting the moved formulas wait. Everything the
//! app can see must be the same: every formula's text, every result, what
//! each changed list covers, and what undo and redo give back.

use std::collections::BTreeMap;

use crate::address::{Address, Step};
use crate::calc_shift::Shifting;
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::grid::Removed;
use crate::lines::{Axis, LineShift};
use crate::names::Named;
use crate::record::Changed;
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::transaction::{Operation, Transaction};
use crate::value::Value;

use super::recalc::Sheet;

impl Document {
    pub(crate) fn eager_shift_lines(
        &mut self,
        block: BlockId,
        axis: Axis,
        shift: LineShift,
    ) -> Result<Removed, EngineError> {
        let grid = self.grid(block)?;
        grid.check_shift(axis, shift)?;
        let split = self.shift_rules(block, axis, shift)?;
        // Lines moving move slots: the graph is filed again once they have
        // moved, and what the change affects is marked (`calc_shift.rs`).
        let shifting = self.begin_shift(block, axis, shift);
        let candidates = shifting.as_ref().map(Shifting::candidates);
        self.settle_grid(block);
        self.invalidate();
        let mut moved = Vec::new();
        let mut anchors = Vec::new();
        // R55: every formula reference into the Grid, and every formula in it.
        let formulas = self.shift_formulas(block, axis, shift, candidates)?;
        if let Some(data) = self.keys.id(DATA) {
            for (&id, item) in &self.names {
                if let Named::Reference(reference) = &item.content
                    && let Some(new) = crate::shift::shift_reference(&self.names, reference, block, data, axis, shift)?
                {
                    moved.push((id, new));
                }
            }
            // R67: comment anchors move like named references.
            for (&id, comment) in &self.comments {
                if let Some(new) =
                    crate::shift::shift_reference(&self.names, &comment.anchor, block, data, axis, shift)?
                {
                    anchors.push((id, new));
                }
            }
        }
        let mut rewritten = Vec::with_capacity(formulas.len());
        for (index, at, node) in formulas {
            let formula = self.intern(node);
            rewritten.push((index, formula.clone()));
            self.replace_formula(&at, formula)?;
        }
        // Fixed with the lazy rewrite: a formula whose reference off the grid
        // the move brings back onto it is filed again (`Document::file_again`).
        let off_grid: Vec<(u32, u32)> = self.grid(block).map_or_else(
            |_| Vec::new(),
            |grid| {
                grid.cells()
                    .filter_map(|((row, column), slot)| match &slot.input {
                        Input::Formula(formula) => {
                            let line = if axis == Axis::Rows { row } else { column };
                            (line >= shift.start() && crate::grid_lag::may_be_off_grid(formula.tree(), (row, column)))
                                .then_some((row, column))
                        }
                        _ => None,
                    })
                    .collect()
            },
        );
        let removed = self
            .block_object_mut(block)?
            .update(DATA, |slot| match &mut slot.input {
                Input::Value(Value::Grid(grid)) => Shared::make_mut(grid).shift(axis, shift, None),
                _ => Err(EngineError::InvalidReference),
            })
            .ok_or(EngineError::MissingProperty)??;
        self.journal_lines(block, axis, shift, &removed);
        for (id, new) in moved {
            self.tracked_named(id, |doc| {
                if let Some(item) = doc.names.get_mut(&id) {
                    item.content = Named::Reference(new);
                }
                Ok(())
            })?;
        }
        for (id, new) in anchors {
            self.tracked_comment(id, |doc| {
                if let Some(comment) = doc.comments.get_mut(&id) {
                    comment.anchor = new;
                }
                Ok(())
            })?;
        }
        match shifting {
            Some(shifting) => {
                self.end_shift(axis, shift, shifting, rewritten);
                self.file_again(block, axis, shift, &off_grid);
            }
            None => self.shift_calc(block, axis, shift),
        }
        self.recheck_across(axis);
        self.place_rules(split)?;
        Ok(removed)
    }

    pub(crate) fn eager_play_lines(
        &mut self,
        block: BlockId,
        axis: Axis,
        shift: LineShift,
        removed: &Removed,
        forward: bool,
        check: bool,
    ) -> Result<(), EngineError> {
        let (LineShift::Insert { at, count } | LineShift::Delete { at, count }) = shift;
        let inserting = matches!(shift, LineShift::Insert { .. }) == forward;
        let effective = if inserting {
            LineShift::Insert { at, count }
        } else {
            LineShift::Delete { at, count }
        };
        let mismatch = Err(EngineError::RecordMismatch);
        let grid = match self.grid(block) {
            Ok(grid) => grid,
            Err(_) if check => return mismatch,
            Err(error) => return Err(error),
        };
        if check {
            if inserting && grid.check_shift(axis, effective).is_err() {
                return mismatch;
            }
            if !inserting {
                // What goes must be what the record says: blank lines for an
                // undone insert, the deleted lines for a redone delete.
                let expected = if forward { removed.clone() } else { Removed::default() };
                if !crate::document::replay::same_removed(
                    &crate::document::replay::lines_content(grid, axis, at, count),
                    &expected,
                ) {
                    return mismatch;
                }
            }
        }
        // The graph moves in place (`calc_shift.rs`). Each formula's source
        // there is what the change makes of its text: the record's own
        // entries write the texts back after this one.
        self.settle_grid(block);
        let mut shifting = self.begin_shift(block, axis, effective);
        let mut rewritten = Vec::new();
        let mut again = Vec::new();
        if let Some(s) = &shifting {
            let candidates = s.candidates();
            match self.shift_formulas(block, axis, effective, Some(candidates)) {
                Ok(formulas) => {
                    for (index, at, node) in formulas {
                        let formula = self.intern(node);
                        rewritten.push((index, formula));
                        again.push(at);
                    }
                }
                // Filed again from nothing on the next recalculation.
                Err(_) => shifting = None,
            }
        }
        self.invalidate();
        self.with_grid(block, |grid| {
            grid.shift(axis, effective, None)?;
            if inserting && !forward {
                // An undone delete: what it took out goes back.
                for ((row, column), slot) in &removed.cells {
                    grid.set(*row, *column, slot.clone())?;
                }
                for &(line, style) in &removed.styles {
                    match axis {
                        Axis::Rows => grid.set_row_style(line, Some(style))?,
                        Axis::Columns => grid.set_column_style(line, Some(style))?,
                    };
                }
                for &(line, units) in &removed.sizes {
                    match axis {
                        Axis::Rows => grid.set_row_size(line, Some(units))?,
                        Axis::Columns => grid.set_column_size(line, Some(units))?,
                    };
                }
            }
            Ok(())
        })?;
        match shifting {
            Some(shifting) => {
                // A replay doesn't write those texts: each is filed again
                // from what its slot holds now, where it is now.
                let grid = self
                    .keys
                    .id(crate::document::DATA)
                    .map(|data| Address::block(block).then(Step::Key(data)));
                self.end_shift(axis, effective, shifting, rewritten);
                if let Some(grid) = &grid {
                    let mv = crate::graph::shift::Move {
                        grid,
                        axis,
                        shift: effective,
                    };
                    for at in again {
                        let at = match mv.address(&at) {
                            None => Some(at),
                            Some(to) => to,
                        };
                        if let Some(at) = at {
                            self.edited(&at);
                        }
                    }
                }
                if inserting && !forward {
                    // The cells an undone delete put back are filed.
                    if let Some(data) = self.keys.id(crate::document::DATA) {
                        let grid = Address::block(block).then(Step::Key(data));
                        for &((row, column), _) in &removed.cells {
                            self.edited(&grid.clone().then(Step::Cell(row, column)));
                        }
                    }
                }
            }
            None => self.shift_calc(block, axis, effective),
        }
        Ok(())
    }
}

use super::graph_fuzz::{COLUMNS, ROWS, formula};
use super::undo_fuzz::Random;

/// Two documents, the same so far: one lazy, one eager.
struct Pair {
    lazy: Sheet,
    eager: Sheet,
    other: BlockId,
    data: crate::address::KeyId,
}

impl Pair {
    fn new() -> Pair {
        let mut lazy = Sheet::new();
        let other = lazy.doc.add_block();
        lazy.doc.set_block_name(other, "Other").unwrap();
        lazy.doc
            .set_property(other, DATA, Slot::new(crate::grid::Grid::new().into()))
            .unwrap();
        let data = lazy.doc.keys.intern(DATA);
        let mut eager = Sheet::new();
        eager.doc = lazy.doc.clone();
        eager.doc.eager_lines = true;
        Pair {
            lazy,
            eager,
            other,
            data,
        }
    }

    fn cell(&self, block: BlockId, row: u64, column: u64) -> Address {
        Address::block(block)
            .then(Step::Key(self.data))
            .then(Step::Cell(row as u32, column as u32))
    }
}

/// Every formula's text, and every result once recalculated.
fn seen(sheet: &mut Sheet) -> BTreeMap<Address, (String, String)> {
    sheet.doc.recalc(&sheet.functions);
    let doc = &mut sheet.doc;
    let mut seen = BTreeMap::new();
    for at in doc.formula_slots() {
        let Some(formula) = doc.formula_at(&at) else { continue };
        let text = doc.formula_text(&formula, &at, &sheet.functions).unwrap_or_default();
        let result = doc.result(&at).map(|r| format!("{:?}", r.value)).unwrap_or_default();
        seen.insert(at, (text, result));
    }
    seen
}

/// What a changed list names, in a form two lists can be compared by: every
/// rectangle of one lies inside one of the other's.
fn covers(a: &Changed, b: &Changed) -> bool {
    b.cells.iter().all(|(grid, rect)| {
        a.cells.iter().any(|(g, r)| {
            g == grid
                && r.rows.0 <= rect.rows.0
                && rect.rows.1 <= r.rows.1
                && r.columns.0 <= rect.columns.0
                && rect.columns.1 <= r.columns.1
        })
    })
}

/// Whether a formula's text or result changed, as the changed list must
/// say. An error of the same kind before and after may name other cells (a
/// cycle's members, or where it came from after lines moved, R89) without
/// being listed: today's engine doesn't list it either.
fn moved_on(before: Option<&(String, String)>, now: &(String, String)) -> bool {
    let kind = |result: &str| {
        result
            .strip_prefix("Error(ErrorValue { kind: ")
            .and_then(|rest| rest.split(',').next())
            .map(String::from)
    };
    match before {
        None => true,
        Some(before) => {
            before.0 != now.0 || (before.1 != now.1 && (kind(&before.1).is_none() || kind(&before.1) != kind(&now.1)))
        }
    }
}

/// Whether the changed list names the Grid cell at `at`.
fn names(changed: &Changed, at: &Address) -> bool {
    let Some((Step::Cell(row, column), grid)) = at.path.split_last() else {
        return false;
    };
    changed
        .cells
        .iter()
        .any(|(g, rect)| g.root == at.root && g.path == grid && rect.contains(*row, *column))
}

fn same_changed(a: &Changed, b: &Changed) -> bool {
    a.blocks == b.blocks
        && a.properties == b.properties
        && a.sheets == b.sheets
        && a.comments == b.comments
        && covers(a, b)
        && covers(b, a)
}

/// Answers how many times a Grid caught every formula up.
fn run(seed: u64, steps: u64) -> usize {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut pair = Pair::new();
    let blocks = [pair.lazy.sheet, pair.other];
    let mut done: Vec<(crate::record::Record, crate::record::Record)> = Vec::new();
    let mut undone: Vec<(crate::record::Record, crate::record::Record)> = Vec::new();
    let mut lines = 0;
    let mut waited = 0;
    let mut settled = 0;
    let mut before = [0; 2];
    let mut probes = super::graph_fuzz::Random(seed | 1);
    // What the app saw after the last step, and whether the eager document
    // was ever built afresh (then its changed lists may name other cells).
    let mut last = BTreeMap::new();
    let mut pristine = true;
    for step in 0..steps {
        let mut changed: Option<Changed> = None;
        let block = blocks[usize::from(random.below(100) >= 85)];
        let (row, column) = (random.below(ROWS), random.below(COLUMNS));
        let kind = random.below(100);
        let mut operations = Vec::new();
        if kind < 20 {
            operations.push(Operation::SetValue {
                at: pair.cell(block, row, column),
                value: Value::number(random.below(9) as f64),
            });
        } else if kind < 45 {
            let text = formula(random.below(12), random.below(5) as i64 - 2, row, column, "Other");
            operations.push(Operation::SetFormula {
                at: pair.cell(block, row, column),
                text,
            });
        } else if kind < 60 {
            let (shape, offset, length) = (random.below(12), random.below(5) as i64 - 2, random.below(9) + 2);
            for k in 0..length.min(ROWS - row) {
                operations.push(Operation::SetFormula {
                    at: pair.cell(block, row + k, column),
                    text: formula(shape, offset, row + k, column, "Other"),
                });
            }
        } else if kind < 62 {
            operations.push(Operation::SetValue {
                at: pair.cell(block, row, column),
                value: Value::Empty,
            });
        } else if kind < 64 {
            // Copied up or left, a formula's references can leave the grid
            // (`#REF!`): kept as they are when the formula moves.
            let (rows, columns) = (random.below(3) as u32, random.below(2) as u32);
            operations.push(Operation::CopyCells {
                from: block,
                rows: (row as u32, (row as u32 + rows).min(ROWS as u32 - 1)),
                columns: (column as u32, (column as u32 + columns).min(COLUMNS as u32 - 1)),
                to: block,
                at: (random.below(3) as u32, random.below(2) as u32),
            });
        } else if kind < 84 {
            // Lines inserted or deleted, sometimes with an edit in the same
            // transaction, before or after.
            let axis = if random.below(100) < 65 {
                Axis::Rows
            } else {
                Axis::Columns
            };
            let at = if axis == Axis::Rows { row } else { column } as u32;
            let count = random.below(3) as u32 + 1;
            let shift = if random.below(2) == 0 {
                Operation::InsertLines { block, axis, at, count }
            } else {
                Operation::DeleteLines { block, axis, at, count }
            };
            let edit = Operation::SetFormula {
                at: pair.cell(block, random.below(ROWS), random.below(COLUMNS)),
                text: formula(random.below(12), 0, row, column, "Other"),
            };
            match random.below(4) {
                0 => operations.extend([edit, shift]),
                1 => operations.extend([shift, edit]),
                _ => operations.push(shift),
            }
            lines += 1;
        } else if kind < 93 {
            if let Some((l, e)) = done.pop() {
                let a = pair.lazy.doc.undo(&l, &pair.lazy.functions);
                let b = pair.eager.doc.undo(&e, &pair.eager.functions);
                // The eager replay can leave a moved formula out of the
                // graph (fixed by the lazy one): built afresh.
                pair.eager.doc.invalidate();
                assert_eq!(a.is_ok(), b.is_ok(), "seed {seed} step {step}: undo {a:?} {b:?}");
                if let (Ok(a), Ok(b)) = (a, b) {
                    assert!(
                        !pristine || same_changed(&a, &b),
                        "seed {seed} step {step}: undo changed\n{a:?}\n{b:?}"
                    );
                    changed = Some(a);
                    undone.push((l, e));
                }
                pristine = false;
            }
        } else if let Some((l, e)) = undone.pop() {
            let a = pair.lazy.doc.redo(&l, &pair.lazy.functions);
            let b = pair.eager.doc.redo(&e, &pair.eager.functions);
            pair.eager.doc.invalidate();
            assert_eq!(a.is_ok(), b.is_ok(), "seed {seed} step {step}: redo {a:?} {b:?}");
            if let (Ok(a), Ok(b)) = (a, b) {
                assert!(
                    !pristine || same_changed(&a, &b),
                    "seed {seed} step {step}: redo changed\n{a:?}\n{b:?}"
                );
                changed = Some(a);
                done.push((l, e));
            }
            pristine = false;
        }
        if !operations.is_empty() {
            let a = pair
                .lazy
                .doc
                .apply(Transaction::new(operations.clone()), &pair.lazy.functions);
            let b = pair
                .eager
                .doc
                .apply(Transaction::new(operations.clone()), &pair.eager.functions);
            assert_eq!(a.is_ok(), b.is_ok(), "seed {seed} step {step}: {operations:?}");
            if let (Ok(a), Ok(b)) = (a, b) {
                assert!(
                    !pristine || same_changed(&a.changed, &b.changed),
                    "seed {seed} step {step}: {operations:?}\n{:?}\n{:?}",
                    a.changed,
                    b.changed
                );
                changed = Some(a.changed);
                done.push((a.record, b.record));
                undone.clear();
                if done.len() > 30 {
                    done.remove(0);
                }
            }
        }
        for (index, block) in blocks.into_iter().enumerate() {
            let now = pair.lazy.doc.grid(block).map_or(0, |grid| grid.waiting());
            waited += usize::from(now > 0);
            settled += usize::from(now < before[index]);
            before[index] = now;
            assert!(pair.eager.doc.grid(block).is_ok_and(|grid| grid.waiting() == 0));
        }
        let world = super::graph_fuzz::World {
            sheet: pair.lazy.sheet,
            other: pair.other,
            data: pair.data,
        };
        super::graph_fuzz::check(&pair.lazy.doc, &world, &mut probes, step, seed);
        let (a, b) = (seen(&mut pair.lazy), seen(&mut pair.eager));
        // Every formula whose text or result the app sees changed is named.
        if let Some(changed) = &changed {
            for (at, now) in &a {
                if moved_on(last.get(at), now) && !names(changed, at) {
                    panic!("seed {seed} step {step}: {at:?} changed to {now:?}, not named in {changed:?}");
                }
            }
        }
        // The lazy document's results are what a full rebuild finds.
        if step % 10 == 9 {
            super::graph_fuzz::compare_results(&pair.lazy.doc, seed, step);
        }
        if a != b {
            for (at, x) in &a {
                if b.get(at) != Some(x) {
                    panic!("seed {seed} step {step}: {at:?} lazy {x:?}, eager {:?}", b.get(at));
                }
            }
            panic!("seed {seed} step {step}: the eager document has more formulas");
        }
        // Undo and redo rely on records, so the documents themselves must
        // stay the same as well: one fingerprint each.
        assert_eq!(
            super::fingerprint::fingerprint(&mut pair.lazy.doc),
            super::fingerprint::fingerprint(&mut pair.eager.doc),
            "seed {seed} step {step}"
        );
        last = a;
    }
    assert!(steps < 100 || lines > 0, "seed {seed}: no line change");
    assert!(steps < 100 || waited > 0, "seed {seed}: no shift ever waited");
    settled
}

#[test]
fn r42_lazy_line_shifts_read_as_the_eager_rewrite() {
    let total: u64 = std::env::var("LAZY_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3_000);
    let per = 300;
    let mut settled = 0;
    for seed in 0..total.div_ceil(per) {
        settled += run(seed + 1, per.min(total - seed * per));
    }
    // Some runs go past `MAX_WAITING` shifts.
    assert!(total < 3_000 || settled > 0, "no Grid ever caught up");
}

/// A formula copied up holds a reference off the grid (`#REF!`). Rows
/// inserted above it move it down, where that reference reads a cell again;
/// undone, it is exactly as it was, and the cell it reads now is filed.
#[test]
fn a_moved_ref_error_reads_again_and_undoes_exactly() {
    let mut sheet = Sheet::new();
    let (a1, b3) = (sheet.at("A1"), sheet.at("B3"));
    let setup = vec![
        Operation::SetValue {
            at: a1.clone(),
            value: Value::number(5.0),
        },
        Operation::SetFormula {
            at: b3.clone(),
            text: "=A1+1".into(),
        },
        // B3 copied to B1: `=A1` two rows up is off the grid.
        Operation::CopyCells {
            from: sheet.sheet,
            rows: (2, 2),
            columns: (1, 1),
            to: sheet.sheet,
            at: (0, 1),
        },
    ];
    sheet.doc.apply(Transaction::new(setup), &sheet.functions).unwrap();
    sheet.doc.recalc(&sheet.functions);
    let b1 = sheet.at("B1");
    let text = |sheet: &mut Sheet, at: &Address| {
        let formula = sheet.doc.formula_at(at).unwrap();
        sheet.doc.formula_text(&formula, at, &sheet.functions).unwrap()
    };
    assert_eq!(text(&mut sheet, &b1), "=#REF!+1");
    let insert = vec![Operation::InsertLines {
        block: sheet.sheet,
        axis: Axis::Rows,
        at: 0,
        count: 2,
    }];
    let done = sheet.doc.apply(Transaction::new(insert), &sheet.functions).unwrap();
    // B1 is now B3, and two rows up is A1 (empty: the 5 moved to A3).
    assert_eq!(text(&mut sheet, &b3), "=A1+1");
    let set = vec![Operation::SetValue {
        at: a1.clone(),
        value: Value::number(7.0),
    }];
    sheet.doc.apply(Transaction::new(set), &sheet.functions).unwrap();
    let result = sheet.doc.result(&b3).unwrap().value;
    assert!(crate::same::same_value(&result, &Value::number(8.0)), "{result:?}");
    sheet
        .doc
        .apply(
            Transaction::new(vec![Operation::SetValue {
                at: a1.clone(),
                value: Value::Empty,
            }]),
            &sheet.functions,
        )
        .unwrap();
    sheet.doc.undo(&done.record, &sheet.functions).unwrap();
    assert_eq!(text(&mut sheet, &b1), "=#REF!+1");
    assert_eq!(text(&mut sheet, &b3), "=A1+1");
}
