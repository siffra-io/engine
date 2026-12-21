//! R167/R168: all eight conditional aggregations through bytes.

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
    let result = evaluate(page, at, text);
    assert!(
        matches!(result, Value::Literal(Literal::Number(n)) if n == expected),
        "{text}: {result:?}"
    );
}

#[test]
fn r167_all_eight_conditional_functions_filter_without_converting_the_data() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "Paid"),
            (1, 0, "Open"),
            (2, 0, "paid"),
            (0, 1, "10"),
            (1, 1, "20"),
            (2, 1, "30"),
        ],
    );
    let at = page.cell(block, 0, 4);
    for (text, expected) in [
        ("=COUNTIF(A1:A3,\"Paid\")", 2.0),
        ("=COUNTIFS(A1:A3,\"Paid\",B1:B3,\">10\")", 1.0),
        ("=SUMIF(A1:A3,\"Paid\",B1:B3)", 40.0),
        ("=SUMIFS(B1:B3,A1:A3,\"Paid\")", 40.0),
        ("=AVERAGEIF(A1:A3,\"Paid\",B1:B3)", 20.0),
        ("=AVERAGEIFS(B1:B3,A1:A3,\"Paid\")", 20.0),
        ("=MAXIFS(B1:B3,A1:A3,\"Paid\")", 30.0),
        ("=MINIFS(B1:B3,A1:A3,\"Paid\")", 10.0),
        ("=COUNTIF([5,\"5\",8],5)", 1.0),
        ("=COUNTIF([5,\"5\",8],\"5\")", 1.0),
        ("=COUNTIF([5,\"5\",8],\">5\")", 1.0),
    ] {
        number(&mut page, &at, text, expected);
    }
}

#[test]
fn r168_shapes_never_resize_or_broadcast_and_all_criteria_stay_scalar() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 4);
    for text in [
        "=SUMIF(A1:A3,5,B1)",
        "=AVERAGEIF(A1:A3,5,B1:B2)",
        "=COUNTIFS(A1:A3,5,B1:C1,5)",
        "=SUMIFS(B1:B3,A1:A2,5)",
        "=AVERAGEIFS(B1:B3,A1:A2,5)",
        "=MAXIFS(B1:B3,A1:A2,5)",
        "=MINIFS(B1:B3,A1:A2,5)",
        "=SUMIF([1,2],1,{10,20})",
        "=COUNTIFS(A1:A3,5,A1:A3)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    for text in [
        "=COUNTIF(A1:A3,[1,2])",
        "=COUNTIFS(A1:A3,{1,2})",
        "=SUMIF(A1:A3,[1,2],B1:B3)",
        "=AVERAGEIF(A1:A3,[1,2],B1:B3)",
        "=SUMIFS(B1:B3,A1:A3,[1,2])",
        "=AVERAGEIFS(B1:B3,A1:A3,[1,2])",
        "=MAXIFS(B1:B3,A1:A3,[1,2])",
        "=MINIFS(B1:B3,A1:A3,[1,2])",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    number(&mut page, &at, "=SUMIF([1,2],\">0\",{10;20})", 30.0);
}

#[test]
fn r89_a_missing_input_preserves_its_reference_error_instead_of_becoming_shape_error() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 4);
    for text in [
        "=SUMIF(Sheet.missing,\"Paid\",B1:B3)",
        "=SUMIFS(Sheet.missing,A1:A3,\"Paid\")",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Ref),
            "{text}"
        );
    }
}
