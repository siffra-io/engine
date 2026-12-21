//! A line delete that takes a spill away wakes the
//! readers of its cells (R80, R84), a refused transaction leaves
//! everything as it was (R100), and a cycle that changes members is in the
//! changed list (R107).

use super::fingerprint::fingerprint;
use super::recalc::Sheet;
use crate::*;

/// Every result is what a recalculation from nothing gives.
fn same_as_fresh(s: &mut Sheet) {
    let mut fresh = s.doc.clone();
    fresh.invalidate();
    fresh.recalc(&s.functions);
    assert_eq!(fingerprint(&mut s.doc), fingerprint(&mut fresh));
}

fn lines(s: &mut Sheet, axis: Axis, at: u32, delete: bool) -> Applied {
    let block = s.sheet;
    let operation = if delete {
        Operation::DeleteLines {
            block,
            axis,
            at,
            count: 1,
        }
    } else {
        Operation::InsertLines {
            block,
            axis,
            at,
            count: 1,
        }
    };
    s.doc.apply(Transaction::new(vec![operation]), &s.functions).unwrap()
}

#[test]
fn r84_deleting_a_spilling_formulas_row_wakes_the_readers_of_its_cells() {
    let mut s = Sheet::new();
    s.put("A1", "=TESTSPILL(TESTSEQ(2))");
    s.put("A4", "=TESTSUM($A$2:C3)*2");
    s.recalc();
    assert_eq!(s.number("A4"), 4.0);
    // The spill went with row 1; A2 now lies in A1:C2, which A3 reads.
    lines(&mut s, Axis::Rows, 0, true);
    assert_eq!(s.number("A3"), 0.0);
    same_as_fresh(&mut s);
}

#[test]
fn r84_deleting_a_spilling_formulas_column_wakes_the_readers_of_its_cells() {
    let mut s = Sheet::new();
    s.put("A1", "=TESTSPILL({1,2,3})");
    s.put("E1", "=TESTSUM(B1:C1)");
    s.recalc();
    assert_eq!(s.number("E1"), 5.0);
    lines(&mut s, Axis::Columns, 0, true);
    assert_eq!(s.number("D1"), 0.0);
    same_as_fresh(&mut s);
}

#[test]
fn a_spill_held_back_by_one_that_was_deleted_is_placed() {
    let mut s = Sheet::new();
    s.put("B1", "=TESTSPILL({1;2;3})");
    s.put("A2", "=TESTSPILL({7,8})");
    s.recalc();
    // A2's spill over B2 gives way to B1's, the earlier one.
    assert_eq!(s.error("A2").kind, ErrorKind::Spill);
    // Deleting row 1 takes B1's spill away: A2, now A1, spills.
    lines(&mut s, Axis::Rows, 0, true);
    assert!(matches!(s.value("A1"), Value::Array(_)), "{:?}", s.value("A1"));
    same_as_fresh(&mut s);
}

#[test]
fn r84_inserting_lines_that_push_a_spill_past_the_edge_recalculates_it() {
    let mut s = Sheet::new();
    let last = crate::limits::GRID_ROWS;
    s.put(&format!("A{}", last - 1), "=TESTSPILL(TESTSEQ(2))");
    s.put("C1", "=TESTSUM(A:A)");
    s.recalc();
    assert_eq!(s.number("C1"), 3.0);
    // The formula moves to the last row: its spill no longer fits.
    lines(&mut s, Axis::Rows, 0, false);
    assert_eq!(s.error(&format!("A{last}")).kind, ErrorKind::Spill);
    same_as_fresh(&mut s);
}

#[test]
fn r100_a_refused_transaction_leaves_everything_as_it_was() {
    let mut s = Sheet::new();
    s.put("A1", "=TESTSPILL(TESTSEQ(2))");
    s.put("A4", "=TESTSUM($A$2:C3)*2");
    s.put("B9", "=A4+1");
    s.recalc();
    let before = fingerprint(&mut s.doc);
    let counters = s.doc.counters();
    let block = s.sheet;
    // Writes first, then fails: a block that isn't there.
    let refused = s.doc.apply(
        Transaction::new(vec![
            Operation::DeleteLines {
                block,
                axis: Axis::Rows,
                at: 0,
                count: 1,
            },
            Operation::AddBlock,
            Operation::RenameBlock {
                block,
                name: "Other".into(),
            },
            Operation::RemoveBlock { block: BlockId(77) },
        ]),
        &s.functions,
    );
    assert_eq!(refused.map(|_| ()).unwrap_err(), EngineError::MissingBlock);
    assert_eq!(fingerprint(&mut s.doc), before);
    assert_eq!(s.doc.counters(), counters);
    same_as_fresh(&mut s);
}

#[test]
fn a_cycle_whose_members_change_is_in_the_changed_list() {
    let mut s = Sheet::new();
    s.put("A1", "=B1");
    s.put("B1", "=A1");
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Cycle);
    let before = s.error("A1").addresses;
    // B1 now reads C1, which reads A1: A1's error is still #CYCLE!, but it
    // names three cells.
    let (b1, c1) = (s.at("B1"), s.at("C1"));
    let applied = s
        .doc
        .apply(
            Transaction::new(vec![
                Operation::SetFormula {
                    at: c1,
                    text: "=A1".into(),
                },
                Operation::SetFormula {
                    at: b1,
                    text: "=C1".into(),
                },
            ]),
            &s.functions,
        )
        .unwrap();
    let after = s.error("A1");
    assert_eq!(after.kind, ErrorKind::Cycle);
    assert_ne!(after.addresses, before);
    let a1 = applied
        .changed
        .cells
        .iter()
        .any(|(_, rect)| rect.rows.0 == 0 && rect.columns.0 == 0);
    assert!(a1, "A1 is in the changed list: {:?}", applied.changed.cells);
}

#[test]
fn r84_inserting_rows_inside_a_spill_wakes_readers_that_move_off_its_cells() {
    // Seed 47585: the spill stays where its formula is, but a range below
    // the insert moves away from its cells, and back again on undo.
    let mut s = Sheet::new();
    s.put("B1", "=TESTSPILL(TESTSEQ(2))");
    s.put("D5", "=TESTSUM($A$2:C3)*2");
    s.recalc();
    assert_eq!(s.number("D5"), 4.0);
    let applied = lines(&mut s, Axis::Rows, 1, false);
    assert_eq!(s.number("D6"), 0.0);
    same_as_fresh(&mut s);
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(s.number("D5"), 4.0);
    same_as_fresh(&mut s);
}
