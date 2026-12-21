//! R59/R136: math functions through the engine's byte request interface.

use super::wire::Page;
use crate::*;

pub(super) fn evaluate(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}

pub(super) fn number(value: &Value, expected: f64) {
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if *n == expected),
        "{value:?}, expected {expected}"
    );
}

#[test]
fn math_keeps_grid_number_limits_and_nonzero_tiny_divisors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=MOD(1e100,3)", 1.0),
        ("=MOD(1e13,1)", 0.0),
        ("=QUOTIENT(1,1e-308)", 1e308),
        // Independently checked with exact rational arithmetic on the IEEE inputs.
        ("=MOD(1,1e-308)", 3.198766609527795e-309),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for name in [
        "MROUND",
        "CEILING",
        "FLOOR",
        "CEILING.MATH",
        "FLOOR.MATH",
        "CEILING.PRECISE",
        "FLOOR.PRECISE",
        "ISO.CEILING",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(1e308,1e-308)")).error_kind(),
            Some(ErrorKind::Num)
        );
    }
}

#[test]
fn directed_rounding_keeps_nonzero_direction_when_division_underflows() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=CEILING(1e-308,1e308)", 1e308),
        ("=FLOOR(-1e-308,1e308)", -1e308),
        ("=CEILING(-1e-308,1e308)", 0.0),
        ("=FLOOR(1e-308,1e308)", 0.0),
        ("=CEILING(-1e-308,-1e308)", -1e308),
        ("=FLOOR(-1e-308,-1e308)", 0.0),
        ("=CEILING.MATH(-1e-308,1e308,1)", -1e308),
        ("=FLOOR.MATH(-1e-308,1e308,1)", 0.0),
        ("=CEILING.PRECISE(1e-308,1e308)", 1e308),
        ("=FLOOR.PRECISE(-1e-308,1e308)", -1e308),
        ("=ISO.CEILING(1e-308,1e308)", 1e308),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
}

#[test]
fn r59_abs_calculates_a_number_instead_of_returning_its_argument() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    number(&evaluate(&mut page, &at, "=ABS(-3.5)"), 3.5);
}

#[test]
fn r59_unary_math_matches_saved_numeric_cases_and_domains() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=SIGN(-0.5)", -1.0),
        ("=SIGN(0)", 0.0),
        ("=SIGN(2)", 1.0),
        ("=INT(-1.5)", -2.0),
        ("=INT(1.5)", 1.0),
        ("=EVEN(-0.5)", -2.0),
        ("=EVEN(0)", 0.0),
        ("=EVEN(3)", 4.0),
        ("=ODD(-2)", -3.0),
        ("=ODD(0)", 1.0),
        ("=ODD(1)", 1.0),
        ("=SQRT(4)", 2.0),
        ("=SQRT(0)", 0.0),
        ("=EXP(0)", 1.0),
        ("=LN(1)", 0.0),
        ("=LOG10(10)", 1.0),
        ("=PI()", std::f64::consts::PI),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for formula in ["=SQRT(-1)", "=LN(0)", "=LN(-1)", "=LOG10(0)", "=EXP(1000)"] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
}

#[test]
fn r59_binary_math_preserves_signs_defaults_and_domain_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=MOD(-3,2)", 1.0),
        ("=MOD(3,-2)", -1.0),
        ("=MOD(-3,-2)", -1.0),
        ("=QUOTIENT(-3,2)", -1.0),
        ("=QUOTIENT(3,-2)", -1.0),
        ("=POWER(-3,2)", 9.0),
        ("=POWER(0,2)", 0.0),
        ("=LOG(100)", 2.0),
        ("=LOG(8,2)", 3.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for (formula, kind) in [
        ("=MOD(1,0)", ErrorKind::Div0),
        ("=QUOTIENT(1,0)", ErrorKind::Div0),
        ("=POWER(0,0)", ErrorKind::Num),
        ("=POWER(0,-1)", ErrorKind::Div0),
        ("=POWER(-1,0.5)", ErrorKind::Num),
        ("=POWER(10,1000)", ErrorKind::Num),
        ("=LOG(0)", ErrorKind::Num),
        ("=LOG(10,1)", ErrorKind::Div0),
        ("=LOG(10,0)", ErrorKind::Num),
    ] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(kind), "{formula}");
    }
}

