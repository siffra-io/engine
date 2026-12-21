//! Numeric aggregates combine all immediate items, through bytes.

use super::PushRow;
use super::wire::Page;
use crate::*;

fn evaluate(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn aggregates_reduce_all_inputs_without_matching_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "2"), (1, 0, "3"), (0, 2, "=SUM(A:A)")]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=SUM([1,3],[10,30])", 44.0),
        ("=SUM([1,3],10)", 14.0),
        ("=SUM({1,2;3,4},5)", 15.0),
        ("=SUM(A:A)", 5.0),
        ("=SUM(A1,A1,A1)", 6.0),
        ("=SUM(0.1,0.2)", 0.30000000000000004),
        ("=PRODUCT([1,3],[10,30])", 900.0),
        ("=PRODUCT(2,3,4)", 24.0),
        ("=SUMSQ([1,3],[10,30])", 1010.0),
        ("=SUMSQ(2,3,4)", 29.0),
        ("=SUM(A3:A4)", 0.0),
        ("=PRODUCT(A3:A4)", 0.0),
        ("=SUMSQ(A3:A4)", 0.0),
    ] {
        let value = evaluate(&mut page, &at, formula);
        assert!(
            matches!(value, Value::Literal(Literal::Number(n)) if n == expected),
            "{formula}: {value:?}"
        );
    }
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 0),
        value: Value::number(7.0),
    }]);
    assert!(matches!(
        evaluate(&mut page, &at, "=C1"),
        Value::Literal(Literal::Number(9.0))
    ));
}

#[test]
fn aggregates_reject_non_numbers_without_flattening_nested_values() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let input = page.cell(block, 0, 0);
    let at = page.cell(block, 0, 1);
    for value in [
        Value::text("2"),
        Value::text(""),
        Value::boolean(true),
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
    ] {
        let list = List::from_slots(
            [Value::number(2.0), value.clone(), Value::number(3.0)]
                .into_iter()
                .map(Slot::new),
        )
        .unwrap();
        page.apply(vec![
            Operation::SetValue {
                at: input.clone(),
                value,
            },
            Operation::SetValue {
                at: page.cell(block, 1, 0),
                value: list.into(),
            },
        ]);
        for name in ["SUM", "PRODUCT", "SUMSQ"] {
            for arg in ["A1", "A2", "Sheet.data"] {
                let value = evaluate(&mut page, &at, &format!("={name}({arg})"));
                assert_eq!(value.error_kind(), Some(ErrorKind::Value), "{name}({arg}): {value:?}");
            }
        }
    }
    let nested = List::from_slots([Slot::new(List::new().into())]).unwrap();
    page.apply(vec![Operation::SetValue {
        at: input,
        value: nested.into(),
    }]);
    for name in ["SUM", "PRODUCT", "SUMSQ"] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(A1)")).error_kind(),
            Some(ErrorKind::Value)
        );
    }
}

#[test]
fn r89_aggregates_preserve_first_source_error_and_reject_numeric_overflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let input = page.cell(block, 0, 0);
    let at = page.cell(block, 0, 1);
    page.apply(vec![Operation::SetValue {
        at: input.clone(),
        value: Value::error_at(ErrorKind::NotAvailable, &input),
    }]);
    for name in ["SUM", "PRODUCT", "SUMSQ"] {
        let Value::Error(error) = evaluate(&mut page, &at, &format!("={name}(2,A1,1/0)")) else {
            panic!("lost error")
        };
        assert_eq!(error.kind, ErrorKind::NotAvailable);
        assert_eq!(error.origin.as_ref(), Some(&input));
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(1e308,1e308)")).error_kind(),
            Some(ErrorKind::Num)
        );
    }
}

#[test]
fn r43_r112_table_column_totals_recalculate_and_follow_undo_through_bytes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let orders = page.grid("Orders", &[]);
    let data = page.engine.document_mut().keys.intern("data");
    let table_at = Address::block(orders).then(Step::Key(data));
    let mut table = Table::new(&["Amount"]).unwrap();
    let field = table.field_id("Amount").unwrap();
    for n in [2.0, 3.0] {
        table.push_row(vec![Slot::new(Value::number(n))]).unwrap();
    }
    page.apply(vec![
        Operation::SetProperty {
            at: table_at.clone(),
            slot: Slot::new(table.into()),
        },
        Operation::SetFormula {
            at: page.cell(block, 0, 2),
            text: "=SUM(Orders[Amount])".into(),
        },
    ]);
    let at = page.cell(block, 0, 1);
    assert!(matches!(
        evaluate(&mut page, &at, "=C1"),
        Value::Literal(Literal::Number(5.0))
    ));
    let changes = page.apply(vec![Operation::SetValue {
        at: table_at.then(Step::Field(field, 0)),
        value: Value::number(7.0),
    }]);
    assert!(matches!(
        evaluate(&mut page, &at, "=C1"),
        Value::Literal(Literal::Number(10.0))
    ));
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert!(matches!(
        evaluate(&mut page, &at, "=C1"),
        Value::Literal(Literal::Number(5.0))
    ));
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert!(matches!(
        evaluate(&mut page, &at, "=C1"),
        Value::Literal(Literal::Number(10.0))
    ));
}
