//! R136 and FORMULAS.md: everyday statistics through the byte API.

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

fn expect_number(page: &mut Page, at: &Address, text: &str, expected: f64) {
    let value = evaluate(page, at, text);
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if (n-expected).abs() <= 1e-12 * expected.abs().max(1.0)),
        "{text}: {value:?}, expected {expected}"
    );
}

#[test]
fn r136_statistics_reduce_numeric_data_and_ignore_only_empty_items() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "2"), (1, 0, "4")]);
    let at = page.cell(block, 0, 3);
    for (text, expected) in [
        ("=AVERAGE([2,4],[6,8])", 5.0),
        ("=AVERAGE(A:A)", 3.0),
        ("=MIN([2,4],-3)", -3.0),
        ("=MAX({2,4;6,8},10)", 10.0),
        ("=MIN(A3:A4)", 0.0),
        ("=MAX(A3:A4)", 0.0),
    ] {
        expect_number(&mut page, &at, text, expected);
    }
    assert_eq!(
        evaluate(&mut page, &at, "=AVERAGE(A3:A4)").error_kind(),
        Some(ErrorKind::Div0)
    );
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 2, 0),
        value: List::from_slots([Slot::new(List::new().into())]).unwrap().into(),
    }]);
    for name in ["AVERAGE", "MIN", "MAX"] {
        for args in ["[1,TRUE,3]", "[1,\"2\",3]", "A3", "Sheet.data"] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}({args})")).error_kind(),
                Some(ErrorKind::Value)
            );
        }
    }
}

#[test]
fn r89_statistics_distinguish_population_sample_and_empty_domains() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    for (name, expected) in [
        ("AVEDEV", 1.5),
        ("DEVSQ", 32.0),
        ("VAR.P", 4.0),
        ("VAR.S", 32.0 / 7.0),
        ("STDEV.P", 2.0),
        ("STDEV.S", 2.138089935299395),
    ] {
        expect_number(&mut page, &at, &format!("={name}([2,4,4,4,5,5,7,9])"), expected);
    }
    for name in ["AVEDEV", "DEVSQ", "VAR.P", "STDEV.P"] {
        expect_number(&mut page, &at, &format!("={name}(3)"), 0.0);
    }
    for name in ["VAR.S", "STDEV.S", "VAR.P", "STDEV.P"] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(A1:A3)")).error_kind(),
            Some(ErrorKind::Div0)
        );
    }
    for name in ["AVEDEV", "DEVSQ"] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(A1:A3)")).error_kind(),
            Some(ErrorKind::Num)
        );
    }
    assert_eq!(
        evaluate(&mut page, &at, "=VAR.S(3)").error_kind(),
        Some(ErrorKind::Div0)
    );
    expect_number(
        &mut page,
        &at,
        "=VAR.P(1000000000000001,1000000000000002,1000000000000003)",
        2.0 / 3.0,
    );
}

#[test]
fn r89_order_statistics_keep_scalar_controls_and_captured_rank_rounding() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    for (text, expected) in [
        ("=MEDIAN([9,1,7,3])", 5.0),
        ("=MEDIAN(9,1,7)", 7.0),
        ("=LARGE([4,1,3,2],1.5)", 3.0),
        ("=SMALL([4,1,3,2],1.5)", 1.0),
        ("=TRIMMEAN([1,2,3,4,100],0.4)", 3.0),
    ] {
        expect_number(&mut page, &at, text, expected);
    }
    for text in [
        "=LARGE([1,2],0.5)",
        "=SMALL([1,2],3)",
        "=TRIMMEAN([1,2],1)",
        "=MEDIAN(A1:A2)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Num),
            "{text}"
        );
    }
    for name in ["LARGE", "SMALL", "TRIMMEAN"] {
        for control in ["[1,2]", "{1,2}", "TRUE", "\"1\""] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}([1,2,3],{control})")).error_kind(),
                Some(ErrorKind::Value)
            );
        }
    }
}

#[test]
fn r89_positive_means_validate_domains_and_avoid_product_overflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    expect_number(&mut page, &at, "=GEOMEAN([1,4,16])", 4.0);
    expect_number(&mut page, &at, "=GEOMEAN(1e300,1e300)", 1e300);
    expect_number(&mut page, &at, "=HARMEAN([1,2,4])", 12.0 / 7.0);
    for name in ["GEOMEAN", "HARMEAN"] {
        for data in ["[1,0,3]", "[-1,2,3]"] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}({data})")).error_kind(),
                Some(ErrorKind::Num)
            );
        }
    }
    assert_eq!(
        evaluate(&mut page, &at, "=GEOMEAN(A1:A3)").error_kind(),
        Some(ErrorKind::Num)
    );
    assert_eq!(
        evaluate(&mut page, &at, "=HARMEAN(A1:A3)").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
}

#[test]
fn r89_means_return_finite_numbers_when_only_the_unscaled_sum_overflows() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    for text in ["=AVERAGE(1e308,1e308)", "=TRIMMEAN([1e308,1e308],0)"] {
        expect_number(&mut page, &at, text, 1e308);
    }
    expect_number(&mut page, &at, "=AVERAGE(1e308,1e308,-1e308,-1e308)", 0.0);
}

#[test]
fn r89_median_rounds_adjacent_subnormal_midpoints_without_intermediate_underflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    let value = evaluate(&mut page, &at, "=MEDIAN(5e-324,1e-323)");
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if n.to_bits() == 2),
        "{value:?}"
    );
}

#[test]
fn counters_classify_values_consistently_without_coercion_or_error_propagation() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[(0, 0, "1"), (1, 0, "=\"\""), (2, 0, "=1/0"), (4, 0, "=IF(TRUE,,0)")],
    );
    let at = page.cell(block, 0, 3);
    for (text, expected) in [
        ("=COUNT(1,TRUE,\"2\",1/0)", 1.0),
        ("=COUNTA(1,TRUE,\"\",1/0)", 4.0),
        ("=COUNT(A1:A6)", 1.0),
        ("=COUNTA(A1:A6)", 3.0),
        ("=COUNTBLANK(A1:A6)", 3.0),
        ("=COUNTBLANK(\"\")", 0.0),
        ("=COUNTBLANK(1/0)", 0.0),
        ("=COUNTBLANK(IF(TRUE,,0))", 1.0),
        ("=COUNTBLANK(A:A)", 1048573.0),
        ("=COUNT([1,TRUE,\"2\"],[3,4])", 3.0),
        ("=COUNTA([1,TRUE,\"\"])", 3.0),
    ] {
        expect_number(&mut page, &at, text, expected);
    }
    for name in ["COUNT", "COUNTA", "COUNTBLANK"] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(Sheet.data)")).error_kind(),
            Some(ErrorKind::Value)
        );
    }
}
