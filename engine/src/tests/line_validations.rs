//! R146: one
//! validation on a whole Grid row or column, or a Table field, stored once.
//! A cell is checked against its own validation, else its row's, else its
//! column's or field's. Empty Table cells are checked by a field's
//! validation; an empty Grid cell fails a line's validation that is
//! `required` and is left alone by one that isn't (R230). A validation
//! whose fields don't fit flags nothing. Every case goes through the byte API.

use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::lines::Axis;
use crate::wire::codes::{flag, lane};
use crate::wire::window::Window;
use crate::*;

/// A validation object from fields: words, numbers, TRUE, or formula text.
pub(super) fn rule(page: &mut Page, fields: &[(&str, &str)]) -> ValidationId {
    let mut object = Object::new();
    for (key, input) in fields {
        let slot = match *input {
            "TRUE" => Slot::new(Value::boolean(true)),
            input if input.starts_with('=') => formula_text(input),
            input => match input.parse::<f64>() {
                Ok(n) => Slot::new(Value::number(n)),
                Err(_) => Slot::new(Value::text(input)),
            },
        };
        object.set(key, slot).unwrap();
    }
    match page.apply(vec![Operation::AddValidation { object }]).made[..] {
        [Made::Validation(id)] => id,
        ref made => panic!("made {made:?}"),
    }
}

/// "pass", "fail", "none" (nothing is checked), or the engine error.
pub(super) fn check(page: &Page, at: &Address) -> String {
    match page.engine.document().check(at) {
        Ok(Some(checked)) => match checked.passes {
            Some(true) => "pass".into(),
            Some(false) => "fail".into(),
            None => "unchecked".into(),
        },
        Ok(None) => "none".into(),
        Err(error) => format!("{error:?}"),
    }
}

fn data(page: &Page, block: BlockId) -> Address {
    let data = page.engine.document().keys().id("data").unwrap();
    Address::block(block).then(Step::Key(data))
}

pub(super) fn set_line(
    page: &mut Page,
    block: BlockId,
    axis: Axis,
    line: u32,
    validation: Option<ValidationId>,
) -> Changes {
    let at = data(page, block);
    page.apply(vec![Operation::SetLineValidation {
        at,
        axis,
        line,
        validation,
    }])
}

fn refused(page: &mut Page, operation: Operation) -> EngineError {
    match page.send(Request::Apply(Transaction::new(vec![operation]))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn window(page: &mut Page, block: BlockId, rows: (u32, u32), columns: (u32, u32)) -> Window {
    match page.ask(Asked::Window(crate::wire::request::WindowAsk {
        block,
        rows,
        columns,
        lanes: lane::ALL,
    })) {
        Ok(Answer::Window(window)) => window,
        other => panic!("window: {other:?}"),
    }
}

/// The proposal's example: column B holds Start dates as numbers, column C
/// Due, with the rule "at least `=$B1`" on column C.
fn due_dates() -> (Page, BlockId, ValidationId) {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 1, "10"),
            (0, 2, "15"),
            (1, 1, "10"),
            (1, 2, "5"),
            (2, 1, "10"),
            (2, 2, "soon"),
            (3, 1, "10"),
            (3, 2, "1"),
            (4, 1, "10"),
        ],
    );
    let due = rule(
        &mut page,
        &[("allow", "decimal"), ("op", "at_least"), ("value", "=$B1")],
    );
    set_line(&mut page, sheet, Axis::Columns, 2, Some(due));
    (page, sheet, due)
}

