//! R84: generated Arrays stay contained until explicitly spilled.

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

fn numbers(value: Value, rows: usize, columns: usize, expected: &[f64]) {
    let Value::Array(array) = value else {
        panic!("expected Array: {value:?}")
    };
    assert_eq!((array.rows(), array.columns()), (rows, columns));
    for (index, n) in expected.iter().enumerate() {
        assert!(matches!(array.get(index/columns,index%columns).and_then(Slot::value),
            Some(Value::Literal(Literal::Number(actual))) if actual==n));
    }
}

#[test]
fn r84_sequence_generates_a_contained_row_major_array_even_for_one_element() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 4);
    numbers(
        value(&mut page, &at, "=SEQUENCE(2,3,10,2)"),
        2,
        3,
        &[10.0, 12.0, 14.0, 16.0, 18.0, 20.0],
    );
    numbers(value(&mut page, &at, "=SEQUENCE(1)"), 1, 1, &[1.0]);
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 0),
        text: "=SEQUENCE(2,2)".into(),
    }]);
    numbers(value(&mut page, &at, "=A1"), 2, 2, &[1.0, 2.0, 3.0, 4.0]);
    for reference in ["=A2", "=B1", "=B2"] {
        assert!(value(&mut page, &at, reference).is_empty());
    }
}

#[test]
fn r169_slices_and_transposition_rearrange_positions_and_preserve_container_kind() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 4);
    for (text, rows, columns, expected) in [
        ("=TAKE({1,2,3;4,5,6;7,8,9},-2,2)", 2, 2, vec![4.0, 5.0, 7.0, 8.0]),
        ("=DROP({1,2,3;4,5,6;7,8,9},1,-1)", 2, 2, vec![4.0, 5.0, 7.0, 8.0]),
        ("=TRANSPOSE({1,2,3;4,5,6})", 3, 2, vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0]),
        ("=TRANSPOSE([10,20,30])", 1, 3, vec![10.0, 20.0, 30.0]),
        ("=TAKE(7,1)", 1, 1, vec![7.0]),
    ] {
        numbers(value(&mut page, &at, text), rows, columns, &expected);
    }
    for text in ["=TAKE([10,20,30],2)", "=DROP([10,20,30],-1)"] {
        let Value::List(list) = value(&mut page, &at, text) else {
            panic!("lost List: {text}")
        };
        assert_eq!(list.len(), 2);
        for (index, expected) in [10.0, 20.0].iter().enumerate() {
            assert!(
                matches!(list.get(index).and_then(Slot::value),Some(Value::Literal(Literal::Number(n))) if n==expected)
            );
        }
    }
}

#[test]
fn r169_filter_selects_one_axis_keeps_lists_and_reads_only_a_needed_fallback() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 4);
    numbers(
        value(&mut page, &at, "=FILTER({1,2;3,4;5,6},{TRUE;FALSE;TRUE})"),
        2,
        2,
        &[1.0, 2.0, 5.0, 6.0],
    );
    numbers(
        value(&mut page, &at, "=FILTER({1,2,3;4,5,6},{FALSE,TRUE,TRUE})"),
        2,
        2,
        &[2.0, 3.0, 5.0, 6.0],
    );
    let Value::List(list) = value(&mut page, &at, "=FILTER([1,2,3],[TRUE,FALSE,TRUE],SEQUENCE(1048577))") else {
        panic!("List result")
    };
    assert_eq!(list.len(), 2);
    assert!(matches!(
        list.get(1).and_then(Slot::value),
        Some(Value::Literal(Literal::Number(3.0)))
    ));
    assert!(matches!(
        value(&mut page, &at, "=FILTER([1,2],[FALSE,FALSE],9)"),
        Value::Literal(Literal::Number(9.0))
    ));
    assert_eq!(
        value(&mut page, &at, "=FILTER([1,2],[FALSE,FALSE])").error_kind(),
        Some(ErrorKind::Calc)
    );
    for text in [
        "=FILTER([1,2],[1,0])",
        "=FILTER([1,2],[\"TRUE\",FALSE])",
        "=FILTER({1,2;3,4},TRUE)",
    ] {
        assert_eq!(
            value(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r89_sequence_rejects_negative_fractional_dimensions_before_truncation() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 9);
    for text in ["=SEQUENCE(-0.9)", "=SEQUENCE(2,-0.9)"] {
        assert_eq!(
            value(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r169_selection_keeps_temporal_and_other_scalar_kinds_unchanged() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 9);
    for literal in [
        Literal::Date(1.0),
        Literal::Time(1.0),
        Literal::DateTime(1.0),
        Literal::Duration(1.0),
        Literal::Number(1.0),
        Literal::Boolean(true),
        Literal::Text("".into()),
    ] {
        let data = List::from_slots([Slot::new(Value::Literal(literal.clone())), Slot::empty()]).unwrap();
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: data.into(),
        }]);
        for text in [
            "=TAKE(A1,1)",
            "=DROP(A1,-1)",
            "=FILTER(A1,[TRUE,FALSE])",
            "=TRANSPOSE(A1)",
        ] {
            let result = value(&mut page, &at, text);
            let first = match &result {
                Value::List(list) => list.get(0).and_then(Slot::value),
                Value::Array(array) => array.get(0, 0).and_then(Slot::value),
                _ => panic!("lost container: {text}"),
            };
            assert!(
                matches!(first,Some(Value::Literal(actual)) if actual==&literal),
                "{text}: {first:?}"
            );
        }
    }
}
