//! R136/R89: Grid-only types, error metadata and sparse iterable values.

use super::wire::Page;
use crate::*;

const NUMERIC: &[&str] = &[
    "AVERAGE", "MIN", "MAX", "MEDIAN", "AVEDEV", "DEVSQ", "GEOMEAN", "HARMEAN", "VAR.P", "VAR.S", "STDEV.P", "STDEV.S",
];

fn evaluate(page: &mut Page, at: &Address, formula: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: formula.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{formula}: {other:?}"),
    }
}

fn number(value: Value) -> f64 {
    match value {
        Value::Literal(Literal::Number(n)) => n,
        other => panic!("expected Number: {other:?}"),
    }
}

#[test]
fn r136_statistics_reject_other_types_in_scalar_and_iterable_data() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    for invalid in [
        Value::text("2"),
        Value::text(""),
        Value::boolean(true),
        Value::Literal(Literal::Date(1.0)),
        Value::Literal(Literal::Time(1.0)),
        Value::Literal(Literal::DateTime(1.0)),
        Value::Literal(Literal::Duration(1.0)),
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
        List::new().into(),
    ] {
        let nested = List::from_slots(
            [Value::number(2.0), invalid.clone(), Value::number(3.0)]
                .into_iter()
                .map(Slot::new),
        )
        .unwrap();
        page.apply(vec![
            Operation::SetValue {
                at: page.cell(block, 0, 0),
                value: invalid.clone(),
            },
            Operation::SetValue {
                at: page.cell(block, 1, 0),
                value: nested.into(),
            },
        ]);
        for name in NUMERIC {
            // A whole empty List is valid input with a function-specific empty domain.
            // MIN and MAX of a date answer the date.
            let dated = matches!(invalid, Value::Literal(Literal::Date(_))) && matches!(*name, "MIN" | "MAX");
            if !matches!(invalid, Value::List(_)) && !dated {
                assert_eq!(
                    evaluate(&mut page, &at, &format!("={name}(A1)")).error_kind(),
                    Some(ErrorKind::Value)
                );
            }
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}(A2)")).error_kind(),
                Some(ErrorKind::Value)
            );
        }
        for name in ["LARGE", "SMALL", "TRIMMEAN"] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}(A2,1)")).error_kind(),
                Some(ErrorKind::Value)
            );
        }
    }
}

#[test]
fn counts_classify_temporal_values_and_sparse_blank_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    for value in [
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
    ] {
        // COUNT counts a date; the other three are as before.
        let counted = f64::from(matches!(value, Value::Literal(Literal::Date(_))));
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value,
        }]);
        for (name, expected) in [("COUNT", counted), ("COUNTA", 1.0), ("COUNTBLANK", 0.0)] {
            assert_eq!(number(evaluate(&mut page, &at, &format!("={name}(A1)"))), expected);
        }
    }
    let mut array = Array::new(4, 3).unwrap();
    for (row, col, value) in [
        (0, 0, Value::number(0.0)),
        (1, 2, Value::text("")),
        (2, 1, Value::boolean(false)),
        (3, 2, Value::error(ErrorKind::NotAvailable)),
    ] {
        array.set(row, col, Slot::new(value)).unwrap();
    }
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: array.into(),
    }]);
    for (name, expected) in [("COUNT", 1.0), ("COUNTA", 4.0), ("COUNTBLANK", 8.0)] {
        assert_eq!(number(evaluate(&mut page, &at, &format!("={name}(A1)"))), expected);
    }
    for value in [
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
        List::new().into(),
    ] {
        let nested = List::from_slots([Slot::new(value)]).unwrap();
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: nested.into(),
        }]);
        for name in ["COUNT", "COUNTA", "COUNTBLANK"] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}(A1)")).error_kind(),
                Some(ErrorKind::Value)
            );
        }
    }
}

#[test]
fn r89_statistics_preserve_first_error_origin_and_reason() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=NOT(1)")]);
    let at = page.cell(block, 0, 3);
    let Value::Error(original) = evaluate(&mut page, &at, "=A1") else {
        panic!("missing source error")
    };
    for name in NUMERIC.iter().copied().chain(["LARGE", "SMALL", "TRIMMEAN"]) {
        let Value::Error(error) = evaluate(&mut page, &at, &format!("={name}(A1,1/0)")) else {
            panic!("lost error")
        };
        assert_eq!(error.kind, original.kind);
        assert_eq!(error.origin, original.origin);
        assert_eq!(error.reason, original.reason);
    }
}
