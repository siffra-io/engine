//! (R233) and (R234): the engine QA run's three answers.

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

fn literal(page: &mut Page, at: &Address, text: &str) -> Literal {
    match evaluate(page, at, text) {
        Value::Literal(literal) => literal,
        other => panic!("{text}: {other:?}"),
    }
}

fn dated() -> (Page, Address) {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "=DATE(2026,3,1)"),
            (1, 0, "=DATE(2026,1,5)"),
            (2, 0, "=DATE(2026,12,20)"),
            (0, 1, "7"),
            (1, 1, "note"),
            (0, 2, "=TIME(12,30,0)"),
        ],
    );
    let at = page.cell(block, 0, 5);
    (page, at)
}

#[test]
fn min_and_max_of_dates_answer_a_date() {
    let (mut page, at) = dated();
    let first = literal(&mut page, &at, "=DATE(2026,1,5)");
    let last = literal(&mut page, &at, "=DATE(2026,12,20)");
    assert!(matches!(first, Literal::Date(_)), "{first:?}");
    for (text, expected) in [
        ("=MIN(A1:A3)", &first),
        ("=MAX(A1:A3)", &last),
        ("=MIN(A:A)", &first),
        ("=MAX(DATE(2026,1,5),DATE(2026,12,20))", &last),
        ("=MIN(A1:A2,DATE(2026,12,20))", &first),
        ("=MAX(A1)", &literal(&mut page, &at, "=DATE(2026,3,1)")),
    ] {
        assert_eq!(&literal(&mut page, &at, text), expected, "{text}");
    }
}

#[test]
fn dates_and_numbers_together_have_no_least_or_most() {
    let (mut page, at) = dated();
    for text in ["=MIN(A1:B1)", "=MAX(A1:A3,7)", "=MAX(7,A1)"] {
        match evaluate(&mut page, &at, text) {
            Value::Error(error) => {
                assert_eq!(error.kind, ErrorKind::Value, "{text}");
                assert_eq!(
                    error.reason.as_ref().map(|r| r.code.to_string()),
                    Some("mixed_kinds".to_string()),
                    "{text}"
                );
            }
            other => panic!("{text}: {other:?}"),
        }
    }
}

#[test]
fn only_dates_are_taken_and_only_by_min_max_and_count() {
    let (mut page, at) = dated();
    // Times, text and AVERAGE are as before (R136).
    for text in [
        "=MIN(C1)",
        "=MAX(A1:A3,C1)",
        "=MIN(B2)",
        "=AVERAGE(A1:A3)",
        "=SUM(A1:A3)",
    ] {
        match evaluate(&mut page, &at, text) {
            Value::Error(error) => assert_eq!(error.kind, ErrorKind::Value, "{text}"),
            other => panic!("{text}: {other:?}"),
        }
    }
}

#[test]
fn count_counts_dates_with_numbers() {
    let (mut page, at) = dated();
    for (text, expected) in [
        ("=COUNT(A1:A3)", 3.0),
        ("=COUNT(A:A)", 3.0),
        ("=COUNT(A1:B3)", 4.0),
        ("=COUNT(DATE(2026,1,5),2)", 2.0),
        // A time and text still aren't counted; COUNTA is as before.
        ("=COUNT(B2,C1)", 0.0),
        ("=COUNTA(A1:C3)", 6.0),
    ] {
        assert_eq!(literal(&mut page, &at, text), Literal::Number(expected), "{text}");
    }
}

#[test]
fn r233_a_time_plus_a_time_is_a_time() {
    let (mut page, at) = dated();
    for (text, same) in [
        ("=C1+TIME(1,0,0)", "=TIME(13,30,0)"),
        ("=TIME(1,0,0)+C1", "=TIME(13,30,0)"),
        // It wraps at midnight, as a time plus a duration does.
        ("=C1+TIME(12,0,0)", "=TIME(0,30,0)"),
        ("=TIME(23,0,0)+TIME(2,0,0)", "=TIME(1,0,0)"),
    ] {
        let expected = literal(&mut page, &at, same);
        assert!(matches!(expected, Literal::Time(_)), "{same}: {expected:?}");
        assert_eq!(literal(&mut page, &at, text), expected, "{text}");
    }
    // Only plus: the rest of the date maths table stands (R86).
    for text in ["=C1-TIME(1,0,0)", "=C1*TIME(1,0,0)", "=C1+A1", "=C1+1"] {
        match evaluate(&mut page, &at, text) {
            Value::Error(error) => assert_eq!(error.kind, ErrorKind::Value, "{text}"),
            other => panic!("{text}: {other:?}"),
        }
    }
}

#[test]
fn r234_numbers_compare_by_15_significant_digits() {
    let (mut page, at) = dated();
    for (text, expected) in [
        ("=0.1+0.2=0.3", true),
        ("=0.1+0.2<>0.3", false),
        ("=0.1+0.2>0.3", false),
        ("=0.1+0.2>=0.3", true),
        ("=0.3<0.1+0.2", false),
        ("=0.3<=0.1+0.2", true),
        ("=-0.3=-(0.1+0.2)", true),
        ("=1.1*3=3.3", true),
        // The 16th digit isn't seen; the 15th is.
        ("=1=1.000000000000001", true),
        ("=1<1.000000000000001", false),
        ("=1=1.00000000000001", false),
        ("=1<1.00000000000001", true),
        ("=123456789012345.6=123456789012345.7", true),
        ("=123456789012345=123456789012346", false),
        // Small numbers are still themselves: digits count from the first.
        ("=0=1E-300", false),
        ("=1E-300<2E-300", true),
        ("=1E-20=1.000000000000001E-20", true),
        ("=B1=7", true),
        ("=B1>6.999999999999999", false),
        ("=B1>6.99999999999999", true),
        // Empty is still 0.
        ("=B9=0", true),
    ] {
        assert_eq!(literal(&mut page, &at, text), Literal::Boolean(expected), "{text}");
    }
}

#[test]
fn r234_compare_numbers_orders_like_the_numbers_when_they_are_apart() {
    use std::cmp::Ordering;
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..20_000 {
        let a = (next() as i64 as f64) / 1e6 * 10f64.powi((next() % 40) as i32 - 20);
        let b = (next() as i64 as f64) / 1e6 * 10f64.powi((next() % 40) as i32 - 20);
        assert_eq!(Some(crate::ops::compare_numbers(a, b)), a.partial_cmp(&b), "{a} {b}");
        assert_eq!(crate::ops::compare_numbers(a, a), Ordering::Equal);
        // Next to itself: equal, or in the numbers' own order; never reversed.
        let near = f64::from_bits(a.to_bits() + 1);
        let got = crate::ops::compare_numbers(a, near);
        assert!(got == Ordering::Equal || Some(got) == a.partial_cmp(&near), "{a}");
        assert_eq!(
            crate::ops::compare_numbers(a * 2.0, a),
            (a * 2.0).partial_cmp(&a).unwrap()
        );
    }
}
