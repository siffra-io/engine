//! R151: a list literal, `=["Base", "Upside"]`, makes a List.
//! Array constants `{1,2;3,4}` stay as they were.

use super::arithmetic::{eval, shown};
use super::formulas::fixture;
use super::recalc::Sheet;
use crate::*;

/// The items of a List result, as text.
fn items(s: &mut Sheet, formula: &str) -> Vec<String> {
    match eval(s, formula).unwrap() {
        Value::List(list) => list.iter().map(|slot| shown(slot.value().unwrap())).collect(),
        other => panic!("{formula}: {other:?}"),
    }
}

#[test]
fn r151_a_list_literal_round_trips_tidily() {
    let mut f = fixture();
    for (typed, tidy) in [
        ("=[\"Base\", \"Upside\"]", "=[\"Base\", \"Upside\"]"),
        ("=[ 1 ,-2,TRUE , #n/a,\"a\"\"b\" ]", "=[1, -2, TRUE, #N/A, \"a\"\"b\"]"),
        ("=[7]", "=[7]"),
        ("=[]", "=[]"),
        ("=[ ]", "=[]"),
        // The array constant is unchanged.
        ("={1, 2; 3, 4}", "={1,2;3,4}"),
    ] {
        assert_eq!(f.round(typed), tidy, "{typed}");
    }
}

#[test]
fn r151_a_list_literal_makes_a_list_and_an_array_constant_still_an_array() {
    let mut s = Sheet::new();
    assert_eq!(items(&mut s, "=[\"Base\", \"Upside\"]"), ["Base", "Upside"]);
    assert_eq!(
        items(&mut s, "=[1, \"a\", FALSE, #DIV/0!]"),
        ["1", "a", "FALSE", "#DIV/0!"]
    );
    assert!(items(&mut s, "=[]").is_empty());
    // Lists work item by item, as every List does.
    assert_eq!(items(&mut s, "=[1, 2]+1"), ["2", "3"]);
    assert!(matches!(eval(&mut s, "={1,2}").unwrap(), Value::Array(_)));
}

#[test]
fn r151_a_list_literal_holds_constants_only() {
    // As an array literal does: no references, sums, calls, nested
    // lists or arrays, and no rows.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    for text in [
        "=[A1]",
        "=[1+1]",
        "=[TESTFN()]",
        "=[+1]",
        "=[1,,2]",
        "=[1,]",
        "=[,1]",
        "=[1",
        "=[1;2]",
        "=[[1]]",
        "=[{1}]",
        "=[1]]",
    ] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidFormula),
            "{text}"
        );
    }
}
