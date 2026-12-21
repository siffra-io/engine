//! R169/R136/R89: shape operations preserve values and strictly type their controls.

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

fn items(value: &Value) -> Vec<&Value> {
    match value {
        Value::List(list) => list.iter().map(|slot| slot.value().unwrap_or(&Value::Empty)).collect(),
        Value::Array(array) => (0..array.rows())
            .flat_map(|row| {
                (0..array.columns())
                    .map(move |column| array.get(row, column).and_then(Slot::value).unwrap_or(&Value::Empty))
            })
            .collect(),
        _ => panic!("expected iterable: {value:?}"),
    }
}

#[test]
fn r169_selection_preserves_nested_values_instead_of_transforming_their_contents() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 7, "=NOT(1)")]);
    let at = page.cell(block, 0, 9);
    let original = value(&mut page, &at, "=H1");
    let mut object = Object::new();
    object.set("id", Slot::new(Value::number(7.0))).unwrap();
    object.set("problem", Slot::new(original.clone())).unwrap();
    let values = [
        Value::from(object),
        List::from_slots([Slot::new(Value::number(8.0))]).unwrap().into(),
        Array::new(1, 1).unwrap().into(),
        Table::new(&["Value"]).unwrap().into(),
    ];
    let list = List::from_slots(values.iter().cloned().map(Slot::new)).unwrap();
    let array = Array::from_rows(values.iter().cloned().map(|v| vec![Slot::new(v)]).collect()).unwrap();
    page.apply(vec![
        Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: list.into(),
        },
        Operation::SetValue {
            at: page.cell(block, 1, 0),
            value: array.into(),
        },
    ]);
    for source in ["A1", "A2"] {
        for text in [
            format!("=TAKE({source},4)"),
            format!("=DROP({source},0)"),
            format!("=FILTER({source},[TRUE,TRUE,TRUE,TRUE])"),
            format!("=TRANSPOSE({source})"),
        ] {
            let result = value(&mut page, &at, &text);
            let selected = items(&result);
            assert_eq!(selected.len(), 4, "{text}");
            assert!(matches!(selected[1], Value::List(_)), "{text}");
            assert!(matches!(selected[2], Value::Array(_)), "{text}");
            assert!(matches!(selected[3], Value::Table(_)), "{text}");
            let Value::Object(object) = selected[0] else {
                panic!("lost Object: {text}")
            };
            assert!(matches!(
                object.get("id").and_then(Slot::value),
                Some(Value::Literal(Literal::Number(7.0)))
            ));
            let Some(Value::Error(error)) = object.get("problem").and_then(Slot::value) else {
                panic!("lost nested error")
            };
            let Value::Error(original) = &original else {
                panic!("source error")
            };
            assert_eq!(error.kind, original.kind);
            assert_eq!(error.origin, original.origin);
            assert_eq!(error.reason, original.reason);
        }
    }
}

