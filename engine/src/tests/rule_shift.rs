//! R152: validation rules follow
//! inserted and deleted lines, measured from each place that holds them, and
//! a rule that changes differently in different places splits.

use super::line_validations::{check, rule, set_line};
use super::wire::Page;
use crate::lines::Axis;
use crate::*;

fn insert(block: BlockId, axis: Axis, at: u32) -> Operation {
    Operation::InsertLines {
        block,
        axis,
        at,
        count: 1,
    }
}

fn delete(block: BlockId, axis: Axis, at: u32) -> Operation {
    Operation::DeleteLines {
        block,
        axis,
        at,
        count: 1,
    }
}

fn own(page: &Page, at: &Address) -> Option<ValidationId> {
    page.engine.document().peek(at).and_then(|slot| slot.validation)
}

fn set(page: &mut Page, at: &Address, validation: ValidationId) {
    page.apply(vec![Operation::SetValidation {
        at: at.clone(),
        validation: Some(validation),
    }]);
}

fn checks(page: &Page, block: BlockId, column: u32, rows: u32) -> Vec<String> {
    (0..rows)
        .map(|row| check(page, &page.cell(block, row, column)))
        .collect()
}

/// Column B holds starts, column C dues: C1 15, C2 5, C3 12, all against 10.
fn dues(page: &mut Page, name: &str) -> BlockId {
    page.grid(
        name,
        &[
            (0, 1, "10"),
            (0, 2, "15"),
            (1, 1, "10"),
            (1, 2, "5"),
            (2, 1, "10"),
            (2, 2, "12"),
        ],
    )
}

fn at_least(page: &mut Page, limit: &str) -> ValidationId {
    rule(page, &[("allow", "decimal"), ("op", "at_least"), ("value", limit)])
}

#[test]
fn r152_a_column_rule_follows_a_column_inserted_before_what_it_reads() {
    let mut page = Page::new();
    let sheet = dues(&mut page, "Sheet");
    let due = at_least(&mut page, "=$B1");
    set_line(&mut page, sheet, Axis::Columns, 2, Some(due));
    assert_eq!(checks(&page, sheet, 2, 3), ["pass", "fail", "pass"]);
    // A column before B: the starts move to C, the dues to D, and the rule
    // reads C, under the same id.
    let changes = page.apply(vec![insert(sheet, Axis::Columns, 1)]);
    assert_eq!(checks(&page, sheet, 3, 3), ["pass", "fail", "pass"]);
    let grid = page.engine.document().grid(sheet).unwrap();
    assert_eq!(grid.line_validation(0, 3), Some(due));
    assert_eq!(page.engine.document().validations().len(), 1);
    // A row inserted at the top keeps "the same row": each due still reads
    // its own start.
    let rows = page.apply(vec![insert(sheet, Axis::Rows, 0)]);
    assert_eq!(checks(&page, sheet, 3, 4), ["none", "pass", "fail", "pass"]);
    page.send(Request::Undo(rows.record));
    page.send(Request::Undo(changes.record));
    assert_eq!(checks(&page, sheet, 2, 3), ["pass", "fail", "pass"]);
}

#[test]
fn r152_a_cell_rule_reads_the_same_cells_after_inserts_and_undo_puts_it_back() {
    let mut page = Page::new();
    let sheet = dues(&mut page, "Sheet");
    // Rule formulas are written as if the checked cell were A1: `$B1`
    // is column B on the checked cell's own row.
    let due = at_least(&mut page, "=$B1");
    let c2 = page.cell(sheet, 1, 2);
    set(&mut page, &c2, due);
    assert_eq!(check(&page, &c2), "fail");
    let before = page.engine.document().validations().get(due).cloned();
    let changes = page.apply(vec![insert(sheet, Axis::Columns, 1), insert(sheet, Axis::Rows, 0)]);
    // C2 is now D3; its rule reads C3, where B2's 10 went.
    let d3 = page.cell(sheet, 2, 3);
    assert_eq!(own(&page, &d3), Some(due));
    assert_eq!(check(&page, &d3), "fail");
    let typed = page.apply(vec![Operation::SetValue {
        at: page.cell(sheet, 2, 2),
        value: Value::number(1.0),
    }]);
    assert_eq!(check(&page, &d3), "pass");
    page.send(Request::Undo(typed.record));
    page.send(Request::Undo(changes.record));
    assert_eq!(own(&page, &c2), Some(due));
    assert_eq!(check(&page, &c2), "fail");
    let after = page.engine.document().validations().get(due).cloned();
    assert_eq!(format!("{before:?}"), format!("{after:?}"));
}

