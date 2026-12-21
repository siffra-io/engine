//! N's typed conversion and TYPE's stable public codes, through bytes.

use super::wire::Page;
use crate::*;

fn evaluate(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("evaluation failed: {other:?}"),
    }
}

fn number(value: Value, expected: f64) {
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if n == expected),
        "{value:?}"
    );
}

#[test]
fn n_handles_scalar_values_without_converting_temporal_values() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let input = page.cell(block, 0, 0);
    let at = page.cell(block, 0, 1);
    for (value, expected) in [
        (Value::Empty, 0.0),
        (Value::number(-3.9), -3.9),
        (Value::number(f64::MAX), f64::MAX),
        (Value::boolean(true), 1.0),
        (Value::boolean(false), 0.0),
        (Value::text("42"), 0.0),
        (Value::text("hello"), 0.0),
        (Value::text(""), 0.0),
    ] {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        number(evaluate(&mut page, &at, "=N(A1)"), expected);
    }
    for value in [
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(43_200_000.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(129_600_000.0)),
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        let Value::Error(error) = evaluate(&mut page, &at, "=N(A1)") else {
            panic!("unsupported type converted to Number")
        };
        assert_eq!(error.kind, ErrorKind::Value);
        assert_eq!(error.origin.as_ref(), Some(&at));
        let reason = error.reason.as_ref().expect("typed rejection reason");
        assert_eq!(reason.function.as_deref(), Some("N"));
        assert_eq!(reason.argument, 1);
    }
    assert_eq!(
        evaluate(&mut page, &at, "=N(Sheet.data)").error_kind(),
        Some(ErrorKind::Value)
    );
    for &kind in ErrorKind::ALL {
        let value = Value::error_at(kind, &input);
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        let Value::Error(error) = evaluate(&mut page, &at, "=N(A1)") else {
            panic!("lost source error")
        };
        assert_eq!(error.kind, kind);
        assert_eq!(error.origin.as_ref(), Some(&input));
    }
}

#[test]
fn type_classifies_whole_values_with_stable_codes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let input = page.cell(block, 0, 0);
    let at = page.cell(block, 0, 1);
    for (value, expected) in [
        (Value::Empty, 1.0),
        (Value::number(12.0), 1.0),
        (Value::text("12"), 2.0),
        (Value::boolean(false), 4.0),
        (Value::Literal(Literal::Date(0.0)), 101.0),
        (Value::Literal(Literal::Time(0.0)), 102.0),
        (Value::Literal(Literal::DateTime(0.0)), 103.0),
        (Value::Literal(Literal::Duration(0.0)), 104.0),
        (Array::new(0, 3).unwrap().into(), 64.0),
        (List::new().into(), 105.0),
        (Object::new().into(), 106.0),
        (Table::new(&["Value"]).unwrap().into(), 107.0),
    ] {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        number(evaluate(&mut page, &at, "=TYPE(A1)"), expected);
    }
    for &kind in ErrorKind::ALL {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value: Value::error_at(kind, &input),
        }]);
        number(evaluate(&mut page, &at, "=TYPE(A1)"), 16.0);
    }
    number(evaluate(&mut page, &at, "=TYPE(Sheet.data)"), 108.0);
    number(evaluate(&mut page, &at, "=TYPE([1,TRUE])"), 105.0);
    number(evaluate(&mut page, &at, "=TYPE({1,TRUE})"), 64.0);
    number(evaluate(&mut page, &at, "=TYPE(A2:A3)"), 64.0);
}

#[test]
fn f1_f2_n_transforms_one_level_without_implicit_spilling() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 1, "=N(A1)"), (0, 2, "=TYPE(B1)")]);
    let input = page.cell(block, 0, 0);
    let at = page.cell(block, 0, 1);
    for list in [true, false] {
        let slots = [
            Value::boolean(true),
            Value::text("2"),
            Value::Empty,
            Value::Literal(Literal::Date(0.0)),
            List::new().into(),
            Value::error_at(ErrorKind::Div0, &input),
        ]
        .map(Slot::new);
        let value = if list {
            List::from_slots(slots).unwrap().into()
        } else {
            Array::from_rows(vec![slots[..3].to_vec(), slots[3..].to_vec()])
                .unwrap()
                .into()
        };
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        let result = evaluate(&mut page, &at, "=B1");
        let items: Vec<&Slot> = match &result {
            Value::List(items) if list => {
                assert_eq!(items.len(), 6);
                items.iter().collect()
            }
            Value::Array(array) if !list => {
                assert_eq!((array.rows(), array.columns()), (2, 3));
                (0..6).map(|i| array.get(i / 3, i % 3).unwrap()).collect()
            }
            other => panic!("changed container kind: {other:?}"),
        };
        for (index, expected) in [(0, 1.0), (1, 0.0), (2, 0.0)] {
            number(items[index].value().unwrap().clone(), expected);
        }
        for index in [3, 4] {
            assert_eq!(items[index].value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
        let Some(Value::Error(error)) = items[5].value() else {
            panic!("lost error")
        };
        assert_eq!(error.kind, ErrorKind::Div0);
        assert_eq!(error.origin.as_ref(), Some(&input));
        number(evaluate(&mut page, &at, "=C1"), if list { 105.0 } else { 64.0 });
        assert!(matches!(evaluate(&mut page, &at, "=B2"), Value::Empty));
    }
    for value in [List::new().into(), Array::new(0, 3).unwrap().into()] {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        assert!(
            matches!(evaluate(&mut page, &at, "=B1"), Value::List(l) if l.is_empty())
                || matches!(evaluate(&mut page, &at, "=B1"), Value::Array(a) if (a.rows(), a.columns()) == (0, 3))
        );
    }
    let Value::Array(singleton) = evaluate(&mut page, &at, "=N({TRUE})") else {
        panic!("lost singleton Array")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
}
