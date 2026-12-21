//! Finance through the normal byte request interface.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn close(value: Value, expected: f64) {
    let Value::Literal(Literal::Number(n)) = value else {
        panic!("{value:?}");
    };
    assert!(
        (n - expected).abs() <= 1e-11 * expected.abs().max(1.0),
        "{n} vs {expected}"
    );
}

#[test]
fn finance_keeps_typed_controls_and_contained_mapped_values() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    let Value::List(items) = evaluate(&mut page, &at, "=PMT([0,0.05],10,100)") else {
        panic!("expected List");
    };
    assert_eq!(items.len(), 2);
    number(items.get(0).and_then(Slot::value).unwrap(), -10.0);
    close(items.get(1).and_then(Slot::value).unwrap().clone(), -12.9504574965457);
    for formula in [
        "=PMT(.05,[10],100)",
        "=PMT(.05,10,100,0,TRUE)",
        "=PMT(.05,10,100,0,2)",
        "=VDB(1000,0,5,0,5,2,1)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    close(evaluate(&mut page, &at, "=PMT(1e-16,10,100)"), -10.0);
    close(
        evaluate(&mut page, &at, "=IPMT(.06,4,10,1000)+PPMT(.06,4,10,1000)"),
        -135.8679582203839,
    );
    close(evaluate(&mut page, &at, "=CUMPRINC(.1,10000,1000,1,10000,0)"), -1000.0);
}

#[test]
fn solver_finds_rates_and_keeps_guess_dependent_roots() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    for (formula, expected) in [
        ("=RATE(10,-10,100)", 0.0),
        ("=RATE(10,-5,100)", -0.109560293684683),
        ("=RATE(10,-15,100,0,0,-.999999)", 0.08144165646436566),
        ("=RATE(2,0,-100,144,0,10000)", 0.2),
        ("=IRR({-100;230;-132},.05)", 0.1),
        ("=IRR({-100;230;-132},.4)", 0.2),
        ("=IRR({-100;230;-132},-.999999)", 0.1),
        ("=IRR({-100;220;-121},-.999999)", 0.1),
        ("=IRR({-100;1},10000)", -0.99),
        ("=IRR({-100;10000},-.99)", 99.0),
        ("=IRR({-1e-300;0;1e300},1e250)", 1e300),
        ("=RATE(2,0,-1e-300,1e300)", 1e300),
    ] {
        close(evaluate(&mut page, &at, formula), expected);
    }
    assert_eq!(
        evaluate(&mut page, &at, "=IRR({-100;50;-100})").error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r88_dated_finance_pairs_actual_dates_before_skipping_empty() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[(0, 0, "-100"), (2, 0, "121")]);
    for (row, day) in [(0, 18000.0), (1, 18100.0), (2, 18730.0)] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(b, row, 1),
            value: Value::Literal(Literal::Date(day)),
        }]);
    }
    let at = page.cell(b, 0, 8);
    close(evaluate(&mut page, &at, "=XNPV(.1,A1:A3,B1:B3)"), 0.0);
    close(evaluate(&mut page, &at, "=XIRR(A1:A3,B1:B3)"), 0.1);
    assert_eq!(
        evaluate(&mut page, &at, "=XNPV(.1,{-100;121},{18000;18730})").error_kind(),
        Some(ErrorKind::Value)
    );
    assert_eq!(
        evaluate(&mut page, &at, "=XIRR(A1:A3,B1:B2)").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
}
