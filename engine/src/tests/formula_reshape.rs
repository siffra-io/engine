//! Contained selection, reshaping and typed ordering through the byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn numbers(value: Value, rows: usize, columns: usize, list: bool, expected: &[f64]) {
    assert_eq!(matches!(value, Value::List(_)), list, "{value:?}");
    assert_eq!(crate::ops::items(&value), (rows, columns));
    for (i, &n) in expected.iter().enumerate() {
        number(&crate::ops::item(&value, i / columns, i % columns), n);
    }
}

#[test]
fn reshape_functions_select_positions_and_keep_contained_kinds() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for (formula, r, c, list, expected) in [
        ("=SORT([3,1,2,1])", 4, 1, true, vec![1., 1., 2., 3.]),
        ("=SORT({3,30;1,10;2,20})", 3, 2, false, vec![1., 10., 2., 20., 3., 30.]),
        (
            "=SORT({3,1,2;30,10,20},1,-1,TRUE)",
            2,
            3,
            false,
            vec![3., 2., 1., 30., 20., 10.],
        ),
        ("=SORTBY([10,20,30],[2,1,3],-1)", 3, 1, true, vec![30., 10., 20.]),
        ("=UNIQUE([3,1,3,2,1])", 3, 1, true, vec![3., 1., 2.]),
        ("=UNIQUE({1,2;1,2;3,4})", 2, 2, false, vec![1., 2., 3., 4.]),
        ("=UNIQUE([3,1,3,2,1],FALSE,TRUE)", 1, 1, true, vec![2.]),
        ("=CHOOSEROWS([10,20,30],-1,1,1)", 3, 1, true, vec![30., 10., 10.]),
        (
            "=CHOOSECOLS({1,2,3;4,5,6},[-1,1,1])",
            2,
            3,
            false,
            vec![3., 1., 1., 6., 4., 4.],
        ),
        ("=CHOOSECOLS([10,20],-1)", 2, 1, true, vec![10., 20.]),
        ("=VSTACK([1,2],[3])", 3, 1, true, vec![1., 2., 3.]),
        ("=HSTACK([1,2],[3,4])", 2, 2, false, vec![1., 3., 2., 4.]),
        ("=TOCOL({1,2;3,4})", 4, 1, true, vec![1., 2., 3., 4.]),
        ("=TOCOL({1,2;3,4},0,TRUE)", 4, 1, true, vec![1., 3., 2., 4.]),
        ("=TOROW([1,2,3])", 1, 3, false, vec![1., 2., 3.]),
        ("=WRAPROWS([1,2,3,4],2)", 2, 2, false, vec![1., 2., 3., 4.]),
        ("=WRAPCOLS({1,2,3,4},2)", 2, 2, false, vec![1., 3., 2., 4.]),
        (
            "=EXPAND({1,2;3,4},3,3,9)",
            3,
            3,
            false,
            vec![1., 2., 9., 3., 4., 9., 9., 9., 9.],
        ),
        ("=SORT(UNIQUE([3,1,3,2]))", 3, 1, true, vec![1., 2., 3.]),
    ] {
        numbers(evaluate(&mut p, &at, formula), r, c, list, &expected);
    }
}

#[test]
fn reshape_padding_is_empty_and_skipped_errors_keep_their_positions() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for (formula, row, column) in [
        ("=HSTACK([1,2],[3])", 1, 1),
        ("=VSTACK({1,2},{3})", 1, 1),
        ("=WRAPROWS([1,2,3],2)", 1, 1),
        ("=WRAPCOLS([1,2,3],2)", 1, 1),
        ("=EXPAND([1,2],3,2)", 2, 1),
    ] {
        assert!(
            crate::ops::item(&evaluate(&mut p, &at, formula), row, column).is_empty(),
            "{formula}"
        );
    }
    numbers(
        evaluate(&mut p, &at, "=TOCOL({1,#N/A;2,#DIV/0!},2)"),
        2,
        1,
        true,
        &[1., 2.],
    );
    numbers(
        evaluate(&mut p, &at, "=WRAPROWS([1,2],2,SEQUENCE(1048577))"),
        1,
        2,
        false,
        &[1., 2.],
    );
    numbers(
        evaluate(&mut p, &at, "=EXPAND([1,2],2,1,SEQUENCE(1048577))"),
        2,
        1,
        false,
        &[1., 2.],
    );
    let v = evaluate(&mut p, &at, "=WRAPROWS([1,2,3],2,1/0)");
    assert_eq!(crate::ops::item(&v, 1, 1).error_kind(), Some(ErrorKind::Div0));
}

#[test]
fn reshape_settings_are_scalar_and_list_columns_cannot_repeat() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for formula in [
        "=SORT([1,2],[1])",
        "=SORT([1,2],1,TRUE)",
        "=SORT([1,2],1,1,1)",
        "=UNIQUE([1,2],0)",
        "=TOCOL([1,2],[0])",
        "=TOCOL([1,2],0,1)",
        "=WRAPROWS([1,2],[2])",
        "=WRAPROWS({1,2;3,4},2)",
        "=EXPAND([1,2],[3])",
        "=EXPAND([1,2],1)",
        "=CHOOSECOLS([1,2],1,1)",
        "=CHOOSEROWS([1,2],0)",
        "=CHOOSECOLS({1,2},3)",
        "=SORTBY([1,2],[1])",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    assert_eq!(
        evaluate(&mut p, &at, "=UNIQUE([1,1],FALSE,TRUE)").error_kind(),
        Some(ErrorKind::Calc)
    );
    assert_eq!(
        evaluate(&mut p, &at, "=WRAPCOLS([1,2],0)").error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r73_reshape_sort_is_stable_and_unique_is_typed_case_insensitive() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    numbers(
        evaluate(&mut p, &at, "=SORTBY([10,20,30,40],[1,1,2,1],1)"),
        4,
        1,
        true,
        &[10., 20., 40., 30.],
    );
    let input = [
        Value::number(5.0),
        Value::text("5"),
        Value::text("Straße"),
        Value::text("STRASSE"),
        Value::boolean(true),
        Value::text(""),
        Value::Empty,
        Value::Empty,
    ];
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: List::from_slots(input.into_iter().map(Slot::new)).unwrap().into(),
    }]);
    let result = evaluate(&mut p, &at, "=UNIQUE(A1)");
    let Value::List(list) = result else {
        panic!("{result:?}");
    };
    assert_eq!(list.len(), 6);
    number(list.get(0).and_then(Slot::value).unwrap(), 5.0);
    for (at, expected) in [(1, "5"), (2, "Straße"), (4, "")] {
        assert!(
            matches!(list.get(at).and_then(Slot::value), Some(Value::Literal(Literal::Text(s))) if &**s == expected)
        );
    }
    assert!(matches!(
        list.get(3).and_then(Slot::value),
        Some(Value::Literal(Literal::Boolean(true)))
    ));
    assert!(crate::ops::item(&Value::List(list), 5, 0).is_empty());
}
