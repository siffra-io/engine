//! R153: `[@Start]` is the Start cell on the formula's own
//! row of its Table, or on the row of the cell a rule checks.

use super::PushRow;
use super::line_validations::{check, rule};
use super::wire::Page;
use crate::table::FieldId;
use crate::*;

const START: FieldId = FieldId(1);
const END: FieldId = FieldId(2);
const HOURS: FieldId = FieldId(3);

/// Tasks: Task, Start, End, Hours, with Hours `=[@End]-[@Start]` on each row.
fn tasks(page: &mut Page) -> (BlockId, Address) {
    let mut table = Table::new(&["Task", "Start", "End", "Hours"]).unwrap();
    for (task, start, end) in [("Design", 3.0, 7.0), ("Build", 10.0, 8.0), ("Test", 1.0, 5.0)] {
        table
            .push_row(vec![
                Slot::new(Value::text(task)),
                Slot::new(Value::number(start)),
                Slot::new(Value::number(end)),
                Slot::empty(),
            ])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let key = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(key)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Tasks".into(),
        },
    ]);
    let [Made::Block(id), ..] = made.made[..] else { panic!() };
    let data = Address::block(id).then(Step::Key(key));
    let operations = (0..3)
        .map(|row| Operation::SetFormula {
            at: data.clone().then(Step::Field(HOURS, row)),
            text: "=[@End]-[@Start]".into(),
        })
        .collect();
    page.apply(operations);
    (id, data)
}

fn shown(page: &Page, at: &Address) -> String {
    match page.engine.document().result(at) {
        Ok(computed) => match computed.value {
            Value::Literal(Literal::Number(n)) => n.to_string(),
            Value::Literal(Literal::Text(text)) => text.to_string(),
            Value::Error(error) => error.kind.model_name().to_string(),
            other => format!("{other:?}"),
        },
        Err(error) => format!("{error:?}"),
    }
}

fn hours(page: &Page, data: &Address) -> Vec<String> {
    (0..3)
        .map(|row| shown(page, &data.clone().then(Step::Field(HOURS, row))))
        .collect()
}

fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.unwrap_or_default(),
        other => panic!("{other:?}"),
    }
}

fn refused(page: &mut Page, operation: Operation) -> EngineError {
    match page.send(Request::Apply(Transaction::new(vec![operation]))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn r153_each_row_reads_its_own_cells() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    assert_eq!(hours(&page, &data), ["4", "-2", "4"]);
    let first = data.clone().then(Step::Field(HOURS, 0));
    assert_eq!(text(&mut page, &first), "=[@End]-[@Start]");
    // Excel's own spelling reads too, and is shown the short way.
    page.apply(vec![Operation::SetFormula {
        at: first.clone(),
        text: "=[@[End]]*2".into(),
    }]);
    assert_eq!(shown(&page, &first), "14");
    assert_eq!(text(&mut page, &first), "=[@End]*2");
}

#[test]
fn r153_rows_inserted_or_sorted_keep_reading_their_own_row() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    let row = |start: f64, end: f64| {
        vec![
            Slot::new(Value::text("New")),
            Slot::new(Value::number(start)),
            Slot::new(Value::number(end)),
            Slot::empty(),
        ]
    };
    let inserted = page.apply(vec![Operation::InsertRows {
        table: data.clone(),
        at: 0,
        rows: vec![row(1.0, 2.0)],
    }]);
    // The old rows moved down one and still read their own Start and End.
    let moved: Vec<String> = (1..4)
        .map(|r| shown(&page, &data.clone().then(Step::Field(HOURS, r))))
        .collect();
    assert_eq!(moved, ["4", "-2", "4"]);
    page.send(Request::Undo(inserted.record));
    page.apply(vec![Operation::SortRows {
        table: data.clone(),
        field: START,
        descending: false,
    }]);
    // By Start: Test (1), Design (3), Build (10).
    assert_eq!(hours(&page, &data), ["4", "4", "-2"]);
}

#[test]
fn r153_renaming_a_field_shows_the_new_name_and_deleting_it_reads_ref() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    let first = data.clone().then(Step::Field(HOURS, 0));
    page.apply(vec![Operation::RenameField {
        table: data.clone(),
        field: START,
        name: "Begin".into(),
    }]);
    assert_eq!(text(&mut page, &first), "=[@End]-[@Begin]");
    assert_eq!(shown(&page, &first), "4");
    let deleted = page.apply(vec![Operation::DeleteFields {
        table: data.clone(),
        fields: vec![START],
    }]);
    assert_eq!(shown(&page, &first), "#REF!");
    page.send(Request::Undo(deleted.record));
    assert_eq!(shown(&page, &first), "4");
}

#[test]
fn r153_a_field_rule_checks_each_cell_against_its_own_row() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    let on_or_after = rule(
        &mut page,
        &[("allow", "decimal"), ("op", "at_least"), ("value", "=[@Start]")],
    );
    page.apply(vec![Operation::SetLineValidation {
        at: data.clone(),
        axis: crate::lines::Axis::Columns,
        line: 2,
        validation: Some(on_or_after),
    }]);
    let ends: Vec<String> = (0..3)
        .map(|row| check(&page, &data.clone().then(Step::Field(END, row))))
        .collect();
    // Design 7 ≥ 3; Build 8 < 10; Test 5 ≥ 1.
    assert_eq!(ends, ["pass", "fail", "pass"]);
    page.apply(vec![Operation::SetValue {
        at: data.clone().then(Step::Field(START, 1)),
        value: Value::number(2.0),
    }]);
    assert_eq!(check(&page, &data.clone().then(Step::Field(END, 1))), "pass");
}

#[test]
fn r153_outside_its_table_it_is_refused_or_reads_ref() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    let sheet = page.grid("Sheet", &[]);
    let a1 = page.cell(sheet, 0, 0);
    // A Grid cell has no row of a Table.
    let typed = |text: &str| Operation::SetFormula {
        at: a1.clone(),
        text: text.into(),
    };
    assert_eq!(refused(&mut page, typed("=[@Start]")), EngineError::OutsideTable);
    // A field the Table doesn't have.
    let in_table = Operation::SetFormula {
        at: data.clone().then(Step::Field(HOURS, 0)),
        text: "=[@Nope]".into(),
    };
    assert_eq!(refused(&mut page, in_table), EngineError::MissingField);
    // Naming the Table compiles; outside it there is no row to match.
    page.apply(vec![typed("=Tasks[@Start]")]);
    assert_eq!(shown(&page, &a1), "#REF!");
    assert_eq!(text(&mut page, &a1), "=Tasks[@Start]");
    // Inside it, it is this row's cell.
    let first = data.clone().then(Step::Field(HOURS, 0));
    page.apply(vec![Operation::SetFormula {
        at: first.clone(),
        text: "=Tasks[@Start]+1".into(),
    }]);
    assert_eq!(shown(&page, &first), "4");
}
