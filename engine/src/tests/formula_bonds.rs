//! R214: independently derived cash flows, typed controls and schedule boundaries.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn close(value: Value, expected: f64) {
    let Value::Literal(Literal::Number(n)) = value else {
        panic!("{value:?}")
    };
    assert!(
        (n - expected).abs() <= 2e-11 * expected.abs().max(1.0),
        "{n} vs {expected}"
    );
}

#[test]
fn r214_regular_bonds_match_present_values_and_inverse_yields() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    // Two annual coupons, exactly on the coupon boundary.
    let price = 5.0 / 1.06 + 105.0 / 1.06_f64.powi(2);
    close(
        evaluate(&mut page, &at, "=PRICE(DATE(2024,1,1),DATE(2026,1,1),.05,.06,100,1)"),
        price,
    );
    close(
        evaluate(
            &mut page,
            &at,
            "=YIELD(DATE(2024,1,1),DATE(2026,1,1),.05,PRICE(DATE(2024,1,1),DATE(2026,1,1),.05,.06,100,1),100,1)",
        ),
        0.06,
    );
    let duration = (5.0 / 1.06 + 2.0 * 105.0 / 1.06_f64.powi(2)) / price;
    close(
        evaluate(&mut page, &at, "=DURATION(DATE(2024,1,1),DATE(2026,1,1),.05,.06,1)"),
        duration,
    );
    close(
        evaluate(&mut page, &at, "=MDURATION(DATE(2024,1,1),DATE(2026,1,1),.05,.06,1)"),
        duration / 1.06,
    );
    close(
        evaluate(
            &mut page,
            &at,
            "=PRICE(DATE(2008,2,15),DATE(2017,11,15),.0575,.065,100,2,0)",
        ),
        94.6343616213221,
    );
}

#[test]
fn r214_yields_reuse_logarithmic_cashflow_scaling_when_a_finite_root_exists() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    // (redemption/price)^(1/20)-1 = 1e30-1. The cash ratio itself
    // overflows binary64, so no common cash normalization is sufficient.
    close(
        evaluate(&mut page, &at, "=YIELD(DATE(2024,1,1),DATE(2044,1,1),0,1e-300,1e300,1)"),
        1e30,
    );
    close(
        evaluate(
            &mut page,
            &at,
            "=ODDFYIELD(DATE(2024,1,1),DATE(2044,1,1),DATE(2023,10,1),DATE(2025,1,1),0,1e-300,1e300,1)",
        ),
        1e30,
    );
}

#[test]
fn r214_coupon_calendar_preserves_anchor_and_returns_native_dates() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for (formula, expected) in [
        ("=COUPNUM(DATE(2024,3,1),DATE(2026,8,31),2)", 5.0),
        ("=COUPDAYBS(DATE(2024,3,1),DATE(2026,8,31),2,1)", 1.0),
        ("=COUPDAYS(DATE(2024,3,1),DATE(2026,8,31),2,1)", 184.0),
        ("=COUPDAYSNC(DATE(2024,3,1),DATE(2026,8,31),2,1)", 183.0),
        ("=DAY(COUPPCD(DATE(2024,3,1),DATE(2026,8,31),2))", 29.0),
        ("=DAY(COUPNCD(DATE(2024,3,1),DATE(2026,8,31),2))", 31.0),
    ] {
        close(evaluate(&mut page, &at, formula), expected);
    }
    assert!(matches!(
        evaluate(&mut page, &at, "=COUPNCD(DATE(2024,3,1),DATE(2026,8,31),2)"),
        Value::Literal(Literal::Date(_))
    ));
}

