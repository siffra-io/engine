//! R205/R84/R89/R100: grouping reads real data and follows edits, spills and history.
use super::PushRow;
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r205_table_fields_recalculate_groups_and_totals_through_undo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let sheet = p.grid("Sheet", &[]);
    let orders = p.grid("Orders", &[]);
    let data = p.engine.document_mut().keys.intern("data");
    let mut table = Table::new(&["Region", "Amount", "Year"]).unwrap();
    let region = table.field_id("Region").unwrap();
    let amount = table.field_id("Amount").unwrap();
    for (key, value, year) in [("West", 10.0, 2024.0), ("East", 20.0, 2024.0), ("west", 30.0, 2025.0)] {
        table
            .push_row(vec![
                Slot::new(Value::text(key)),
                Slot::new(Value::number(value)),
                Slot::new(Value::number(year)),
            ])
            .unwrap();
    }
    let table_at = Address::block(orders).then(Step::Key(data));
    p.apply(vec![
        Operation::SetProperty {
            at: table_at.clone(),
            slot: Slot::new(table.into()),
        },
        Operation::SetFormula {
            at: p.cell(sheet, 0, 2),
            text: "=GROUPBY(Orders[Region],Orders[Amount],SUM,0,1)".into(),
        },
        Operation::SetFormula {
            at: p.cell(sheet, 0, 5),
            text: "=SPILL(CHOOSECOLS(C1,2))".into(),
        },
        Operation::SetFormula {
            at: p.cell(sheet, 0, 7),
            text: "=PIVOTBY(Orders[Region],Orders[Year],Orders[Amount],SUM,0,1,,1)".into(),
        },
    ]);
    let at = p.cell(sheet, 0, 12);
    assert!(evaluate(&mut p, &at, "=C2").is_empty());
    number(&evaluate(&mut p, &at, "=SUM(TAKE(F1,1))"), 20.0);
    number(&evaluate(&mut p, &at, "=F2"), 40.0);
    number(&evaluate(&mut p, &at, "=F3"), 60.0);
    let change = p.apply(vec![
        Operation::SetValue {
            at: table_at.clone().then(Step::Field(region, 1)),
            value: Value::text("WEST"),
        },
        Operation::SetValue {
            at: table_at.clone().then(Step::Field(amount, 1)),
            value: Value::number(50.0),
        },
    ]);
    number(&evaluate(&mut p, &at, "=SUM(TAKE(F1,1))"), 90.0);
    number(&evaluate(&mut p, &at, "=F2"), 90.0);
    assert!(evaluate(&mut p, &at, "=F3").is_empty());
    assert!(matches!(
        p.send(Request::Undo(change.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut p, &at, "=SUM(TAKE(F1,1))"), 20.0);
    number(&evaluate(&mut p, &at, "=F3"), 60.0);
    assert!(matches!(p.send(Request::Redo(change.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut p, &at, "=SUM(TAKE(F1,1))"), 90.0);
    let pivot = evaluate(&mut p, &at, "=H1");
    number(&crate::ops::item(&pivot, 1, 1), 60.0);
    number(&crate::ops::item(&pivot, 1, 2), 30.0);
    number(&crate::ops::item(&pivot, 1, 3), 90.0);
}

#[test]
fn r205_empty_keys_temporal_keys_and_nested_values_remain_typed() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid(
        "Sheet",
        &[(0, 0, "a"), (2, 0, "a"), (0, 1, "2"), (1, 1, "3"), (2, 1, "5")],
    );
    let at = p.cell(block, 0, 9);
    let grouped = evaluate(&mut p, &at, "=GROUPBY(A1:A3,B1:B3,SUM,0,0,1)");
    assert!(crate::ops::item(&grouped, 1, 0).is_empty());
    number(&crate::ops::item(&grouped, 1, 1), 3.0);
    let grouped = evaluate(&mut p, &at, "=GROUPBY(A1:A3,B1:B3,SUM,0,0,-1)");
    assert!(crate::ops::item(&grouped, 1, 0).is_empty());
    let mut object = Object::new();
    object.set("id", Slot::new(Value::number(7.0))).unwrap();
    p.apply(vec![Operation::SetValue {
        at: p.cell(block, 1, 1),
        value: object.into(),
    }]);
    let grouped = evaluate(&mut p, &at, "=GROUPBY(A1:A3,B1:B3,SUM,0,0)");
    assert_eq!(crate::ops::item(&grouped, 1, 1).error_kind(), Some(ErrorKind::Value));
    number(&crate::ops::item(&grouped, 0, 1), 7.0);
    assert_eq!(
        evaluate(&mut p, &at, "=GROUPBY(B1:B3,A1:A3,COUNT,0,0)").error_kind(),
        Some(ErrorKind::Value)
    );
    let typed = List::from_slots(
        [
            Value::number(0.0),
            Value::Literal(Literal::Date(0.0)),
            Value::Literal(Literal::DateTime(0.0)),
        ]
        .into_iter()
        .map(Slot::new),
    )
    .unwrap();
    p.apply(vec![Operation::SetValue {
        at: p.cell(block, 0, 3),
        value: typed.into(),
    }]);
    let grouped = evaluate(&mut p, &at, "=GROUPBY(D1,[1,2,3],SUM,0,0)");
    assert!(matches!(
        crate::ops::item(&grouped, 0, 0),
        Value::Literal(Literal::Number(0.0))
    ));
    assert!(matches!(
        crate::ops::item(&grouped, 1, 0),
        Value::Literal(Literal::Date(0.0))
    ));
    assert!(matches!(
        crate::ops::item(&grouped, 2, 0),
        Value::Literal(Literal::DateTime(0.0))
    ));
}

#[test]
fn r205_key_and_aggregate_errors_retain_the_original_error_reason() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=NOT(7)"), (1, 0, "1"), (0, 1, "10"), (1, 1, "20")]);
    let at = p.cell(block, 0, 9);
    let original = evaluate(&mut p, &at, "=A1");
    let key = evaluate(&mut p, &at, "=GROUPBY(A1:A2,B1:B2,SUM,0,0)");
    let aggregate = crate::ops::item(&evaluate(&mut p, &at, "=GROUPBY([1,2],A1:A2,SUM,0,0)"), 0, 1);
    for result in [key, aggregate] {
        let (Value::Error(error), Value::Error(source)) = (&result, &original) else {
            panic!("error missing")
        };
        assert_eq!(
            (&error.origin, &error.reason, &error.addresses),
            (&source.origin, &source.reason, &source.addresses)
        );
    }
}

#[test]
fn r90_grouping_checks_output_size_before_calling_aggregators() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let at = p.cell(block, 0, 9);
    assert!(matches!(
        p.ask(Asked::Evaluate {
            at,
            text: "=PIVOTBY(SEQUENCE(1100),SEQUENCE(1100),SEQUENCE(1100),SUM,0,0,,0)".into(),
            overrides: Vec::new()
        }),
        Err(EngineError::OutOfRange)
    ));
}
