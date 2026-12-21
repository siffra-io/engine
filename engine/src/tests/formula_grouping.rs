//! Typed grouping, contained results and callbacks (R205).
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn page() -> (Page, Address) {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let at = p.cell(block, 0, 9);
    (p, at)
}

fn matrix(value: &Value, expected: &[&[Value]]) {
    let Value::Array(array) = value else {
        panic!("expected Array, got {value:?}")
    };
    assert_eq!((array.rows(), array.columns()), (expected.len(), expected[0].len()));
    for (r, row) in expected.iter().enumerate() {
        for (c, item) in row.iter().enumerate() {
            let actual = crate::ops::item(value, r, c);
            assert_eq!(format!("{actual:?}"), format!("{item:?}"), "at {r},{c}");
        }
    }
}

#[test]
fn r205_groupby_typed_casefolded_keys_and_first_spelling_in_r73_order() {
    let (mut p, at) = page();
    matrix(
        &evaluate(
            &mut p,
            &at,
            "=GROUPBY([5,\"5\",\"West\",\"west\",TRUE,FALSE],[1,2,3,4,5,6],SUM,0,0)",
        ),
        &[
            &[Value::number(5.0), Value::number(1.0)],
            &[Value::text("5"), Value::number(2.0)],
            &[Value::text("West"), Value::number(7.0)],
            &[Value::boolean(false), Value::number(6.0)],
            &[Value::boolean(true), Value::number(5.0)],
        ],
    );
}

#[test]
fn r205_groupby_calls_builtin_and_lambda_with_a_list_per_group() {
    let (mut p, at) = page();
    for (formula, expected) in [
        ("=GROUPBY([\"a\",\"b\",\"a\"],[2,4,6],AVERAGE,0,0)", 4.0),
        (
            "=GROUPBY([\"a\",\"b\",\"a\"],[2,4,6],LAMBDA(part,SUM(part)+COUNT(part)),0,0)",
            10.0,
        ),
        (
            "=LET(extra,7,GROUPBY([\"a\",\"b\",\"a\"],[2,4,6],LAMBDA(part,SUM(part)+extra),0,0))",
            15.0,
        ),
        (
            "=GROUPBY([\"a\",\"b\",\"a\"],[2,4,6],LAMBDA(part,TYPE(part)),0,0)",
            105.0,
        ),
    ] {
        let result = evaluate(&mut p, &at, formula);
        number(&crate::ops::item(&result, 0, 1), expected);
    }
}

#[test]
fn r205_pivotby_crosses_groups_and_keeps_missing_intersections_empty() {
    let (mut p, at) = page();
    matrix(
        &evaluate(
            &mut p,
            &at,
            "=PIVOTBY([\"b\",\"a\",\"b\"],[2,1,1],[10,20,30],SUM,0,0,,0)",
        ),
        &[
            &[Value::text(""), Value::number(1.0), Value::number(2.0)],
            &[Value::text("a"), Value::number(20.0), Value::text("")],
            &[Value::text("b"), Value::number(30.0), Value::number(10.0)],
        ],
    );
}

#[test]
fn r205_masks_and_controls_are_typed_and_rows_match() {
    let (mut p, at) = page();
    for formula in [
        "=GROUPBY([1,2],[10],SUM,0,0)",
        "=GROUPBY([1,2],[10,20],SUM,0,0,,[1,0])",
        "=GROUPBY([1,2],[10,20],SUM,0,0,,[TRUE])",
        "=GROUPBY([1,2],[10,20],SUM,{0},0)",
        "=GROUPBY([1,2],[10,20],SUM,TRUE,0)",
        "=GROUPBY([1,2],[10,20],SUM,\"0\",0)",
        "=GROUPBY([1,2],[10,20],LAMBDA(a,b,c,a),0,0)",
        "=PIVOTBY([1,2],[1],[10,20],SUM,0,0,,0)",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    matrix(
        &evaluate(&mut p, &at, "=GROUPBY([1,2,1],[10,20,30],SUM,0,0,,[TRUE,FALSE,TRUE])"),
        &[&[Value::number(1.0), Value::number(40.0)]],
    );
}

#[test]
fn r205_key_errors_propagate_and_value_errors_stay_with_their_group() {
    let (mut p, at) = page();
    assert_eq!(
        evaluate(&mut p, &at, "=GROUPBY([1,#N/A],[10,20],SUM,0,0)").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    let result = evaluate(&mut p, &at, "=GROUPBY([1,2],[10,#N/A],SUM,0,0)");
    number(&crate::ops::item(&result, 0, 1), 10.0);
    assert_eq!(
        crate::ops::item(&result, 1, 1).error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    let result = evaluate(&mut p, &at, "=GROUPBY([1,2],[10,\"20\"],SUM,0,0)");
    number(&crate::ops::item(&result, 0, 1), 10.0);
    assert_eq!(crate::ops::item(&result, 1, 1).error_kind(), Some(ErrorKind::Value));
}

#[test]
fn r205_container_answers_are_value_errors_at_their_own_positions() {
    let (mut p, at) = page();
    for callback in ["LAMBDA(part,part)", "LAMBDA(part,{7})"] {
        let result = evaluate(&mut p, &at, &format!("=GROUPBY([1,2],[10,20],{callback},0,0)"));
        assert_eq!(crate::ops::item(&result, 0, 1).error_kind(), Some(ErrorKind::Value));
        assert_eq!(crate::ops::item(&result, 1, 1).error_kind(), Some(ErrorKind::Value));
    }
}
