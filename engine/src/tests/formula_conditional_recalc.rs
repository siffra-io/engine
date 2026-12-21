//! R80/R112: authored dependencies, table columns, undo/redo and no hidden spill.

use super::PushRow;
use super::wire::Page;
use crate::*;

fn value(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}

fn check(page: &mut Page, at: &Address, expected: &[f64]) {
    for (row, n) in expected.iter().enumerate() {
        let result = value(page, at, &format!("=D{}", row + 1));
        assert!(
            matches!(result, Value::Literal(Literal::Number(actual)) if actual == *n),
            "row {row}: {result:?}"
        );
    }
}

#[test]
fn r112_all_eight_recalculate_criteria_values_controls_and_undo_without_spilling() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "Paid"),
            (1, 0, "Open"),
            (2, 0, "Paid"),
            (0, 1, "10"),
            (1, 1, "20"),
            (2, 1, "30"),
            (0, 2, "Paid"),
        ],
    );
    let at = page.cell(block, 0, 5);
    let forms = [
        "COUNTIF(A1:A3,C1)",
        "COUNTIFS(A1:A3,C1,B1:B3,\">0\")",
        "SUMIF(A1:A3,C1,B1:B3)",
        "SUMIFS(B1:B3,A1:A3,C1)",
        "AVERAGEIF(A1:A3,C1,B1:B3)",
        "AVERAGEIFS(B1:B3,A1:A3,C1)",
        "MAXIFS(B1:B3,A1:A3,C1)",
        "MINIFS(B1:B3,A1:A3,C1)",
    ];
    page.apply(
        forms
            .into_iter()
            .enumerate()
            .map(|(row, text)| Operation::SetFormula {
                at: page.cell(block, row as u32, 3),
                text: format!("={text}"),
            })
            .collect(),
    );
    check(&mut page, &at, &[2.0, 2.0, 40.0, 40.0, 20.0, 20.0, 30.0, 10.0]);
    let changes = page.apply(vec![
        Operation::SetValue {
            at: page.cell(block, 1, 0),
            value: Value::text("Paid"),
        },
        Operation::SetValue {
            at: page.cell(block, 2, 1),
            value: Value::number(60.0),
        },
    ]);
    check(&mut page, &at, &[3.0, 3.0, 90.0, 90.0, 30.0, 30.0, 60.0, 10.0]);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    check(&mut page, &at, &[2.0, 2.0, 40.0, 40.0, 20.0, 20.0, 30.0, 10.0]);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 2),
        value: Value::text("Open"),
    }]);
    check(&mut page, &at, &[0.0, 0.0, 0.0, 0.0]);
    assert_eq!(value(&mut page, &at, "=D5").error_kind(), Some(ErrorKind::Div0));
    assert!(value(&mut page, &at, "=E1").is_empty());
    assert!(value(&mut page, &at, "=D9").is_empty());
}

#[test]
fn r168_matching_list_dimensions_can_recover_from_a_shape_error_and_follow_history() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[(0, 0, "=[1,2]"), (0, 1, "=[10]"), (0, 3, "=SUMIF(A1,\">0\",B1)")],
    );
    let at = page.cell(block, 0, 5);
    assert_eq!(value(&mut page, &at, "=D1").error_kind(), Some(ErrorKind::Value));
    let changes = page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 1),
        text: "=[10,20]".into(),
    }]);
    check(&mut page, &at, &[30.0]);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(value(&mut page, &at, "=D1").error_kind(), Some(ErrorKind::Value));
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    check(&mut page, &at, &[30.0]);
}

#[test]
fn r43_r112_conditional_table_columns_recalculate_on_criteria_and_value_edits() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let orders = page.grid("Orders", &[]);
    let data = page.engine.document_mut().keys.intern("data");
    let table_at = Address::block(orders).then(Step::Key(data));
    let mut table = Table::new(&["Status", "Amount"]).unwrap();
    let status = table.field_id("Status").unwrap();
    let amount = table.field_id("Amount").unwrap();
    for (s, n) in [("Paid", 10.0), ("Open", 20.0)] {
        table
            .push_row(vec![Slot::new(Value::text(s)), Slot::new(Value::number(n))])
            .unwrap();
    }
    page.apply(vec![
        Operation::SetProperty {
            at: table_at.clone(),
            slot: Slot::new(table.into()),
        },
        Operation::SetFormula {
            at: page.cell(block, 0, 3),
            text: "=SUMIFS(Orders[Amount],Orders[Status],\"Paid\")".into(),
        },
    ]);
    let at = page.cell(block, 0, 5);
    check(&mut page, &at, &[10.0]);
    let changes = page.apply(vec![
        Operation::SetValue {
            at: table_at.clone().then(Step::Field(status, 1)),
            value: Value::text("Paid"),
        },
        Operation::SetValue {
            at: table_at.then(Step::Field(amount, 1)),
            value: Value::number(40.0),
        },
    ]);
    check(&mut page, &at, &[50.0]);
    assert!(matches!(page.send(Request::Undo(changes.record)), Reply::Undo(Ok(_))));
    check(&mut page, &at, &[10.0]);
}
