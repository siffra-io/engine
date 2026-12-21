//! R214: derived coupon cash must not overflow before discounting.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn relative(value: Value, expected: f64) {
    let Value::Literal(Literal::Number(n)) = value else {
        panic!("{value:?}")
    };
    assert!(
        n.is_finite() && n != 0.0 && (n / expected - 1.0).abs() <= 2e-11,
        "{n} vs {expected}"
    );
}

#[test]
fn r214_coupon_equal_to_yield_telescopes_to_par_at_extreme_finite_rates() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    for (mode, frequency) in [("1", 1.0), ("2", 2.0), ("4", 4.0), ("2.9", 2.0)] {
        for basis in ["", ",0", ","] {
            // On a coupon date, with redemption100 and coupon rate = yield,
            // the geometric PV telescopes to100 regardless of frequency.
            let dates = "DATE(2024,1,1),DATE(2026,1,1)";
            relative(
                evaluate(
                    &mut page,
                    &at,
                    &format!("=PRICE({dates},1e308,1e308,100,{mode}{basis})"),
                ),
                100.0,
            );
            relative(
                evaluate(&mut page, &at, &format!("=YIELD({dates},1e308,100,100,{mode}{basis})")),
                1e308,
            );
            // At this rate the first coupon dominates the discounted weight.
            relative(
                evaluate(&mut page, &at, &format!("=DURATION({dates},1e308,1e308,{mode}{basis})")),
                1.0 / frequency,
            );
            relative(
                evaluate(
                    &mut page,
                    &at,
                    &format!("=MDURATION({dates},1e308,1e308,{mode}{basis})"),
                ),
                1e-308,
            );
        }
    }
}

#[test]
fn r214_single_coupon_keeps_the_same_finite_par_identity() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    relative(
        evaluate(
            &mut page,
            &at,
            "=PRICE(DATE(2024,1,1),DATE(2025,1,1),1e308,1e308,100,1)",
        ),
        100.0,
    );
    relative(
        evaluate(&mut page, &at, "=YIELD(DATE(2024,1,1),DATE(2025,1,1),1e308,100,100,1)"),
        1e308,
    );
}

#[test]
fn r214_coupon_scaling_keeps_tiny_positive_currency_and_extreme_cash_roots() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    let Value::Literal(Literal::Number(value)) =
        evaluate(&mut page, &at, "=PRICE(DATE(2024,1,1),DATE(2026,1,1),0,0,1e-320,1)")
    else {
        panic!("Number")
    };
    assert!(value > 0.0 && (value - 1e-320).abs() <= 2.0 * f64::from_bits(1));
    let Value::Literal(Literal::Number(rate)) = evaluate(
        &mut page,
        &at,
        "=YIELD(DATE(2024,1,1),DATE(2026,1,1),0,1e-320,1e-320,1)",
    ) else {
        panic!("Number")
    };
    assert_eq!(rate, 0.0);
    // Existing real-root contract: ratio overflows, but its twentieth root fits.
    relative(
        evaluate(&mut page, &at, "=YIELD(DATE(2024,1,1),DATE(2044,1,1),0,1e-300,1e300,1)"),
        1e30,
    );
}
