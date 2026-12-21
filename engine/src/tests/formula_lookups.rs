//! Real lookup names keep their own defaults and mode numbers.

use super::wire::Page;
use crate::*;

pub(super) fn value(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}

#[track_caller]
pub(super) fn number(page: &mut Page, at: &Address, text: &str, expected: f64) {
    let result = value(page, at, text);
    assert!(
        matches!(result, Value::Literal(Literal::Number(n)) if n == expected),
        "{text}: {result:?}"
    );
}

#[test]
fn names_defaults_and_legacy_mode_numbers_are_distinct() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, n) in [
        ("=XMATCH(20,{10;20;40})", 2.0),
        ("=MATCH(25,{10;20;40})", 2.0),
        ("=MATCH(25,{10;20;40},1)", 2.0),
        ("=XMATCH(25,{10;20;40},1)", 3.0),
        ("=XMATCH(25,{10;20;40},-1)", 2.0),
        ("=MATCH(25,{40;20;10},-1)", 1.0),
        ("=VLOOKUP(25,{10,100;20,200;40,400},2)", 200.0),
        ("=HLOOKUP(25,{10,20,40;100,200,400},2)", 200.0),
        ("=LOOKUP(25,{10;20;40},{100;200;400})", 200.0),
        ("=LOOKUP(25,{10,100;20,200;40,400})", 200.0),
        ("=LOOKUP(25,{10,20,40;100,200,400})", 200.0),
        ("=CHOOSE(2.9,10,20,30)", 20.0),
        ("=XLOOKUP(20,{10;20;40},{100;200;400})", 200.0),
        ("=XLOOKUP(25,{10;20;40},{100;200;400},99)", 99.0),
    ] {
        number(&mut page, &at, text, n);
    }
    for text in ["=XMATCH(25,{10;20;40})", "=XLOOKUP(25,{10;20;40},{100;200;400})"] {
        assert_eq!(
            value(&mut page, &at, text).error_kind(),
            Some(ErrorKind::NotAvailable),
            "{text}"
        );
    }
}

#[test]
fn r170_lookup_modes_use_shared_typed_search_and_direction() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, n) in [
        ("=XMATCH(20,{10;20;20;40},0,-1)", 3.0),
        ("=XMATCH(20,{10;20;20;40},0,2)", 2.0),
        ("=XMATCH(20,{40;20;20;10},0,-2)", 2.0),
        ("=XMATCH(3,{#N/A;3})", 2.0),
        ("=XMATCH(5,{\"5\";5})", 2.0),
        ("=XMATCH(\"B*\",{\"bee\";\"b*\"})", 2.0),
        ("=XMATCH(\"B*\",{\"bee\";\"b*\"},2)", 1.0),
        ("=MATCH(\"B*\",{\"bee\";\"b*\"},0)", 1.0),
        ("=VLOOKUP(\"B*\",{\"bee\",10;\"b*\",20},2,FALSE)", 10.0),
    ] {
        number(&mut page, &at, text, n);
    }
    for (text, kind) in [
        ("=XMATCH(\"b*\",{\"bee\"},2,2)", ErrorKind::Value),
        ("=XLOOKUP(2,{1;2;3},{10;20})", ErrorKind::Value),
        ("=VLOOKUP(2,{1,10;2,20},0,FALSE)", ErrorKind::Value),
        ("=VLOOKUP(2,{1,10;2,20},3,FALSE)", ErrorKind::Ref),
        ("=CHOOSE(0,10,20)", ErrorKind::Value),
    ] {
        assert_eq!(value(&mut page, &at, text).error_kind(), Some(kind), "{text}");
    }
}

#[test]
fn r89_lookup_fallback_and_choose_are_lazy_and_preserve_selected_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=1/0")]);
    let at = page.cell(block, 0, 8);
    number(&mut page, &at, "=XLOOKUP(2,{1;2},{10;20},SEQUENCE(1048577))", 20.0);
    number(&mut page, &at, "=CHOOSE(1,20,SEQUENCE(1048577))", 20.0);
    let Value::Error(source) = value(&mut page, &at, "=A1") else {
        panic!("error")
    };
    for text in [
        "=XLOOKUP(1,{1;2},A1:A2,99)",
        "=XLOOKUP(9,{1;2},{10;20},A1)",
        "=CHOOSE(2,10,A1)",
        "=XMATCH(A1,{1;2})",
    ] {
        let Value::Error(error) = value(&mut page, &at, text) else {
            panic!("{text}")
        };
        assert_eq!(error.kind, source.kind, "{text}");
        assert_eq!(error.origin, source.origin, "{text}");
        assert_eq!(error.reason, source.reason, "{text}");
    }
}
