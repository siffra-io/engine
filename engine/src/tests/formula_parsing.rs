//! R208: explicit, locale-free Text parsers through the production byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r208_numeric_text_is_explicit_and_percent_scales_before_overflow() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, expected) in [
        ("=VALUE(\"1,234.5\")", 1234.5),
        ("=VALUE(\"-.5\")", -0.5),
        ("=VALUE(\"1.25e2%\")", 1.25),
        ("=VALUE(\"1e310%\")", 1e308),
        ("=VALUE(\"00,000\")", 0.0),
        ("=NUMBERVALUE(\"1.234,5\",\",\",\".\")", 1234.5),
        ("=NUMBERVALUE(\"1_234.5\",\".\",\"_\")", 1234.5),
        ("=NUMBERVALUE(\"+12\",\"+\",\"_\")", 0.12),
        ("=NUMBERVALUE(\"-12\",\"-\",\"_\")", 0.12),
        ("=NUMBERVALUE(\"12%\",\"%\",\"_\")", 12.0),
        ("=NUMBERVALUE(\"12%\",\".\",\"%\")", 12.0),
        ("=NUMBERVALUE(\" 5\",\" \",\"_\")", 0.5),
    ] {
        number(&evaluate(&mut p, &at, text), expected);
    }
    for text in [
        "=VALUE(12)",
        "=VALUE(TRUE)",
        "=VALUE(DATE(2024,1,1))",
        "=VALUE(\"$12\")",
        "=VALUE(\"2026-11-08\")",
        "=VALUE(\"NaN\")",
        "=VALUE(\"1e309\")",
        "=VALUE(\"1e\")",
        "=VALUE(\"5%%\")",
        "=NUMBERVALUE(\"1\",{\".\",\",\"},\",\")",
        "=NUMBERVALUE(\"1\",\".\",TRUE)",
        "=NUMBERVALUE(\"1,234.5\",,)",
        "=NUMBERVALUE(\"1\",\".\",\"\")",
        "=VALUE(\"5 %\")",
        "=VALUE(\"12,34\")",
        "=VALUE(\"1,,2\")",
        "=VALUE(\"1234,567\")",
        "=VALUE(\"1,2345\")",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r208_iso_dates_are_native_gregorian_dates_including_literal_early_years() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, expected) in [
        ("1970-01-01", 0.0),
        ("0001-01-01", -719_162.0),
        ("2000-02-29", 11_016.0),
        ("9999-12-31", 2_932_896.0),
    ] {
        assert!(
            matches!(evaluate(&mut p, &at, &format!("=DATEVALUE(\"{text}\")")),
            Value::Literal(Literal::Date(day)) if day == expected),
            "{text}"
        );
    }
    for text in [
        "1900-02-29",
        "2026-04-31",
        "0000-01-01",
        "10000-01-01",
        "2026-1-2",
        "8/11/2026",
        "2026-11-08T12:30:00",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, &format!("=DATEVALUE(\"{text}\")")).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r208_times_use_the_declared_clock_grammar_and_native_milliseconds() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, expected) in [("00:00", 0.0), ("12:30", 45_000_000.0), ("23:59:59", 86_399_000.0)] {
        assert!(
            matches!(evaluate(&mut p, &at, &format!("=TIMEVALUE(\"{text}\")")),
            Value::Literal(Literal::Time(ms)) if ms == expected),
            "{text}"
        );
    }
    for text in [
        "24:00",
        "12:60",
        "12:00:60",
        "12:30 PM",
        "12:30:00Z",
        "2026-11-08 12:30",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, &format!("=TIMEVALUE(\"{text}\")")).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r208_deferred_format_functions_report_unavailability_instead_of_echoing_inputs() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    // TEXT and FIXED are built (R238); DOLLAR waits for a workbook currency.
    for text in ["=DOLLAR(12,2)", "=DOLLAR(#DIV/0!)"] {
        let Value::Error(error) = evaluate(&mut p, &at, text) else {
            panic!("{text}");
        };
        assert_eq!(error.kind, ErrorKind::NotAvailable);
        assert_eq!(error.reason.as_ref().unwrap().code.as_ref(), "not_available_yet");
    }
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 0),
        text: "=DOLLAR(A1,0)".into(),
    }]);
    let Value::Error(error) = evaluate(&mut p, &at, "=A1") else {
        panic!("unavailable self input");
    };
    assert_eq!(error.kind, ErrorKind::NotAvailable);
    assert_eq!(error.reason.as_ref().unwrap().code.as_ref(), "not_available_yet");
}