#[test]
fn r136_array_controls_are_scalar_numbers_and_masks_are_boolean_without_conversion() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 9);
    for invalid in [
        Value::text("2"),
        Value::boolean(true),
        Value::Literal(Literal::Date(2.0)),
        Value::Literal(Literal::Time(2.0)),
        Value::Literal(Literal::DateTime(2.0)),
        Value::Literal(Literal::Duration(2.0)),
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
        List::new().into(),
        Array::new(1, 1).unwrap().into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: invalid,
        }]);
        for text in [
            "=SEQUENCE(A1)",
            "=SEQUENCE(1,A1)",
            "=SEQUENCE(1,1,A1)",
            "=SEQUENCE(1,1,1,A1)",
            "=TAKE([1,2],A1)",
            "=TAKE([1,2],1,A1)",
            "=DROP([1,2],A1)",
            "=DROP([1,2],0,A1)",
        ] {
            assert_eq!(
                value(&mut page, &at, text).error_kind(),
                Some(ErrorKind::Value),
                "{text}"
            );
        }
    }
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 0),
        value: List::from_slots([
            Slot::new(List::from_slots([Slot::new(Value::boolean(true))]).unwrap().into()),
            Slot::new(Value::boolean(false)),
        ])
        .unwrap()
        .into(),
    }]);
    for text in [
        "=TAKE(Sheet.data,1)",
        "=DROP(Sheet,0)",
        "=TRANSPOSE(Sheet.data)",
        "=FILTER(Sheet.data,TRUE)",
        "=FILTER([1,2],Sheet)",
        "=FILTER([1,2],A2)",
    ] {
        assert_eq!(
            value(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r89_selection_propagates_control_errors_but_keeps_selected_data_errors_in_their_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=NOT(1)")]);
    let at = page.cell(block, 0, 9);
    let Value::Error(original) = value(&mut page, &at, "=A1") else {
        panic!("source error")
    };
    for text in [
        "=SEQUENCE(A1)",
        "=SEQUENCE(1,1,A1)",
        "=TAKE([1,2],A1)",
        "=DROP([1,2],A1)",
        "=FILTER([1],A1)",
        "=FILTER(A1,FALSE,9)",
        "=TRANSPOSE(A1)",
        "=TAKE(A1,1)",
    ] {
        let Value::Error(error) = value(&mut page, &at, text) else {
            panic!("lost error: {text}")
        };
        assert_eq!(error.kind, original.kind, "{text}");
        assert_eq!(error.origin, original.origin, "{text}");
        assert_eq!(error.reason, original.reason, "{text}");
    }
    for text in [
        "=TAKE(A1:A2,1)",
        "=DROP(A1:A2,-1)",
        "=TRANSPOSE(A1:A2)",
        "=FILTER(A1:A2,[TRUE,FALSE])",
    ] {
        let result = value(&mut page, &at, text);
        let selected = items(&result);
        let Value::Error(error) = selected[0] else {
            panic!("lost selected error")
        };
        assert_eq!(error.origin, original.origin);
        assert_eq!(error.reason, original.reason);
    }
    assert!(matches!(
        value(&mut page, &at, "=FILTER(A1:A2,[FALSE,FALSE],9)"),
        Value::Literal(Literal::Number(9.0))
    ));
}

#[test]
fn r90_array_shapes_keep_empty_values_and_enforce_existing_result_limits() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 9);
    for text in ["=TAKE(A1,1)", "=DROP(A1,0)", "=TRANSPOSE(A1)", "=FILTER(A1,TRUE)"] {
        let result = value(&mut page, &at, text);
        assert!(
            matches!(&result,Value::Array(a) if (a.rows(),a.columns())==(1,1)),
            "{text}"
        );
        assert!(items(&result)[0].is_empty(), "{text}");
    }
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Array::new(0, 3).unwrap().into(),
    }]);
    assert!(matches!(value(&mut page,&at,"=TRANSPOSE(A1)"),Value::Array(a) if (a.rows(),a.columns())==(3,0)));
    for text in ["=SEQUENCE(1048577)", "=SEQUENCE(1,16385)", "=SEQUENCE(1025,1024)"] {
        assert!(
            matches!(
                page.ask(Asked::Evaluate {
                    at: at.clone(),
                    text: text.into(),
                    overrides: Vec::new()
                }),
                Err(EngineError::OutOfRange)
            ),
            "{text}"
        );
    }
    assert!(
        matches!(value(&mut page,&at,"=SEQUENCE(3,1,-1e308,1e308)"),Value::Array(a)
        if matches!(a.get(2,0).and_then(Slot::value),Some(Value::Literal(Literal::Number(1e308)))))
    );
    let overflow = value(&mut page, &at, "=SEQUENCE(3,1,1e308,1e308)");
    let selected = items(&overflow);
    assert!(matches!(selected[0], Value::Literal(Literal::Number(1e308))));
    assert_eq!(selected[1].error_kind(), Some(ErrorKind::Num));
    assert_eq!(selected[2].error_kind(), Some(ErrorKind::Num));
}