#[test]
fn r152_one_rule_in_two_blocks_changes_only_where_lines_moved() {
    let mut page = Page::new();
    let sheet = dues(&mut page, "Sheet");
    let plan = dues(&mut page, "Plan");
    let due = at_least(&mut page, "=$B1");
    let (sheet_c2, plan_c2) = (page.cell(sheet, 1, 2), page.cell(plan, 1, 2));
    set(&mut page, &sheet_c2, due);
    set(&mut page, &plan_c2, due);
    let changes = page.apply(vec![insert(sheet, Axis::Columns, 1)]);
    // Sheet's cell (now D2) gets its own rule reading C2; Plan keeps the
    // old one, still reading its own B2.
    let sheet_d2 = page.cell(sheet, 1, 3);
    let split = own(&page, &sheet_d2).unwrap();
    assert_ne!(split, due);
    assert_eq!(own(&page, &plan_c2), Some(due));
    assert_eq!(check(&page, &sheet_d2), "fail");
    assert_eq!(check(&page, &plan_c2), "fail");
    let typed = page.apply(vec![Operation::SetValue {
        at: page.cell(plan, 1, 1),
        value: Value::number(1.0),
    }]);
    assert_eq!(check(&page, &plan_c2), "pass");
    assert_eq!(check(&page, &sheet_d2), "fail");
    // Undo takes the new rule out again.
    page.send(Request::Undo(typed.record));
    page.send(Request::Undo(changes.record));
    assert_eq!(own(&page, &sheet_c2), Some(due));
    assert!(page.engine.document().validations().get(split).is_none());
}

#[test]
fn r152_one_rule_in_one_block_splits_when_its_places_change_differently() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "5"), (0, 2, "10"), (0, 4, "20")]);
    // "At least the cell two to the right" (written from A1): A1 reads
    // C1, C1 reads E1.
    let rule = at_least(&mut page, "=C1");
    let (a1, c1) = (page.cell(sheet, 0, 0), page.cell(sheet, 0, 2));
    set(&mut page, &a1, rule);
    set(&mut page, &c1, rule);
    assert_eq!([check(&page, &a1), check(&page, &c1)], ["fail", "fail"]);
    // A column at B: A1 stays and now reads D1, three to the right, where
    // C1's 10 went; C1 moves to D1 and reads F1, two to the right, as
    // before. A1 gets a new rule; D1 keeps the old one.
    let changes = page.apply(vec![insert(sheet, Axis::Columns, 1)]);
    let d1 = page.cell(sheet, 0, 3);
    assert_eq!(own(&page, &d1), Some(rule));
    let split = own(&page, &a1).unwrap();
    assert_ne!(split, rule);
    assert_eq!([check(&page, &a1), check(&page, &d1)], ["fail", "fail"]);
    let typed = page.apply(vec![Operation::SetValue {
        at: d1.clone(),
        value: Value::number(1.0),
    }]);
    // A1 reads D1 (1): passes. D1 reads F1 (20): fails.
    assert_eq!([check(&page, &a1), check(&page, &d1)], ["pass", "fail"]);
    page.send(Request::Undo(typed.record));
    page.send(Request::Undo(changes.record));
    assert_eq!([own(&page, &a1), own(&page, &c1)], [Some(rule), Some(rule)]);
    assert!(page.engine.document().validations().get(split).is_none());
}

#[test]
fn r152_a_rule_reading_deleted_lines_reads_ref_and_flags_nothing() {
    let mut page = Page::new();
    let sheet = dues(&mut page, "Sheet");
    let due = at_least(&mut page, "=$B1");
    set_line(&mut page, sheet, Axis::Columns, 2, Some(due));
    assert_eq!(checks(&page, sheet, 2, 3), ["pass", "fail", "pass"]);
    let changes = page.apply(vec![delete(sheet, Axis::Columns, 1)]);
    // The dues are now in B; their limit is #REF!, which flags nothing.
    assert_eq!(checks(&page, sheet, 1, 3), ["pass", "pass", "pass"]);
    page.send(Request::Undo(changes.record));
    assert_eq!(checks(&page, sheet, 2, 3), ["pass", "fail", "pass"]);
}

#[test]
fn r152_a_rule_reading_another_block_follows_inserts_there() {
    let mut page = Page::new();
    let lists = page.grid("Lists", &[(0, 0, "red"), (1, 0, "green")]);
    let sheet = page.grid("Sheet", &[(0, 0, "green")]);
    let colour = rule(&mut page, &[("allow", "list"), ("options", "=Lists!$A$1:$A$2")]);
    let a1 = page.cell(sheet, 0, 0);
    set(&mut page, &a1, colour);
    assert_eq!(check(&page, &a1), "pass");
    // A row at the top of Lists: the options are A2:A3 now, the same id.
    page.apply(vec![insert(lists, Axis::Rows, 0)]);
    assert_eq!(own(&page, &a1), Some(colour));
    assert_eq!(check(&page, &a1), "pass");
    page.apply(vec![Operation::SetValue {
        at: page.cell(lists, 2, 0),
        value: Value::text("blue"),
    }]);
    assert_eq!(check(&page, &a1), "fail");
}

#[test]
fn r152_an_insert_that_pushes_a_rule_past_the_edge_changes_nothing() {
    let mut page = Page::new();
    let sheet = dues(&mut page, "Sheet");
    let last = crate::limits::GRID_ROWS;
    let due = at_least(&mut page, &format!("=$B${last}"));
    let c1 = page.cell(sheet, 0, 2);
    set(&mut page, &c1, due);
    let refused = match page.send(Request::Apply(Transaction::new(vec![insert(sheet, Axis::Rows, 0)]))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    };
    assert_eq!(refused, EngineError::OutOfRange);
    assert_eq!(own(&page, &c1), Some(due));
}