#[test]
fn r146_a_column_rule_checks_every_filled_cell_against_its_own_row() {
    let (mut page, sheet, _) = due_dates();
    let any = rule(&mut page, &[("allow", "any")]);
    let c4 = page.cell(sheet, 3, 2);
    page.apply(vec![Operation::SetValidation {
        at: c4.clone(),
        validation: Some(any),
    }]);
    let shown: Vec<String> = (0..5).map(|row| check(&page, &page.cell(sheet, row, 2))).collect();
    // C1 15 ≥ 10; C2 5 < 10; C3 "soon" isn't a number; C4 has its own
    // rule ("any"); C5 is empty: not checked.
    assert_eq!(shown, ["pass", "fail", "fail", "pass", "none"]);
    // The cell next to it isn't under the rule.
    assert_eq!(check(&page, &page.cell(sheet, 1, 1)), "none");
    // A value typed into C5 later is checked; the limit follows B5.
    let c5 = page.cell(sheet, 4, 2);
    page.apply(vec![Operation::SetValue {
        at: c5.clone(),
        value: Value::number(3.0),
    }]);
    assert_eq!(check(&page, &c5), "fail");
    let b5 = page.cell(sheet, 4, 1);
    page.apply(vec![Operation::SetValue {
        at: b5,
        value: Value::number(2.0),
    }]);
    assert_eq!(check(&page, &c5), "pass");
    // A row far down is covered too.
    let far = page.cell(sheet, 899, 2);
    page.apply(vec![Operation::SetValue {
        at: far.clone(),
        value: Value::text("late"),
    }]);
    assert_eq!(check(&page, &far), "fail");
}

#[test]
fn r146_the_cells_own_rule_wins_then_the_rows_then_the_columns() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "50"), (1, 0, "50"), (2, 0, "50")]);
    let small = rule(&mut page, &[("allow", "whole"), ("op", "less"), ("value", "10")]);
    let big = rule(&mut page, &[("allow", "whole"), ("op", "greater"), ("value", "10")]);
    set_line(&mut page, sheet, Axis::Columns, 0, Some(small));
    set_line(&mut page, sheet, Axis::Rows, 1, Some(big));
    let a3 = page.cell(sheet, 2, 0);
    page.apply(vec![Operation::SetValidation {
        at: a3.clone(),
        validation: Some(big),
    }]);
    // A1: column's (fails). A2: row's wins over the column's (passes). A3:
    // its own (passes).
    let shown: Vec<String> = (0..3).map(|row| check(&page, &page.cell(sheet, row, 0))).collect();
    assert_eq!(shown, ["fail", "pass", "pass"]);
    // Clearing the cell's own rule brings the column's back.
    page.apply(vec![Operation::SetValidation {
        at: a3.clone(),
        validation: None,
    }]);
    assert_eq!(check(&page, &a3), "fail");
    // Clearing the column's: A1 and A3 are no longer checked.
    set_line(&mut page, sheet, Axis::Columns, 0, None);
    let shown: Vec<String> = (0..3).map(|row| check(&page, &page.cell(sheet, row, 0))).collect();
    assert_eq!(shown, ["none", "pass", "none"]);
}

#[test]
fn r146_the_window_shows_a_lines_rule_on_empty_cells_and_flags_only_filled_ones() {
    let (mut page, sheet, due) = due_dates();
    let window = window(&mut page, sheet, (0, 5), (2, 2));
    // Every row of column C is listed, the empty C5 and C6 too.
    assert_eq!(window.positions, [0, 1, 2, 3, 4, 5]);
    assert_eq!(window.validations.unwrap(), [due.0; 6]);
    let fails: Vec<bool> = window
        .flags
        .unwrap()
        .iter()
        .map(|bits| bits & flag::FAILS_VALIDATION != 0)
        .collect();
    assert_eq!(fails, [false, true, true, true, false, false]);
}

/// A page with "x" in A1 and a rule that only says Required.
fn required_sheet() -> (Page, BlockId, ValidationId) {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "x")]);
    let required = rule(&mut page, &[("allow", "any"), ("required", "TRUE")]);
    (page, sheet, required)
}

#[test]
fn r230_a_required_column_flags_its_empty_grid_cells() {
    let (mut page, sheet, required) = required_sheet();
    set_line(&mut page, sheet, Axis::Columns, 0, Some(required));
    assert_eq!(check(&page, &page.cell(sheet, 0, 0)), "pass");
    // A2 was never written; a cell far down the column is flagged too.
    assert_eq!(check(&page, &page.cell(sheet, 1, 0)), "fail");
    assert_eq!(check(&page, &page.cell(sheet, 90_000, 0)), "fail");
    // The column beside it holds no rule.
    assert_eq!(check(&page, &page.cell(sheet, 1, 1)), "none");
    // A formula that answers Empty holds something: it is checked, and fails.
    let a3 = page.cell(sheet, 2, 0);
    page.apply(vec![Operation::SetFormula {
        at: a3.clone(),
        text: "=Z99".into(),
    }]);
    assert_eq!(check(&page, &a3), "fail");
    // The window flags the empty cells as it flags any other failure.
    let window = window(&mut page, sheet, (0, 3), (0, 0));
    let fails: Vec<bool> = window
        .flags
        .unwrap()
        .iter()
        .map(|bits| bits & flag::FAILS_VALIDATION != 0)
        .collect();
    assert_eq!(fails, [false, true, true, true]);
    // Without the column's rule nothing is checked there.
    set_line(&mut page, sheet, Axis::Columns, 0, None);
    assert_eq!(check(&page, &page.cell(sheet, 1, 0)), "none");
}