#[test]
fn r59_decimal_rounding_handles_ties_signs_and_extreme_places() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=ROUND(1.005,2)", 1.01),
        ("=ROUND(-1.005,2)", -1.01),
        ("=ROUND(2.675,2)", 2.68),
        ("=ROUND(9.995,2)", 10.0),
        ("=ROUND(1.0049999999999,2)", 1.0),
        ("=ROUND(1234,-2)", 1200.0),
        ("=ROUND(1.234,1.9)", 1.2),
        ("=ROUNDDOWN(-1.005,2)", -1.0),
        ("=ROUNDUP(-1.005,2)", -1.01),
        ("=TRUNC(-1.9)", -1.0),
        ("=TRUNC(1234,-2)", 1200.0),
        ("=ROUNDDOWN(1,-400)", 0.0),
        ("=ROUNDUP(1,-308)", 1e308),
        ("=ROUNDUP(1,400)", 1.0),
        ("=ROUND(1e20,20)", 1e20),
        ("=ROUND(1e-20,20)", 1e-20),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    assert_eq!(
        evaluate(&mut page, &at, "=ROUNDUP(1,-400)").error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r59_multiple_rounding_distinguishes_legacy_signs_and_math_modes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for (formula, expected) in [
        ("=MROUND(3,2)", 4.0),
        ("=MROUND(-3,-2)", -4.0),
        ("=MROUND(1,0)", 0.0),
        ("=CEILING(-3,2)", -2.0),
        ("=CEILING(-3,-2)", -4.0),
        ("=FLOOR(-3,2)", -4.0),
        ("=FLOOR(-3,-2)", -2.0),
        ("=CEILING.MATH(-3,-2)", -2.0),
        ("=CEILING.MATH(-3,2,1)", -4.0),
        ("=FLOOR.MATH(-3,-2)", -4.0),
        ("=FLOOR.MATH(-3,2,-1)", -2.0),
        ("=CEILING.PRECISE(-1.9)", -1.0),
        ("=ISO.CEILING(-1.9)", -1.0),
        ("=FLOOR.PRECISE(-1.9)", -2.0),
        ("=CEILING.MATH(3,,1)", 3.0),
        ("=CEILING.PRECISE(3,)", 3.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for (formula, kind) in [
        ("=MROUND(-3,2)", ErrorKind::Num),
        ("=CEILING(3,-2)", ErrorKind::Num),
        ("=FLOOR(3,-2)", ErrorKind::Num),
        ("=FLOOR(1,0)", ErrorKind::Div0),
    ] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(kind), "{formula}");
    }
}

#[test]
fn r136_numeric_transforms_reject_coercion_and_preserve_source_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let input = page.cell(block, 0, 0);
    let at = page.cell(block, 0, 1);
    let formulas = [
        "=ABS(A1)",
        "=SIGN(A1)",
        "=INT(A1)",
        "=EVEN(A1)",
        "=ODD(A1)",
        "=SQRT(A1)",
        "=EXP(A1)",
        "=LN(A1)",
        "=LOG10(A1)",
        "=MOD(A1,2)",
        "=QUOTIENT(A1,2)",
        "=POWER(A1,2)",
        "=LOG(A1,2)",
        "=ROUND(A1,2)",
        "=ROUNDUP(A1,2)",
        "=ROUNDDOWN(A1,2)",
        "=TRUNC(A1)",
        "=MROUND(A1,2)",
        "=CEILING(A1,2)",
        "=FLOOR(A1,2)",
        "=CEILING.MATH(A1)",
        "=FLOOR.MATH(A1)",
        "=CEILING.PRECISE(A1)",
        "=FLOOR.PRECISE(A1)",
        "=ISO.CEILING(A1)",
    ];
    for value in [
        Value::text("2"),
        Value::text(""),
        Value::boolean(true),
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value,
        }]);
        for formula in formulas {
            let value = evaluate(&mut page, &at, formula);
            let Value::Error(error) = value else {
                panic!("{formula}: {value:?}")
            };
            assert_eq!(error.kind, ErrorKind::Value, "{formula}");
            assert_eq!(error.origin.as_ref(), Some(&at));
            assert_eq!(error.reason.as_ref().unwrap().argument, 1);
        }
    }
    for &kind in ErrorKind::ALL {
        page.apply(vec![Operation::SetValue {
            at: input.clone(),
            value: Value::error_at(kind, &input),
        }]);
        for formula in formulas {
            let Value::Error(error) = evaluate(&mut page, &at, formula) else {
                panic!("{formula}")
            };
            assert_eq!(error.kind, kind);
            assert_eq!(error.origin.as_ref(), Some(&input));
        }
    }
}