#[test]
fn r214_simple_and_odd_securities_follow_cash_flows() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for (formula, expected) in [
        ("=DISC(DATE(2024,1,1),DATE(2024,7,1),95,100)", 0.1),
        ("=INTRATE(DATE(2024,1,1),DATE(2024,7,1),95,100)", 10.0 / 95.0),
        ("=PRICEDISC(DATE(2024,1,1),DATE(2024,7,1),.1,100)", 95.0),
        ("=RECEIVED(DATE(2024,1,1),DATE(2024,7,1),95,.1)", 100.0),
        ("=ACCRINTM(DATE(2024,1,1),DATE(2024,7,1),.05,1000)", 25.0),
        (
            "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2024,4,1),.05,1000,2)",
            12.5,
        ),
        ("=AMORLINC(2400,DATE(2024,7,1),DATE(2024,12,31),300,1,.15,0)", 360.0),
        (
            "=ODDLPRICE(DATE(2008,2,7),DATE(2008,6,15),DATE(2007,10,15),.0375,.0405,100,2,0)",
            99.8782860147213,
        ),
    ] {
        close(evaluate(&mut page, &at, formula), expected);
    }
    for basis in 0..=4 {
        let f = format!(
            "=ODDFYIELD(DATE(2024,2,7),DATE(2028,6,15),DATE(2023,10,15),DATE(2024,6,15),.05,ODDFPRICE(DATE(2024,2,7),DATE(2028,6,15),DATE(2023,10,15),DATE(2024,6,15),.05,.06,100,2,{basis}),100,2,{basis})"
        );
        close(evaluate(&mut page, &at, &f), 0.06);
    }
}

#[test]
fn r214_bonds_validate_types_and_domain_without_coercion() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for formula in [
        "=PRICE(45000,DATE(2026,1,1),.05,.06,100,2)",
        "=PRICE(DATE(2024,1,1),DATE(2026,1,1),TRUE,.06,100,2)",
        "=COUPNUM(DATE(2024,1,1),DATE(2026,1,1),[2])",
        "=COUPNUM(DATE(2024,1,1),45000,2)",
        "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2024,4,1),.05,1000,2,0,1)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    for formula in [
        "=PRICE(DATE(2024,1,1),DATE(2024,1,1),.05,.06,100,2)",
        "=COUPNUM(DATE(2024,1,1),DATE(2026,1,1),3)",
        "=COUPNUM(DATE(2024,1,1),DATE(2026,1,1),2,5)",
        "=TBILLPRICE(DATE(2024,1,1),DATE(2026,1,1),.05)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
}

#[test]
fn r214_numeric_period_controls_have_bounded_work_at_extreme_scales() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for name in ["AMORLINC", "AMORDEGRC"] {
        close(
            evaluate(
                &mut page,
                &at,
                &format!("={name}(2400,DATE(2024,8,19),DATE(2024,12,31),300,1e100,.15)"),
            ),
            0.0,
        );
        let value = evaluate(
            &mut page,
            &at,
            &format!("={name}(2400,DATE(2024,8,19),DATE(2024,12,31),300,1e100,1e-300)"),
        );
        close(value, if name == "AMORLINC" { 2.4e-297 } else { 0.0 });
    }
    close(
        evaluate(
            &mut page,
            &at,
            "=AMORDEGRC(1e300,DATE(2024,8,19),DATE(2024,12,31),0,1e100,1e-300)",
        ),
        3.0,
    );
    assert_eq!(
        evaluate(
            &mut page,
            &at,
            "=AMORDEGRC(1e100,DATE(2024,8,19),DATE(2024,12,31),0,1e10,1e-12)"
        )
        .error_kind(),
        Some(ErrorKind::Num)
    );
    close(
        evaluate(
            &mut page,
            &at,
            "=AMORLINC(1e300,DATE(2024,1,1),DATE(2024,1,1),0,1,1e300)",
        ),
        1e300,
    );
}

#[test]
fn r214_internal_quasi_periods_can_straddle_native_date_limits() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    close(
        evaluate(&mut page, &at, "=PRICE(DATE(1,1,1),DATE(1,1,2),0,0,100,2)"),
        100.0,
    );
    assert_eq!(
        evaluate(&mut page, &at, "=COUPPCD(DATE(1,1,1),DATE(1,1,2),2)").error_kind(),
        Some(ErrorKind::Num)
    );
    close(
        evaluate(
            &mut page,
            &at,
            "=ODDLYIELD(DATE(9999,10,1),DATE(9999,12,31),DATE(9999,6,15),.05,ODDLPRICE(DATE(9999,10,1),DATE(9999,12,31),DATE(9999,6,15),.05,.06,100,2,1),100,2,1)",
        ),
        0.06,
    );
}

