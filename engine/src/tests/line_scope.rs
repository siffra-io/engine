//! R42, R135: a line insert or delete visits only the Grid's own block and
//! the blocks that read it. Every other block's graph, results and levels
//! stay exactly as they were, and none of its formulas is recalculated.

use crate::address::Root;
use crate::document::{BlockId, DATA};
use crate::grid::Grid;
use crate::grid_lag::may_be_off_grid;
use crate::lines::{Axis, LineShift};
use crate::slot::{Input, Slot};
use crate::transaction::{Operation, Transaction};

use super::recalc::Sheet;

/// `Sheet` with `rows` filled rows, a block reading it, and `others`
/// blocks that neither read it nor are read by it. `running` makes column C
/// running totals from row 1 (every one below an insert stretches); else
/// each sums the two rows above it.
fn book(rows: u32, others: u32, running: bool) -> (Sheet, BlockId, Vec<BlockId>) {
    let mut s = Sheet::new();
    let reader = s.doc.add_block();
    s.doc.set_block_name(reader, "Reader").unwrap();
    s.doc.set_property(reader, DATA, Slot::new(Grid::new().into())).unwrap();
    let mut ops = Vec::new();
    for row in 1..=rows {
        let at = |s: &mut Sheet, text: &str| s.at(text);
        ops.push(Operation::SetValue {
            at: at(&mut s, &format!("A{row}")),
            value: crate::value::Value::number(f64::from(row)),
        });
        for (column, text) in [
            ("B", format!("=A{row}*2")),
            (
                "C",
                if running {
                    format!("=TESTSUM($B$1:B{row})")
                } else {
                    format!("=TESTSUM(B{}:B{row})", row.max(2) - 1)
                },
            ),
            ("D", format!("=$A$1+A{row}")),
        ] {
            ops.push(Operation::SetFormula {
                at: at(&mut s, &format!("{column}{row}")),
                text,
            });
        }
        if row % 10 == 0 {
            ops.push(Operation::SetFormula {
                at: at(&mut s, &format!("Reader!A{}", row / 10)),
                text: format!("=Sheet!C{row}+1"),
            });
        }
    }
    let mut blocks = Vec::new();
    for k in 0..others {
        let block = s.doc.add_block();
        s.doc.set_block_name(block, &format!("Other{k}")).unwrap();
        s.doc.set_property(block, DATA, Slot::new(Grid::new().into())).unwrap();
        blocks.push(block);
        for row in 1..=20 {
            ops.push(Operation::SetValue {
                at: s.at(&format!("Other{k}!A{row}")),
                value: crate::value::Value::number(f64::from(row)),
            });
            ops.push(Operation::SetFormula {
                at: s.at(&format!("Other{k}!B{row}")),
                text: format!("=A{row}+B{}", row.max(2) - 1),
            });
        }
        ops.push(Operation::SetFormula {
            at: s.at(&format!("Other{k}!C1")),
            text: "=1/0".to_string(),
        });
    }
    s.doc.apply(Transaction::new(ops), &s.functions).unwrap();
    (s, reader, blocks)
}

/// What the engine holds for a block: its graph, its formulas' results
/// and levels.
fn held(s: &Sheet, block: BlockId) -> String {
    let calc = &s.doc.calc;
    let mut out = calc.graph.print_of(Root::Block(block));
    let mut results: Vec<String> = calc
        .results
        .iter()
        .filter(|(at, _)| at.root == Root::Block(block))
        .map(|(at, r)| {
            let id = calc.graph.id(&crate::graph::Dependent::Formula(at.clone())).unwrap();
            format!("{at:?} {r:?} level {}", calc.marks.level[id as usize])
        })
        .collect();
    results.sort();
    out.push_str(&results.join("\n"));
    out
}

