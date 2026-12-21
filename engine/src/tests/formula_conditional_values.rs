//! R167/R89: typed scalar criteria, selected numeric data and error metadata.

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

fn number(page: &mut Page, at: &Address, text: &str, expected: f64) {
    let value = evaluate(page, at, text);
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if n == expected),
        "{text}: {value:?}"
    );
}

#[test]
fn r167_temporal_criteria_keep_their_kind_and_numeric_values_never_convert() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 4);
    for value in [
        Value::Literal(Literal::Date(1.0)),
        Value::Literal(Literal::Time(1.0)),
        Value::Literal(Literal::DateTime(1.0)),
        Value::Literal(Literal::Duration(1.0)),
    ] {
        let data = List::from_slots(
            [value.clone(), Value::number(1.0), Value::text("1")]
                .into_iter()
                .map(Slot::new),
        )
        .unwrap();
        page.apply(vec![
            Operation::SetValue {
                at: page.cell(block, 0, 0),
                value: data.into(),
            },
            Operation::SetValue {
                at: page.cell(block, 1, 0),
                value: value.clone(),
            },
        ]);
        number(&mut page, &at, "=COUNTIF(A1,A2)", 1.0);
        number(&mut page, &at, "=COUNTIF(A1,1)", 1.0);
        number(&mut page, &at, "=COUNTIF(A1,\"=1\")", 1.0);
        number(&mut page, &at, "=SUMIF(A1,A2,[2,4,8])", 2.0);
        assert_eq!(
            evaluate(&mut page, &at, "=SUMIF(A1,A2)").error_kind(),
            Some(ErrorKind::Value)
        );
    }
    for (invalid, nested) in [
        (Value::text("2"), false),
        (Value::text(""), false),
        (Value::boolean(true), false),
        (Object::new().into(), true),
        (Table::new(&["Value"]).unwrap().into(), true),
        (List::new().into(), true),
        (Array::new(1, 1).unwrap().into(), true),
    ] {
        let data = List::from_slots([Value::number(7.0), invalid].into_iter().map(Slot::new)).unwrap();
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: data.into(),
        }]);
        for (name, args) in [
            ("SUMIF", "[1,0],1,A1"),
            ("AVERAGEIF", "[1,0],1,A1"),
            ("SUMIFS", "A1,[1,0],1"),
            ("AVERAGEIFS", "A1,[1,0],1"),
            ("MAXIFS", "A1,[1,0],1"),
            ("MINIFS", "A1,[1,0],1"),
        ] {
            number(&mut page, &at, &format!("={name}({args})"), 7.0);
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}({})", args.replace("[1,0]", "[1,1]"))).error_kind(),
                Some(ErrorKind::Value)
            );
        }
        assert_eq!(
            evaluate(&mut page, &at, "=COUNTIF(A1,7)").error_kind(),
            if nested { Some(ErrorKind::Value) } else { None }
        );
    }
    for text in ["=COUNTIF(Sheet.data,1)", "=COUNTIF([1],Sheet.data)"] {
        assert_eq!(evaluate(&mut page, &at, text).error_kind(), Some(ErrorKind::Value));
    }
}

#[test]
fn r89_conditional_errors_keep_their_origin_and_reason_in_every_role() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=NOT(1)")]);
    let at = page.cell(block, 0, 4);
    let Value::Error(original) = evaluate(&mut page, &at, "=A1") else {
        panic!("source error")
    };
    for text in [
        "=COUNTIF([1,2],A1)",
        "=COUNTIFS([1,2],A1)",
        "=SUMIF([1,2],A1,[3,4])",
        "=AVERAGEIF([1,2],A1,[3,4])",
        "=SUMIFS([3,4],[1,2],A1)",
        "=AVERAGEIFS([3,4],[1,2],A1)",
        "=MAXIFS([3,4],[1,2],A1)",
        "=MINIFS([3,4],[1,2],A1)",
        "=SUMIF([1],1,A1)",
        "=COUNTIF(A1,1)",
        "=COUNTIFS([1],0,A1,1)",
        "=SUMIFS([3],[1],0,A1,1)",
    ] {
        let Value::Error(error) = evaluate(&mut page, &at, text) else {
            panic!("lost error: {text}")
        };
        assert_eq!(error.kind, original.kind, "{text}");
        assert_eq!(error.origin, original.origin, "{text}");
        assert_eq!(error.reason, original.reason, "{text}");
    }
    number(&mut page, &at, "=SUMIF([1],0,A1)", 0.0);
    for (text, expected) in [
        ("=SUMIF([1,1],1,[1e308,1e308])", Some(ErrorKind::Num)),
        ("=AVERAGEIF([1,1],0,[1,2])", Some(ErrorKind::Div0)),
    ] {
        assert_eq!(evaluate(&mut page, &at, text).error_kind(), expected);
    }
    number(&mut page, &at, "=AVERAGEIF([1,1],1,[1e308,1e308])", 1e308);
    number(
        &mut page,
        &at,
        "=AVERAGEIFS([1e308,1e308,-1e308,-1e308],[1,1,1,1],1)",
        0.0,
    );
}

#[test]
fn r167_sparse_blank_defaults_preserve_dimensions_and_no_match_domains() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[(0, 0, "0"), (1, 0, "=\"\""), (2, 0, "=IF(TRUE,,0)"), (1048575, 0, "3")],
    );
    let at = page.cell(block, 0, 4);
    for (text, expected) in [
        ("=COUNTIF(A:A,E20)", 1048573.0),
        ("=COUNTIF(A:A,\"\")", 1.0),
        ("=COUNTIF(A:A,0)", 1.0),
        ("=COUNTIF(A:A,\"<>0\")", 1048575.0),
        ("=COUNTIFS(A:A,E20,B:B,E20)", 1048573.0),
        ("=SUMIF(A:A,\">0\",A:A)", 3.0),
        ("=SUMIFS(B:B,A:A,E20)", 0.0),
        ("=MAXIFS(B:B,A:A,E20)", 0.0),
        ("=MINIFS(B:B,A:A,E20)", 0.0),
        ("=COUNTIF([],1)", 0.0),
    ] {
        number(&mut page, &at, text, expected);
    }
    assert_eq!(
        evaluate(&mut page, &at, "=AVERAGEIFS(B:B,A:A,E20)").error_kind(),
        Some(ErrorKind::Div0)
    );
    assert!(matches!(
        page.ask(Asked::Evaluate {
            at,
            text: "=COUNTIF(A:B,1)".into(),
            overrides: Vec::new(),
        }),
        Err(EngineError::OutOfRange)
    ));
}