#[test]
fn r230_a_required_row_flags_its_empty_grid_cells() {
    let (mut page, sheet, required) = required_sheet();
    set_line(&mut page, sheet, Axis::Rows, 4, Some(required));
    assert_eq!(check(&page, &page.cell(sheet, 4, 7)), "fail");
    assert_eq!(check(&page, &page.cell(sheet, 5, 7)), "none");
}

#[test]
fn r230_a_line_that_allows_blanks_leaves_empty_grid_cells_alone() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "5")]);
    let whole = rule(&mut page, &[("allow", "whole")]);
    set_line(&mut page, sheet, Axis::Columns, 0, Some(whole));
    assert_eq!(check(&page, &page.cell(sheet, 0, 0)), "pass");
    assert_eq!(check(&page, &page.cell(sheet, 1, 0)), "none");
    // A `required` that isn't TRUE or FALSE is a misfit: it flags nothing.
    let odd = rule(&mut page, &[("allow", "any"), ("required", "yes")]);
    set_line(&mut page, sheet, Axis::Columns, 0, Some(odd));
    assert_eq!(check(&page, &page.cell(sheet, 1, 0)), "none");
}

#[test]
fn r230_emptying_a_cell_of_a_required_column_flags_it_and_filling_it_clears_it() {
    let (mut page, sheet, required) = required_sheet();
    set_line(&mut page, sheet, Axis::Columns, 0, Some(required));
    let a1 = page.cell(sheet, 0, 0);
    page.apply(vec![Operation::SetValue {
        at: a1.clone(),
        value: Value::Empty,
    }]);
    assert_eq!(check(&page, &a1), "fail");
    page.apply(vec![Operation::SetValue {
        at: a1.clone(),
        value: Value::text("y"),
    }]);
    assert_eq!(check(&page, &a1), "pass");
}

#[test]
fn r230_the_cells_own_rule_then_the_rows_come_before_a_required_column() {
    let (mut page, sheet, required) = required_sheet();
    let whole = rule(&mut page, &[("allow", "whole")]);
    set_line(&mut page, sheet, Axis::Columns, 0, Some(required));
    // A2's own rule allows blanks: it wins, and the empty cell passes.
    let a2 = page.cell(sheet, 1, 0);
    page.apply(vec![Operation::SetValidation {
        at: a2.clone(),
        validation: Some(whole),
    }]);
    assert_eq!(check(&page, &a2), "pass");
    // Row 3's rule allows blanks: it comes before the column's (R146).
    set_line(&mut page, sheet, Axis::Rows, 2, Some(whole));
    assert_eq!(check(&page, &page.cell(sheet, 2, 0)), "none");
    // A cell's own required rule flags it when empty, with no line at all.
    let c9 = page.cell(sheet, 8, 2);
    page.apply(vec![Operation::SetValidation {
        at: c9.clone(),
        validation: Some(required),
    }]);
    assert_eq!(check(&page, &c9), "fail");
}

/// Tasks (Task, Hours) with three rows, the third with no Hours.
fn tasks() -> (Page, BlockId, Address) {
    let mut page = Page::new();
    let mut table = Table::new(&["Task", "Hours"]).unwrap();
    for (task, hours) in [
        ("Plan", Value::number(4.0)),
        ("Build", Value::number(-2.0)),
        ("Ship", Value::Empty),
    ] {
        table
            .push_row(vec![Slot::new(Value::text(task)), Slot::new(hours)])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Tasks".into(),
        },
    ]);
    let [Made::Block(id), ..] = made.made[..] else { panic!() };
    let at = Address::block(id).then(Step::Key(data));
    (page, id, at)
}

