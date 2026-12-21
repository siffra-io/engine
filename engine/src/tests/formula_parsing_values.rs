//! R208/F1-F3/R89: shape, typed data, provenance and explicit spills.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::value::Reason;
use crate::*;

#[test]
fn r208_parsers_preserve_iterable_geometry_and_reject_stored_nested_values() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (name, text) in [
        ("VALUE", "1"),
        ("NUMBERVALUE", "1"),
        ("DATEVALUE", "1970-01-01"),
        ("TIMEVALUE", "12:30"),
    ] {
        for input in [
            Value::from(List::new()),
            Value::from(List::from_slots([Slot::new(Value::text(text))]).unwrap()),
            Value::from(Array::from_rows(vec![vec![Slot::new(Value::text(text)); 2]; 2]).unwrap()),
        ] {
            p.apply(vec![Operation::SetValue {
                at: p.cell(b, 0, 0),
                value: input.clone(),
            }]);
            let result = evaluate(&mut p, &at, &format!("={name}(A1)"));
            match (&input, result) {
                (Value::List(a), Value::List(v)) => assert_eq!(a.len(), v.len(), "{name}"),
                (Value::Array(a), Value::Array(v)) => {
                    assert_eq!((a.rows(), a.columns()), (v.rows(), v.columns()), "{name}")
                }
                (_, result) => panic!("{name}: {result:?}"),
            }
        }
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: List::from_slots([
                Slot::new(Value::text(text)),
                Slot::new(Object::new().into()),
                Slot::new(Value::text(text)),
            ])
            .unwrap()
            .into(),
        }]);
        let Value::List(result) = evaluate(&mut p, &at, &format!("={name}(A1)")) else {
            panic!("{name}");
        };
        assert_eq!(result.len(), 3);
        assert!(
            result.get(0).and_then(Slot::value).unwrap().error_kind().is_none(),
            "{name}"
        );
        assert_eq!(
            result.get(1).and_then(Slot::value).unwrap().error_kind(),
            Some(ErrorKind::Value),
            "{name}"
        );
        assert!(
            result.get(2).and_then(Slot::value).unwrap().error_kind().is_none(),
            "{name}"
        );
    }
}

#[test]
fn r208_parsers_reject_nontext_values_and_scalar_separators_do_not_map() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for input in [
        Value::number(42.0),
        Value::boolean(true),
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
        Value::from(Object::new()),
    ] {
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: input,
        }]);
        for name in ["VALUE", "NUMBERVALUE", "DATEVALUE", "TIMEVALUE"] {
            assert_eq!(
                evaluate(&mut p, &at, &format!("={name}(A1)")).error_kind(),
                Some(ErrorKind::Value),
                "{name}"
            );
        }
    }
    for text in [
        "=NUMBERVALUE([\"1\",\"2\"],[\".\"],\",\")",
        "=NUMBERVALUE([\"1\",\"2\"],\".\",{\";\",\",\"})",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r208_existing_errors_keep_their_exact_origin_and_reason_before_later_controls() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let source = p.cell(b, 0, 0);
    let at = p.cell(b, 0, 8);
    let mut reason = Reason::new("parsing_source_error");
    reason.argument = 7;
    let original = Value::error_because(ErrorKind::Div0, &source, reason);
    p.apply(vec![Operation::SetValue {
        at: source,
        value: original.clone(),
    }]);
    for text in [
        "=VALUE(A1)",
        "=NUMBERVALUE(A1,TRUE)",
        "=DATEVALUE(A1)",
        "=TIMEVALUE(A1)",
        "=NUMBERVALUE(\"1\",A1)",
        "=NUMBERVALUE(\"1\",\".\",A1)",
    ] {
        let Value::Error(actual) = evaluate(&mut p, &at, text) else {
            panic!("{text}");
        };
        let Value::Error(expected) = &original else {
            unreachable!()
        };
        assert_eq!(actual.as_ref(), expected.as_ref(), "{text}");
    }
}

#[test]
fn r208_text_edits_recalculate_contained_results_through_history_and_explicit_spill() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[(0, 0, "1"), (1, 0, "2"), (0, 2, "=VALUE(A1:A2)"), (0, 4, "=SPILL(C1)")],
    );
    p.apply(vec![
        Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: Value::text("1"),
        },
        Operation::SetValue {
            at: p.cell(b, 1, 0),
            value: Value::text("2"),
        },
    ]);
    let at = p.cell(b, 0, 8);
    assert!(evaluate(&mut p, &at, "=C2").is_empty());
    number(&evaluate(&mut p, &at, "=E2"), 2.0);
    let changes = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 1, 0),
        value: Value::text("3"),
    }]);
    number(&evaluate(&mut p, &at, "=E2"), 3.0);
    assert!(matches!(
        p.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut p, &at, "=E2"), 2.0);
    assert!(matches!(p.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut p, &at, "=E2"), 3.0);
}
