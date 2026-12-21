//! Grapheme-aware typed text, scalar settings and explicit conversions.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn text_counts_and_slices_complete_user_perceived_characters() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, n) in [
        ("=LEN(\"👍🏽🇸🇪é👨‍👩‍👧‍👦\")", 4.0),
        ("=FIND(\"🇸🇪\",\"👍🏽🇸🇪x\")", 2.0),
        ("=SEARCH(\"?x\",\"👍🏽🇸🇪x\")", 2.0),
    ] {
        number(&evaluate(&mut p, &at, text), n);
    }
    for (text, expected) in [
        ("=LEFT(\"👍🏽🇸🇪x\",1)", "👍🏽"),
        ("=MID(\"👍🏽🇸🇪x\",2,1)", "🇸🇪"),
        ("=RIGHT(\"👍🏽🇸🇪x\",2)", "🇸🇪x"),
        ("=REPLACE(\"👍🏽🇸🇪x\",2,1,\"é\")", "👍🏽éx"),
    ] {
        assert!(
            matches!(evaluate(&mut p,&at,text),Value::Literal(Literal::Text(t))if t.as_ref()==expected),
            "{text}"
        );
    }
}

#[test]
fn text_types_and_join_rules_follow_the_contract() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for text in [
        "=LEN(123)",
        "=LEFT(TRUE)",
        "=MID(\"abc\",[1,2],1)",
        "=TEXTJOIN(\",\",1,[1,2])",
        "=TEXTBEFORE(\"a:b\",[\":\",\";\"])",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    for (text, expected) in [
        ("=CONCAT([1,TRUE,\"x\"])", "1TRUEx"),
        ("=TEXTJOIN(\",\",TRUE,[1,TRUE,\"x\"])", "1,TRUE,x"),
        ("=T(123)", ""),
        ("=VALUETOTEXT(123)", "123"),
    ] {
        assert!(
            matches!(evaluate(&mut p,&at,text),Value::Literal(Literal::Text(t))if t.as_ref()==expected),
            "{text}"
        );
    }
}
