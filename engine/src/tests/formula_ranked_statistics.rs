//! The query maps; datasets stay whole and controls stay scalar.
use super::formula_math::evaluate;
fn number(value: &crate::Value, n: f64) {
    assert!(
        matches!(value,crate::Value::Literal(crate::Literal::Number(actual)) if (*actual-n).abs()<=1e-12*n.abs().max(1.0)),
        "{value:?}, expected {n}"
    );
}
use super::wire::Page;
use crate::*;

#[test]
fn rank_percentile_and_mode_examples() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, n) in [
        ("=RANK.EQ(2,[3,2,2,1])", 2.0),
        ("=RANK.AVG(2,[3,2,2,1])", 2.5),
        ("=RANK.EQ(1,[1,2,3],0.5)", 1.0),
        ("=PERCENTILE.INC([1,2,3,4],0.25)", 1.75),
        ("=PERCENTILE.EXC([1,2,3,4],0.25)", 1.25),
        ("=QUARTILE.EXC([1,2,3,4],1.9)", 1.25),
        ("=PERCENTRANK.INC([1,2,2,3],2.5)", 0.833),
        ("=PERCENTRANK.EXC([1,2,2,3],2)", 0.4),
        ("=MODE.SNGL([3,1,1],3,2)", 3.0),
        ("=KURT([1,2,3,4])", -1.2),
        ("=SKEW([1,2,3,4])", 0.0),
        ("=SKEW.P([1,2,3,4])", 0.0),
    ] {
        number(&evaluate(&mut p, &at, text), n);
    }
    let Value::List(modes) = evaluate(&mut p, &at, "=MODE.MULT([3,1,1],3,2)") else {
        panic!("List")
    };
    assert_eq!(modes.len(), 2);
    number(modes.get(0).and_then(Slot::value).unwrap(), 3.0);
    number(modes.get(1).and_then(Slot::value).unwrap(), 1.0);
}

#[test]
fn paired_statistics_keep_positions_and_accept_different_orientations() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, n) in [
        ("=CORREL([3,5,7],{1,2,3})", 1.0),
        ("=PEARSON([3,5,7],{1,2,3})", 1.0),
        ("=RSQ([3,5,7],{1,2,3})", 1.0),
        ("=SLOPE([3,5,7],{1,2,3})", 2.0),
        ("=INTERCEPT([3,5,7],{1,2,3})", 1.0),
        ("=STEYX([3,5,7],{1,2,3})", 0.0),
        ("=COVARIANCE.P([3,5,7],{1,2,3})", 4.0 / 3.0),
        ("=COVARIANCE.S([3,5,7],{1,2,3})", 2.0),
        ("=FORECAST.LINEAR(4,[3,5,7],{1,2,3})", 9.0),
        ("=STANDARDIZE(5,3,2)", 1.0),
    ] {
        number(&evaluate(&mut p, &at, text), n);
    }
    for name in [
        "CORREL",
        "PEARSON",
        "RSQ",
        "SLOPE",
        "INTERCEPT",
        "STEYX",
        "COVARIANCE.P",
        "COVARIANCE.S",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, &format!("={name}([1,2],[1,2,3])")).error_kind(),
            Some(ErrorKind::NotAvailable),
            "{name}"
        );
    }
}
