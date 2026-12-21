//! R136/R141/R172: types, selected nested values, fallbacks and metadata.
use super::formula_lookups::{number, value};
use super::wire::Page;
use crate::same::same_value;
use crate::*;

#[test]
fn r172_lookup_keeps_selected_values_whole_and_nested_keys_fail_at_their_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let mut object = Object::new();
    object.set("price", Slot::new(Value::number(10.0))).unwrap();
    let selected: Value = object.into();
    let list: Value = List::from_slots([Slot::new(selected.clone()), Slot::new(Value::number(20.0))])
        .unwrap()
        .into();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: list,
    }]);
    assert!(same_value(&value(&mut page, &at, "=XLOOKUP(1,[1,2],A1)"), &selected));
    let key: Value = List::from_slots([Slot::new(Value::number(2.0)), Slot::new(selected)])
        .unwrap()
        .into();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 1),
        value: key,
    }]);
    let Value::List(result) = value(&mut page, &at, "=XLOOKUP(B1,[1,2],A1)") else {
        panic!("List")
    };
    assert!(matches!(
        result.get(0).and_then(Slot::value),
        Some(Value::Literal(Literal::Number(20.0)))
    ));
    let error = result.get(1).and_then(Slot::value).unwrap();
    assert_eq!(error.error_kind(), Some(ErrorKind::Value));
    let Value::Error(error) = error else { panic!("error") };
    assert_eq!(error.origin, Some(at));
    assert_eq!(error.reason.as_ref().unwrap().code.as_ref(), "expected_scalar_key");
}

#[test]
fn r136_lookup_controls_reject_non_numbers_and_switches_reject_numbers() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for invalid in [
        Value::text("2"),
        Value::boolean(true),
        Value::Literal(Literal::Date(2.0)),
        Value::Literal(Literal::Time(2.0)),
        Value::Literal(Literal::DateTime(2.0)),
        Value::Literal(Literal::Duration(2.0)),
        Object::new().into(),
        Table::new(&["x"]).unwrap().into(),
        List::new().into(),
        Array::new(1, 1).unwrap().into(),
    ] {
        let iterable = matches!(invalid, Value::List(_) | Value::Array(_));
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: invalid,
        }]);
        for text in [
            "=CHOOSE(A1,10,20)",
            "=VLOOKUP(1,{1,10;2,20},A1,FALSE)",
            "=XMATCH(1,[1,2],A1)",
            "=MATCH(1,[1,2],A1)",
        ] {
            if iterable && text.starts_with("=CHOOSE") {
                continue;
            }
            assert_eq!(
                value(&mut page, &at, text).error_kind(),
                Some(ErrorKind::Value),
                "{text}"
            );
        }
    }
    for text in [
        "=VLOOKUP(1,{1,10},2,0)",
        "=HLOOKUP(1,{1;10},2,1)",
        "=XMATCH(1,[1,2],TRUE)",
        "=XLOOKUP(1,[1,2],[10,20],,0,FALSE)",
    ] {
        assert_eq!(
            value(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    number(&mut page, &at, "=VLOOKUP(1,{1,10},2,FALSE)", 10.0);
}

#[test]
fn r172_stacked_fallbacks_align_without_affecting_other_keys() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, expected) in [
        (
            "=XLOOKUP({1;9},{1;2},{10,11,12;20,21,22},{7,8})",
            "={10,11,12;7,8,#N/A}",
        ),
        ("=XLOOKUP({1;9},{1;2},{10,11;20,21},{7;8})", "={10,11;#VALUE!,#VALUE!}"),
        ("=XLOOKUP({1,9},{1,2},{10,20;11,21},{7;8})", "={10,7;11,8}"),
        ("=XLOOKUP({1;9},{1;2},{10,11;20,21})", "={10,11;#N/A,#N/A}"),
        (
            "=XLOOKUP({#DIV/0!;1},{1;2},{10,11;20,21},99)",
            "={#DIV/0!,#DIV/0!;10,11}",
        ),
    ] {
        let result = value(&mut page, &at, text);
        let expected = value(&mut page, &at, expected);
        let (Value::Array(actual), Value::Array(expected)) = (&result, &expected) else {
            panic!("{text}")
        };
        assert_eq!((actual.rows(), actual.columns()), (expected.rows(), expected.columns()));
        for row in 0..actual.rows() {
            for column in 0..actual.columns() {
                let a = actual.get(row, column).and_then(Slot::value).unwrap();
                let b = expected.get(row, column).and_then(Slot::value).unwrap();
                if b.error_kind().is_some() {
                    assert_eq!(a.error_kind(), b.error_kind(), "{text}");
                } else {
                    assert!(same_value(a, b), "{text}: {result:?}");
                }
            }
        }
    }
}

#[test]
fn r172_singleton_and_empty_array_keys_keep_their_kind_and_empty_dimensions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for dimensions in [(0, 3), (3, 0)] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: Array::new(dimensions.0, dimensions.1).unwrap().into(),
        }]);
        for text in [
            "=XLOOKUP(A1,[1,2],{10,11;20,21})",
            "=XMATCH(A1,[1,2])",
            "=CHOOSE(A1,10,20)",
            "=IF(A1,10,20)",
        ] {
            let Value::Array(result) = value(&mut page, &at, text) else {
                panic!("Array: {text}")
            };
            assert_eq!((result.rows(), result.columns()), dimensions, "{text}");
        }
    }
    let Value::Array(result) = value(&mut page, &at, "=XLOOKUP({1},[1,2],[10,20])") else {
        panic!("singleton")
    };
    assert_eq!((result.rows(), result.columns()), (1, 1));
}