#[test]
fn r42_a_line_change_leaves_every_other_block_as_it_was() {
    for (insert, axis, at, count) in [
        (true, Axis::Rows, 20, 2),
        (false, Axis::Rows, 15, 3),
        (true, Axis::Columns, 1, 1),
        (false, Axis::Columns, 0, 1),
    ] {
        let (mut s, _, others) = book(60, 5, true);
        let block = s.sheet;
        let operation = if insert {
            Operation::InsertLines { block, axis, at, count }
        } else {
            Operation::DeleteLines { block, axis, at, count }
        };
        let before: Vec<String> = others.iter().map(|&b| held(&s, b)).collect();
        let applied = s
            .doc
            .apply(Transaction::new(vec![operation.clone()]), &s.functions)
            .unwrap();
        for (k, &block) in others.iter().enumerate() {
            assert_eq!(held(&s, block), before[k], "{operation:?}: Other{k} changed");
            assert!(
                !applied.changed.blocks.contains(&block),
                "{operation:?}: Other{k} is in the changed list"
            );
        }
        // The rest is right: every result as a rebuild from nothing gives.
        let mut fresh = s.doc.clone();
        fresh.invalidate();
        fresh.recalc(&s.functions);
        let (formulas, _) = s.doc.readers_inside(None);
        for at in formulas {
            let got = s.doc.result(&at).unwrap();
            let want = fresh.result(&at).unwrap();
            assert!(!got.stale, "{operation:?}: {at:?} stale");
            assert!(
                crate::same::same_value(&got.value, &want.value),
                "{operation:?}: {at:?} is {:?}, rebuilt {:?}",
                got.value,
                want.value
            );
        }
    }
}

/// How an insert's time grows with the Grid it is in and with the number of
/// blocks around it (`cargo test --release --features bench --lib line_scope
/// -- --ignored --nocapture`). Manual: timings are not tested. Each line is
/// the median of 5, split into evaluating the formulas the change reached
/// and everything else (the graph, the rewrite, the writes, the order).
#[cfg(feature = "bench")]
#[test]
#[ignore]
fn r42_insert_time_by_grid_size_and_other_blocks() {
    println!(
        "| formulas in the Grid | other blocks | insert: total | of it not evaluating | recalculated | delete: total | of it not evaluating |"
    );
    println!("|---|---|---|---|---|---|---|");
    for rows in [1_000u32, 3_333, 10_000, 33_333] {
        for others in [0u32, 100, 1_000] {
            let (mut s, _, _) = book(rows, others, false);
            let timed = |s: &mut Sheet, operation: Operation| {
                let (evaluating, counted) = (s.doc.calc.evaluating, s.doc.calc.counted);
                let started = std::time::Instant::now();
                s.doc.apply(Transaction::new(vec![operation]), &s.functions).unwrap();
                let total = started.elapsed().as_secs_f64() * 1e3;
                let eval = (s.doc.calc.evaluating - evaluating) / 1e3;
                (total, total - eval, s.doc.calc.counted - counted)
            };
            let (mut inserts, mut deletes) = (Vec::new(), Vec::new());
            for _ in 0..5 {
                let block = s.sheet;
                inserts.push(timed(
                    &mut s,
                    Operation::InsertLines {
                        block,
                        axis: Axis::Rows,
                        at: rows / 2,
                        count: 1,
                    },
                ));
                deletes.push(timed(
                    &mut s,
                    Operation::DeleteLines {
                        block,
                        axis: Axis::Rows,
                        at: rows / 2,
                        count: 1,
                    },
                ));
            }
            inserts.sort_by(|a, b| a.0.total_cmp(&b.0));
            deletes.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (i, d) = (inserts[2], deletes[2]);
            println!(
                "| {} | {others} | {:.1} ms | {:.1} ms | {} | {:.1} ms | {:.1} ms |",
                rows * 3,
                i.0,
                i.1,
                i.2,
                d.0,
                d.1
            );
        }
    }
}

