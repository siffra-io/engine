//! R172/R173: lookup kind, stacked answers and lazy selection growth.
use super::formula_lookups::{number, value};
use super::wire::Page;
use crate::same::same_value;
use crate::*;

#[test]
fn r172_lookup_results_follow_keys_and_stack_only_aligned_array_keys() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, expected) in [
        ("=XLOOKUP([1,3],{1;2;3},{10;20;30})", "=[10,30]"),
        ("=XMATCH([3,1],{1;2;3})", "=[3,1]"),
        ("=MATCH({3,1}, {1;2;3},0)", "={3,1}"),
        ("=XLOOKUP({1;3},{1;2;3},{10,11;20,21;30,31})", "={10,11;30,31}"),
        ("=XLOOKUP({1,3},{1,2,3},{10,20,30;11,21,31})", "={10,30;11,31}"),
        ("=XLOOKUP({2},{1;2;3},{10,11;20,21;30,31})", "={20,21}"),
        ("=XLOOKUP(1,{1},{10;20})", "={10;20}"),
        ("=XLOOKUP(1,{1},{10,20})", "={10,20}"),
        ("=XLOOKUP({1;9},{1;2;3},{10,11;20,21;30,31},0)", "={10,11;0,0}"),
        ("=XLOOKUP([], {1;2},{10;20})", "=[]"),
        ("=VLOOKUP([1,3],{1,10;2,20;3,30},2,FALSE)", "=[10,30]"),
        ("=LOOKUP([1,3],{1;2;3},{10;20;30})", "=[10,30]"),
    ] {
        let result = value(&mut page, &at, text);
        let expected = value(&mut page, &at, expected);
        assert!(
            same_value(&result, &expected),
            "{text}: {result:?}, expected {expected:?}"
        );
    }
    let Value::List(rows) = value(&mut page, &at, "=XLOOKUP([1,3],{1;2;3},{10,11;20,21;30,31})") else {
        panic!("List of rows")
    };
    assert_eq!(rows.len(), 2);
    for (index, text) in ["={10,11}", "={30,31}"].iter().enumerate() {
        assert!(same_value(
            rows.get(index).and_then(Slot::value).unwrap(),
            &value(&mut page, &at, text)
        ));
    }
    let Value::List(fallback) = value(&mut page, &at, "=XLOOKUP([1,9],{1;2;3},{10;20;30},[7,8])") else {
        panic!("List fallback")
    };
    assert!(matches!(
        fallback.get(0).and_then(Slot::value),
        Some(Value::Literal(Literal::Number(10.0)))
    ));
    assert!(same_value(
        fallback.get(1).and_then(Slot::value).unwrap(),
        &value(&mut page, &at, "=[7,8]")
    ));
    for text in [
        "=XLOOKUP({1,3},{1;2;3},{10,11;20,21;30,31})",
        "=XLOOKUP({1,2;2,1},{1;2},{10,11;20,21})",
        "=VLOOKUP(1,{1,10;2,20},{1,2},FALSE)",
        "=XMATCH(1,{1;2},{0,1})",
        "=VLOOKUP(1,{1,10;2,20},2,0)",
    ] {
        assert_eq!(
            value(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r173_if_and_choose_grow_using_only_selected_branches() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, expected) in [
        ("=IF({TRUE;FALSE},{1,2},{3,4})", "={1,2;3,4}"),
        ("=CHOOSE({1;2},{1,2},{3,4})", "={1,2;3,4}"),
        ("=IF([TRUE,FALSE],[1,2,3],[4,5])", "=[1,5,#N/A]"),
        ("=CHOOSE([1,2],[10,11],[20,21])", "=[10,21]"),
        ("=CHOOSE([1,1],5,SEQUENCE(1048577))", "=[5,5]"),
        ("=IF({TRUE;TRUE},7,{1,2,3})", "={7;7}"),
        ("=CHOOSE(2,10,[20,30])", "=[20,30]"),
    ] {
        let result = value(&mut page, &at, text);
        let expected = value(&mut page, &at, expected);
        assert!(
            same_value(&result, &expected),
            "{text}: {result:?}, expected {expected:?}"
        );
    }
    number(&mut page, &at, "=CHOOSE(1,7,SEQUENCE(1048577))", 7.0);
}
