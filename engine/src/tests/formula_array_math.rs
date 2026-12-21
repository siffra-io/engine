//! Array math through the byte request interface.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn array(value: Value, rows: usize, columns: usize, expected: &[f64]) {
    let Value::Array(value) = value else {
        panic!("{value:?}");
    };
    assert_eq!((value.rows(), value.columns()), (rows, columns));
    for (index, &n) in expected.iter().enumerate() {
        let cell = value
            .get(index / columns, index % columns)
            .and_then(Slot::value)
            .unwrap();
        let Value::Literal(Literal::Number(actual)) = cell else {
            panic!("{cell:?}");
        };
        assert!((actual - n).abs() <= 1e-12, "{actual}, expected {n}");
    }
}

#[test]
fn r136_array_reductions_align_positions_and_preserve_types() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "1"), (2, 0, "3"), (0, 7, "=NOT(1)")]);
    let at = page.cell(block, 0, 9);
    for (formula, expected) in [
        ("=SUMPRODUCT([1,2,3],{4;5;6})", 32.0),
        ("=SUMPRODUCT(A1:A3,{5;6;7})", 26.0),
        ("=SUMPRODUCT(N({1;2}>1),{10;20})", 20.0),
        ("=SUMX2MY2(A1:A3,{4,5,6})", -42.0),
        ("=SUMX2PY2(A1:A3,{4,5,6})", 62.0),
        ("=SUMXMY2(A1:A3,{4,5,6})", 18.0),
        ("=PERCENTOF([1,2],{1,2;3,4})", 0.3),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for (formula, kind) in [
        ("=SUMPRODUCT({1,2},{3;4})", ErrorKind::Value),
        ("=SUMPRODUCT({TRUE;FALSE},{0;0})", ErrorKind::Value),
        ("=SUMX2MY2({1,2},{3;4;5})", ErrorKind::NotAvailable),
        ("=SUMX2PY2(A1:A3,{1;TRUE;3})", ErrorKind::Value),
        ("=SUMXMY2(B1:B3,{3;4;5})", ErrorKind::Div0),
        ("=PERCENTOF(1,0)", ErrorKind::Div0),
    ] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(kind), "{formula}");
    }
    let Value::Error(source) = evaluate(&mut page, &at, "=H1") else {
        panic!("source error");
    };
    for formula in ["=SUMPRODUCT(H1:H2,{0;0})", "=PERCENTOF(H1:H2,1)"] {
        let Value::Error(error) = evaluate(&mut page, &at, formula) else {
            panic!("{formula}");
        };
        assert_eq!(
            (error.kind, &error.origin, &error.reason),
            (source.kind, &source.origin, &source.reason)
        );
    }
}

#[test]
fn r84_matrix_results_are_contained_and_validate_shapes_and_cells() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[(0, 0, "1"), (2, 0, "3"), (0, 2, "=MMULT(MUNIT(2),{2,4;3,5})")],
    );
    let at = page.cell(block, 0, 9);
    array(evaluate(&mut page, &at, "=C1"), 2, 2, &[2., 4., 3., 5.]);
    assert!(evaluate(&mut page, &at, "=D1").is_empty());
    array(
        evaluate(&mut page, &at, "=MMULT([1,2,3],{4,5})"),
        3,
        2,
        &[4., 5., 8., 10., 12., 15.],
    );
    array(evaluate(&mut page, &at, "=MUNIT(2.9)"), 2, 2, &[1., 0., 0., 1.]);
    for formula in [
        "=MMULT(A1:A3,{4,5})",
        "=MMULT({1,2},{3,4})",
        "=MUNIT([2,3])",
        "=MUNIT(0.9)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
}

#[test]
fn frequency_and_series_keep_their_approved_result_shapes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "1"), (2, 0, "3")]);
    let at = page.cell(block, 0, 9);
    for (formula, expected) in [
        ("=FREQUENCY({0;1;2;3;4;5},[4,2,4,1])", vec![2., 1., 0., 2., 1.]),
        ("=FREQUENCY(A1:A3,{1;2})", vec![1., 0., 1.]),
        ("=FREQUENCY({1;2;3},B1:B3)", vec![3.]),
    ] {
        let Value::List(list) = evaluate(&mut page, &at, formula) else {
            panic!("{formula}");
        };
        assert_eq!(list.len(), expected.len());
        for (slot, n) in list.iter().zip(expected) {
            number(slot.value().unwrap(), n);
        }
    }
    let Value::List(list) = evaluate(&mut page, &at, "=SERIESSUM([2,3],0,1,[1,2,3])") else {
        panic!("series List");
    };
    for (slot, n) in list.iter().zip([17., 34.]) {
        number(slot.value().unwrap(), n);
    }
    assert_eq!(list.len(), 2);
    number(&evaluate(&mut page, &at, "=SERIESSUM(2,0,1,A1:A3)"), 7.);
    for formula in ["=FREQUENCY({1;2},{1;TRUE})", "=SERIESSUM(2,[0],1,[1,2])"] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
}

#[test]
fn pivoted_lu_preserves_small_pivots_and_rejects_cancellation_noise() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 9);
    for (formula, expected) in [
        ("=MDETERM({1,2,3;4,5,6;7,8,9})", 0.0),
        ("=MDETERM({0,2;3,4})", -6.0),
        ("=MDETERM({1,0;0,1e-20})", 1e-20),
        ("=MDETERM({1e100,1e100;0,1})", 1e100),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    let det = evaluate(
        &mut page,
        &at,
        "=MDETERM({1e200,0,0,0;0,1e200,0,0;0,0,1e-200,0;0,0,0,1e-200})",
    );
    assert!(
        matches!(det, Value::Literal(Literal::Number(n)) if (n - 1.0).abs() < 1e-12),
        "{det:?}"
    );
    assert_eq!(
        evaluate(&mut page, &at, "=MINVERSE({1,2,3;4,5,6;7,8,9})").error_kind(),
        Some(ErrorKind::Num)
    );
    array(
        evaluate(&mut page, &at, "=MINVERSE({1,0;0,1e-20})"),
        2,
        2,
        &[1., 0., 0., 1e20],
    );
    array(
        evaluate(
            &mut page,
            &at,
            "=MMULT({0,2,1;0,0,4;5,0,0},MINVERSE({0,2,1;0,0,4;5,0,0}))",
        ),
        3,
        3,
        &[1., 0., 0., 0., 1., 0., 0., 0., 1.],
    );
    for formula in ["=MDETERM({1,2})", "=MINVERSE([1,2])", "=MDETERM(A1:B2)"] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
}