/// A delete that cuts what a formula reads works that formula out again, and
/// its readers only when its value changes: here the deleted column held
/// zeros, so no sum changes and nothing below the sums is worked out.
#[test]
fn r42_a_delete_works_out_the_formulas_it_cuts_and_no_reader_of_an_unchanged_one() {
    let mut s = Sheet::new();
    for row in 1..=10 {
        s.put(&format!("A{row}"), "0");
        s.put(&format!("B{row}"), &row.to_string());
        s.put(&format!("C{row}"), &format!("=TESTSUM(A{row}:B{row})"));
        s.put(&format!("D{row}"), &format!("=C{row}*2"));
        s.put(&format!("E{row}"), &format!("=TESTSUM(D$1:D{row})"));
    }
    s.recalc();
    let first = LineShift::Delete { at: 0, count: 1 };
    s.doc.shift_lines(s.sheet, Axis::Columns, first).unwrap();
    let sums: Vec<String> = (1..=10).map(|row| format!("Sheet!B{row}")).collect();
    assert_eq!(s.recalculated(), sums);
}

/// A formula that hasn't had its shifts yet is asked where it reads now, not
/// where its stored tree says: a column inserted, the formulas brought up to
/// date, and the column deleted again leave trees whose offsets are one
/// too far left. The next insert works out nothing.
#[test]
fn r42_a_formula_that_lags_is_not_taken_for_one_off_the_grid() {
    let mut s = Sheet::new();
    for row in 1..=10 {
        s.put(&format!("A{row}"), &row.to_string());
        s.put(&format!("B{row}"), &format!("=TESTSUM(A$1:A{row})"));
    }
    s.recalc();
    let insert = LineShift::Insert { at: 1, count: 1 };
    let delete = LineShift::Delete { at: 1, count: 1 };
    s.doc.shift_lines(s.sheet, Axis::Columns, insert).unwrap();
    s.doc.settle_busy(true);
    s.doc.shift_lines(s.sheet, Axis::Columns, delete).unwrap();
    s.recalc();
    s.doc.shift_lines(s.sheet, Axis::Columns, insert).unwrap();
    assert_eq!(s.recalculated(), Vec::<String>::new());
}

/// A tree that lags never says a formula is on the grid when it is off it
/// now, so `kept_for_undo` asks only a yes again. Formulas copied towards the
/// top left corner hold references off the grid, wholly or by one end, on
/// either axis; random line changes then move them, and what the stored
/// trees say is compared with the formulas as they read now.
#[test]
fn r42_a_formula_off_the_grid_is_never_missed_while_it_lags() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |below: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % u64::from(below)) as u32
    };
    let (mut off, mut back) = (0, 0);
    for _ in 0..60 {
        let mut s = Sheet::new();
        for (cell, text) in [
            ("E5", "=C3"),
            ("F5", "=TESTSUM(C3:G7)"),
            ("G5", "=TESTSUM($A2:E$9)"),
            ("E6", "=C6+F3"),
            ("F6", "=TESTSUM(E:E)+B$2"),
            ("G6", "=TESTSUM(4:6)+$B4"),
        ] {
            s.put(cell, text);
        }
        let copy = Operation::CopyCells {
            from: s.sheet,
            rows: (4, 5),
            columns: (4, 6),
            to: s.sheet,
            at: (random(4), random(4)),
        };
        s.doc.apply(Transaction::new(vec![copy]), &s.functions).unwrap();
        s.recalc();
        for _ in 0..12 {
            let axis = if random(2) == 0 { Axis::Rows } else { Axis::Columns };
            let (at, count) = (random(7), 1 + random(2));
            let shift = if random(5) < 3 {
                LineShift::Insert { at, count }
            } else {
                LineShift::Delete { at, count }
            };
            s.doc.shift_lines(s.sheet, axis, shift).unwrap();
            let grid = s.doc.grid(s.sheet).unwrap();
            for ((row, column), slot) in grid.cells() {
                let Input::Formula(formula) = &slot.input else { continue };
                let Some(now) = grid.caught_up(row, column, formula) else {
                    continue;
                };
                let stored = may_be_off_grid(formula.tree(), (row, column));
                let current = may_be_off_grid(now.tree(), (row, column));
                assert!(
                    stored || !current,
                    "{:?} at {row}, {column} is off the grid",
                    now.tree()
                );
                off += u32::from(current);
                back += u32::from(stored && !current);
            }
        }
    }
    assert!(
        off > 500 && back > 50,
        "{off} off the grid, {back} only by their stored tree"
    );
}