#[test]
fn r214_french_declining_depreciation_keeps_documented_legacy_periods() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for (period, expected) in [330.0, 776.0, 485.0, 303.0, 190.0, 158.0, 0.0, 0.0]
        .into_iter()
        .enumerate()
    {
        close(
            evaluate(
                &mut page,
                &at,
                &format!("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),300,{period},.15)"),
            ),
            expected,
        );
    }
    for (period, expected) in [396.0, 902.0, 551.0, 551.0, 0.0].into_iter().enumerate() {
        close(
            evaluate(
                &mut page,
                &at,
                &format!("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),300,{period},.3)"),
            ),
            expected,
        );
    }
    for (formula, expected) in [
        ("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),2300,0,.15)", 100.0),
        ("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),2300,1,.15)", 863.0),
        ("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),2300,2,.15)", 0.0),
        ("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,8,19),300,0,.15)", 900.0),
        ("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),300,1,1/6)", 702.0),
    ] {
        close(evaluate(&mut page, &at, formula), expected);
    }
    for rate in [0.4, 2.0 / 9.0] {
        assert_eq!(
            evaluate(
                &mut page,
                &at,
                &format!("=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),300,1,{rate})")
            )
            .error_kind(),
            Some(ErrorKind::Num)
        );
    }
}

#[test]
fn r214_zero_conventional_days_keep_identities_and_require_existing_finite_yields() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    // US 30/360 maps both Jan30 and Jan31 to day30 despite distinct Dates.
    for formula in [
        "=PRICEDISC(DATE(2024,1,30),DATE(2024,1,31),.05,100,0)",
        "=RECEIVED(DATE(2024,1,30),DATE(2024,1,31),100,.05,0)",
        "=PRICE(DATE(2024,1,30),DATE(2024,1,31),.05,.06,100,2,0)",
    ] {
        close(evaluate(&mut page, &at, formula), 100.0);
    }
    for formula in [
        "=YIELD(DATE(2024,1,30),DATE(2024,1,31),.05,100,100,2,0)",
        "=ODDLYIELD(DATE(2024,1,30),DATE(2024,1,31),DATE(2023,7,31),.05,100,100,2,0)",
        "=YIELDMAT(DATE(2024,1,30),DATE(2024,1,31),DATE(2023,12,30),.05,100,0)",
    ] {
        close(evaluate(&mut page, &at, formula), 0.0);
    }
    for formula in [
        "=DISC(DATE(2024,1,30),DATE(2024,1,31),95,100,0)",
        "=YIELD(DATE(2024,1,30),DATE(2024,1,31),.05,95,100,2,0)",
        "=ODDLYIELD(DATE(2024,1,30),DATE(2024,1,31),DATE(2023,7,31),.05,95,100,2,0)",
        "=YIELDMAT(DATE(2024,1,30),DATE(2024,1,31),DATE(2023,12,30),.05,95,0)",
    ] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(ErrorKind::Num));
    }
}

#[test]
fn r214_zero_coupon_duration_keeps_its_maturity_when_discount_values_underflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    close(
        evaluate(&mut page, &at, "=DURATION(DATE(2024,1,1),DATE(2044,1,1),0,1e308,1)"),
        20.0,
    );
    let Value::Literal(Literal::Number(value)) =
        evaluate(&mut page, &at, "=MDURATION(DATE(2024,1,1),DATE(2044,1,1),0,1e308,1)")
    else {
        panic!("Number")
    };
    assert!((value / 2e-307 - 1.0).abs() < 1e-14);
}

#[test]
fn r214_an_omitted_date_is_refused_not_read_as_day_zero() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for formula in [
        "=ACCRINT(DATE(2024,1,1),,DATE(2024,4,1),.05,1000,2)",
        "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),,.05,1000,2)",
        "=PRICE(DATE(2024,1,1),,.05,.06,100,1)",
        "=PRICEMAT(DATE(2024,1,1),DATE(2025,1,1),,.05,.06)",
        "=AMORLINC(1000,,DATE(2024,12,31),100,1,.2)",
        "=ODDFPRICE(DATE(2024,2,1),DATE(2030,1,1),,DATE(2024,7,1),.05,.06,100,2)",
    ] {
        let value = evaluate(&mut page, &at, formula);
        assert_eq!(value.error_kind(), Some(ErrorKind::Value), "{formula}: {value:?}");
    }
}