fn field_cell(page: &Page, table: &Address, field: u32, row: u32) -> Address {
    let _ = page;
    table.clone().then(Step::Field(FieldId(field), row))
}

use super::PushRow;
use crate::table::FieldId;

#[test]
fn r146_a_field_rule_checks_every_row_and_rows_added_later() {
    let (mut page, tasks, table) = tasks();
    let hours = rule(
        &mut page,
        &[
            ("allow", "decimal"),
            ("op", "at_least"),
            ("value", "0"),
            ("required", "TRUE"),
        ],
    );
    set_line(&mut page, tasks, Axis::Columns, 1, Some(hours));
    let shown: Vec<String> = (0..3)
        .map(|row| check(&page, &field_cell(&page, &table, 1, row)))
        .collect();
    // 4 passes, -2 fails, and the empty Hours of "Ship" fails: it's required.
    assert_eq!(shown, ["pass", "fail", "fail"]);
    assert_eq!(check(&page, &field_cell(&page, &table, 0, 0)), "none");
    // A row added later is checked too.
    page.apply(vec![Operation::InsertRows {
        table: table.clone(),
        at: 0,
        rows: vec![vec![Slot::new(Value::text("Test")), Slot::new(Value::number(-1.0))]],
    }]);
    let shown: Vec<String> = (0..4)
        .map(|row| check(&page, &field_cell(&page, &table, 1, row)))
        .collect();
    assert_eq!(shown, ["fail", "pass", "fail", "fail"]);
    // The rule is kept by the field: moving it keeps the rule.
    page.apply(vec![Operation::MoveField {
        table: table.clone(),
        field: FieldId(1),
        to: 0,
    }]);
    assert_eq!(check(&page, &field_cell(&page, &table, 1, 1)), "pass");
    let window = window(&mut page, tasks, (0, 0), (0, 1));
    assert_eq!(window.validations.unwrap(), [hours.0, 0]);
    // Deleting the field takes its rule.
    page.apply(vec![Operation::InsertField {
        table: table.clone(),
        at: 2,
        name: "Notes".into(),
    }]);
    page.apply(vec![Operation::DeleteFields {
        table: table.clone(),
        fields: vec![FieldId(1)],
    }]);
    match page.engine.document().peek(&table).as_ref().and_then(Slot::value) {
        Some(Value::Table(table)) => assert_eq!(table.field_validations().count(), 0),
        other => panic!("{other:?}"),
    }
}

#[test]
fn r146_undo_and_redo_put_a_lines_rule_back() {
    let (mut page, sheet, due) = due_dates();
    let before = fingerprint(page.engine.document_mut());
    let c2 = page.cell(sheet, 1, 2);
    let changes = set_line(&mut page, sheet, Axis::Columns, 2, None);
    assert_eq!(check(&page, &c2), "none");
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert_eq!(check(&page, &c2), "fail");
    assert!(matches!(
        page.send(Request::Redo(changes.record.clone())),
        Reply::Redo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
    assert_eq!(check(&page, &c2), "none");
    // The same on a Table's field.
    let (mut page, tasks, table) = self::tasks();
    let positive = rule(&mut page, &[("allow", "decimal"), ("op", "greater"), ("value", "0")]);
    let before = fingerprint(page.engine.document_mut());
    let changes = set_line(&mut page, tasks, Axis::Columns, 1, Some(positive));
    let hours = field_cell(&page, &table, 1, 1);
    assert_eq!(check(&page, &hours), "fail");
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert_eq!(check(&page, &hours), "none");
    let _ = due;
}

#[test]
fn r146_a_lines_rule_moves_with_inserted_and_deleted_lines() {
    let (mut page, sheet, due) = due_dates();
    // A column before C: the rule moves from C to D with the cells. (The
    // rule's own formula reads `$B1` still, as B didn't move.)
    page.apply(vec![Operation::InsertLines {
        block: sheet,
        axis: Axis::Columns,
        at: 2,
        count: 1,
    }]);
    let d2 = page.cell(sheet, 1, 3);
    assert_eq!(check(&page, &d2), "fail");
    assert_eq!(check(&page, &page.cell(sheet, 1, 2)), "none");
    // A row inserted inside the column is covered.
    page.apply(vec![Operation::InsertLines {
        block: sheet,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    }]);
    let d1 = page.cell(sheet, 0, 3);
    page.apply(vec![Operation::SetValue {
        at: d1.clone(),
        value: Value::text("new"),
    }]);
    assert_eq!(check(&page, &d1), "fail");
    // Deleting the column takes the rule; undo puts it back.
    let before = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![Operation::DeleteLines {
        block: sheet,
        axis: Axis::Columns,
        at: 3,
        count: 1,
    }]);
    let grid = |page: &Page| match page
        .engine
        .document()
        .peek(&data(page, sheet))
        .and_then(|s| s.value().cloned())
    {
        Some(Value::Grid(grid)) => grid.column_validations().collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(grid(&page), []);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert_eq!(grid(&page), [(3, due)]);
    assert_eq!(check(&page, &d1), "fail");
}

#[test]
fn r146_what_set_line_validation_refuses() {
    let (mut page, sheet, due) = due_dates();
    let (_, _, table) = tasks();
    let _ = table;
    let at = data(&page, sheet);
    let off_edge = Operation::SetLineValidation {
        at: at.clone(),
        axis: Axis::Columns,
        line: crate::limits::GRID_COLUMNS,
        validation: Some(due),
    };
    assert_eq!(refused(&mut page, off_edge), EngineError::OutOfRange);
    let unknown = Operation::SetLineValidation {
        at: at.clone(),
        axis: Axis::Columns,
        line: 0,
        validation: Some(ValidationId(99)),
    };
    assert_eq!(refused(&mut page, unknown), EngineError::MissingValidation);
    // A Table's rows, and a List, have no line rules.
    let (mut page, tasks, _) = self::tasks();
    let any = rule(&mut page, &[("allow", "any")]);
    let at = data(&page, tasks);
    let row = Operation::SetLineValidation {
        at: at.clone(),
        axis: Axis::Rows,
        line: 0,
        validation: Some(any),
    };
    assert_eq!(refused(&mut page, row), EngineError::InvalidReference);
    let past = Operation::SetLineValidation {
        at,
        axis: Axis::Columns,
        line: 2,
        validation: Some(any),
    };
    assert_eq!(refused(&mut page, past), EngineError::OutOfRange);
    let list = crate::list::List::from_slots([Slot::new(Value::number(1.0))]).unwrap();
    let new = BlockId::made_by(0);
    let key = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(key)),
            slot: Slot::new(list.into()),
        },
    ]);
    let [Made::Block(id), ..] = made.made[..] else { panic!() };
    let on_list = Operation::SetLineValidation {
        at: data(&page, id),
        axis: Axis::Columns,
        line: 0,
        validation: Some(any),
    };
    assert_eq!(refused(&mut page, on_list), EngineError::InvalidReference);
}

#[test]
fn r146_a_rule_that_a_line_uses_cant_be_undone_out_of_order() {
    // Undoing the rule's add while a column still points at it would leave
    // a dangling id (R104).
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "1")]);
    let mut object = Object::new();
    object.set("allow", Slot::new(Value::text("any"))).unwrap();
    let added = page.apply(vec![Operation::AddValidation { object }]);
    let [Made::Validation(id)] = added.made[..] else {
        panic!()
    };
    set_line(&mut page, sheet, Axis::Columns, 0, Some(id));
    assert!(matches!(
        page.send(Request::Undo(added.record.clone())),
        Reply::Undo(Err(EngineError::RecordMismatch))
    ));
}

#[test]
fn r146_a_rule_that_doesnt_fit_flags_nothing() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "50")]);
    for fields in [
        vec![("allow", "whole"), ("op", "between"), ("min", "1")],
        vec![("allow", "sometimes")],
        vec![("allow", "whole"), ("op", "less"), ("value", "=1/0")],
    ] {
        let id = rule(&mut page, &fields);
        set_line(&mut page, sheet, Axis::Rows, 0, Some(id));
        assert_eq!(check(&page, &page.cell(sheet, 0, 0)), "pass", "{fields:?}");
    }
}
