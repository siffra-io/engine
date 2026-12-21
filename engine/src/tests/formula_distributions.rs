//! R212: byte entry points, independent identities and typed shape rules.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

pub(super) fn close(value: &Value, expected: f64, tolerance: f64) {
    let Value::Literal(Literal::Number(actual)) = value else {
        panic!("{value:?}")
    };
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-300),
        "{actual} vs {expected}"
    );
}
#[test]
fn r212_analytic_values_and_direct_tails() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (f, n) in [
        ("=NORM.S.DIST(0,TRUE)", 0.5),
        ("=T.DIST.RT(1,1)", 0.25),
        ("=CHISQ.DIST.RT(2,2)", (-1.0_f64).exp()),
        ("=F.DIST(1,5,5,TRUE)", 0.5),
        ("=BETA.DIST(.5,2,2,TRUE)", 0.5),
        ("=GAMMA(6)", 120.0),
        ("=BINOM.DIST(3,5,.5,FALSE)", 0.3125),
        ("=HYPGEOM.DIST(1,2,3,5,FALSE)", 0.6),
        ("=NEGBINOM.DIST(2,1,.5,FALSE)", 0.125),
        ("=ERFC(0)", 1.0),
        ("=BESSELJ(0,0)", 1.0),
        ("=NORM.S.DIST(-10,TRUE)", 7.619853024160526e-24),
    ] {
        close(&evaluate(&mut page, &at, f), n, 2e-13);
    }
}
#[test]
fn r212_types_shapes_domains_and_existing_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=SQRT(-1)")]);
    let at = page.cell(block, 0, 8);
    for f in [
        "=NORM.S.DIST(0,1)",
        "=T.DIST(0,[3],TRUE)",
        "=GAMMA(TRUE)",
        "=BESSELJ(2,[1])",
        "=T.TEST([1,TRUE],[2,3],2,2)",
    ] {
        assert_eq!(evaluate(&mut page, &at, f).error_kind(), Some(ErrorKind::Value), "{f}");
    }
    for f in [
        "=NORM.S.INV(0)",
        "=T.INV(1,2)",
        "=BETA.DIST(2,2,2,TRUE)",
        "=CHISQ.DIST(-1,3,TRUE)",
        "=BESSELK(0,0)",
    ] {
        assert_eq!(evaluate(&mut page, &at, f).error_kind(), Some(ErrorKind::Num), "{f}");
    }
    assert!(
        matches!(evaluate(&mut page,&at,"=NORM.S.DIST([0,TRUE,1],TRUE)"),Value::List(v) if v.len()==3 && v.get(1).unwrap().value().unwrap().error_kind()==Some(ErrorKind::Value))
    );
    assert!(matches!(evaluate(&mut page,&at,"=ERF({0,1;2,3})"),Value::Array(v) if v.rows()==2 && v.columns()==2));
    assert!(evaluate(&mut page, &at, "=J2").is_empty());
    let a = evaluate(&mut page, &at, "=A1");
    let b = evaluate(&mut page, &at, "=NORM.DIST(A1,0,1,TRUE)");
    assert!(crate::same::same_value(&a, &b));
}
#[test]
fn r212_inverse_roundtrips_retain_both_tails() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for p in [1e-100, 1e-12, 0.01, 0.5, 0.9, 1.0 - 1e-12] {
        for (cdf, inv, c) in [
            ("NORM.S.DIST", "NORM.S.INV", ""),
            ("T.DIST", "T.INV", ",7"),
            ("GAMMA.DIST", "GAMMA.INV", ",2,3"),
            ("BETA.DIST", "BETA.INV", ",2,5"),
            ("CHISQ.DIST", "CHISQ.INV", ",6"),
            ("F.DIST", "F.INV", ",5,8"),
        ] {
            let f = format!("={cdf}({inv}({p}{c}){c},TRUE)");
            close(&evaluate(&mut page, &at, &f), p, 2e-11);
        }
    }
}

#[test]
fn r212_extreme_cauchy_tail_stays_finite() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=T.DIST.RT(1e299,1)"),
        1e-299 / std::f64::consts::PI,
        2e-13,
    );
    close(
        &evaluate(&mut page, &at, "=T.INV(1e-300,1)"),
        -1e300 / std::f64::consts::PI,
        2e-13,
    );
}

#[test]
fn r212_paired_tests_and_probability_weights_keep_empty_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (2, 0, "3"),
            (3, 0, "7"),
            (0, 1, "2"),
            (1, 1, "4"),
            (3, 1, "5"),
            (0, 2, ".25"),
            (1, 2, ".75"),
            (3, 2, ".75"),
        ],
    );
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=T.TEST(A1:A4,B1:B4,2,1)"),
        1.0 - 2.0 * (1.0_f64 / 3.0).atan() / std::f64::consts::PI,
        2e-13,
    );
    close(&evaluate(&mut page, &at, "=PROB(A1:A4,C1:C4,1,3)"), 0.25, 2e-13);
    for f in ["=T.TEST(A1:A4,B1:B3,2,1)", "=PROB(A1:A4,C1:C3,1)"] {
        assert_eq!(evaluate(&mut page, &at, f).error_kind(), Some(ErrorKind::NotAvailable));
    }
    close(&evaluate(&mut page, &at, "=T.TEST({1,2,4},{1,2,4},2,2)"), 1.0, 2e-13);
}

#[test]
fn r212_bessel_recurrences_wronskians_and_large_argument_work() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for x in [0.1, 2.0, 10.0, 32.0, 1000.0, 1e8] {
        let f = format!("=BESSELJ({x},1)*BESSELY({x},0)-BESSELJ({x},0)*BESSELY({x},1)");
        close(&evaluate(&mut page, &at, &f), 2.0 / (std::f64::consts::PI * x), 2e-11);
    }
    for x in [0.1, 2.0, 10.0, 32.0, 100.0] {
        let f = format!("=BESSELI({x},0)*BESSELK({x},1)+BESSELI({x},1)*BESSELK({x},0)");
        close(&evaluate(&mut page, &at, &f), 1.0 / x, 2e-11);
    }
    // Decimal80 oracle of the defining DLMF series, independent of the Rust path.
    close(
        &evaluate(&mut page, &at, "=BESSELI(100,2)"),
        1.0523843193243106e42,
        2e-13,
    );
    close(&evaluate(&mut page, &at, "=BESSELJ(10,2)"), 0.2546303136851206, 2e-13);
}

#[test]
fn r212_small_erf_and_scaled_normal_do_not_underflow_or_overflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=ERF(1e-300)"),
        2e-300 / std::f64::consts::PI.sqrt(),
        2e-14,
    );
    close(
        &evaluate(&mut page, &at, "=NORM.DIST(1e308,-1e308,1e308,TRUE)"),
        0.9772498680518208,
        2e-14,
    );
    close(
        &evaluate(&mut page, &at, "=CHISQ.DIST(1e10,1e10,TRUE)"),
        0.5000018806319452,
        2e-14,
    );
}

#[test]
fn r212_high_order_bessel_matches_independent_75_digit_oracles() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    // DLMF 10.19 with mpmath 1.3.0 at 75 digits; turning-point values also
    // independently integrated with mp.quad from the defining contour integral.
    for (formula, expected) in [
        ("=BESSELJ(1010000,1e6)", -0.00009393190111447033),
        ("=BESSELJ(1e8,1e8)", 0.0009636944038582245),
        ("=BESSELJ(101000000,1e8)", 0.00018446119762905052),
        ("=BESSELY(1010000,1e6)", 0.0021169662486854686),
        ("=BESSELY(1e8,1e8)", -0.0016691676704531893),
        ("=BESSELY(101000000,1e8)", 0.00010429651532884324),
    ] {
        close(&evaluate(&mut page, &at, formula), expected, 2e-14);
    }
}

#[test]
fn r212_extreme_data_scaling_and_subnormal_gamma_preserve_finite_results() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=T.TEST({1e308,0},{0,-1e308},2,2)"),
        1.0 - 1.0 / 2.0_f64.sqrt(),
        2e-13,
    );
    close(&evaluate(&mut page, &at, "=F.TEST({1e308,0},{0,-1e308})"), 1.0, 2e-13);
    close(&evaluate(&mut page, &at, "=GAMMA(-171.5)"), 1.9316265431712e-310, 2e-13);
    close(
        &evaluate(&mut page, &at, "=GAMMA(-1.0000000000000002)"),
        4503599627370495.5,
        2e-13,
    );
    close(
        &evaluate(&mut page, &at, "=F.DIST.RT(1e308,1,1)"),
        2.0 / std::f64::consts::PI * 1e-154,
        2e-13,
    );
}

#[test]
fn r212_inverse_adjacent_to_the_median_has_no_rounding_plateau() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let p = 0.5 + f64::EPSILON / 2.0;
    let delta = p - 0.5;
    close(
        &evaluate(&mut page, &at, &format!("=NORM.S.INV({p})")),
        delta * (2.0 * std::f64::consts::PI).sqrt(),
        2e-13,
    );
    close(
        &evaluate(&mut page, &at, &format!("=T.INV({p},1)")),
        (std::f64::consts::PI * delta).tan(),
        2e-13,
    );
}

#[test]
fn r212_smallest_positive_probability_uses_logarithmic_inverse_tails() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let p = f64::from_bits(1);
    // mpmath 1.3.0, 400 digits, exact IEEE input. The df=2 inverse also
    // follows the closed form (1-2p)/sqrt(2p(1-p)).
    close(
        &evaluate(&mut page, &at, &format!("=NORM.S.INV({p})")),
        -38.467405617144344,
        2e-14,
    );
    close(
        &evaluate(&mut page, &at, &format!("=T.INV({p},2)")),
        -3.1812124520951964e161,
        2e-13,
    );
}

#[test]
fn r212_discrete_large_counts_terminate_or_report_non_convergence() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=HYPGEOM.DIST(1e9,1e9,1e9,2e9,TRUE)"),
        1.0,
        0.0,
    );
    for formula in [
        "=BINOM.DIST.RANGE(1e17,.5,5e16,50000000000000016)",
        "=BINOM.INV(1e308,.5,.5)",
        "=HYPGEOM.DIST(5e16,1e17,1e17,2e17,TRUE)",
    ] {
        let Value::Error(error) = evaluate(&mut page, &at, formula) else {
            panic!("{formula}")
        };
        assert_eq!(error.kind, ErrorKind::Num);
        assert_eq!(
            error.reason.as_ref().unwrap().code.as_ref(),
            "distribution_non_convergence"
        );
    }
}

#[test]
fn r212_bessel_smallest_argument_preserves_order_zero_limits() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let x = f64::from_bits(1);
    for name in ["BESSELJ", "BESSELI"] {
        close(&evaluate(&mut page, &at, &format!("={name}({x},0)")), 1.0, 0.0);
    }
    // DLMF 10.8.2 and 10.31.2: all higher terms are below f64 here.
    // Rust 1.95 predates the stable standard-library Euler constant.
    #[allow(clippy::approx_constant)]
    let leading = x.ln() - std::f64::consts::LN_2 + 0.5772156649015329;
    close(
        &evaluate(&mut page, &at, &format!("=BESSELY({x},0)")),
        2.0 / std::f64::consts::PI * leading,
        2e-14,
    );
    close(&evaluate(&mut page, &at, &format!("=BESSELK({x},0)")), -leading, 2e-14);
}

#[test]
fn r212_binomial_inverse_probability_endpoints_follow_captured_domains() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for name in ["BINOM.INV", "CRITBINOM"] {
        for args in ["10000,.5,1", "10000,.5,0", "10000,0,.5", "10000,1,.5"] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}({args})")).error_kind(),
                Some(ErrorKind::Num)
            );
        }
    }
}

#[test]
fn r212_distribution_scaling_keeps_extreme_finite_controls() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=WEIBULL.DIST(1e300,1e-300,1e-300,TRUE)"),
        -(-1.0_f64).exp_m1(),
        2e-14,
    );
    close(
        &evaluate(&mut page, &at, "=BETA.DIST(0,2,2,TRUE,-1e308,1e308)"),
        0.5,
        2e-14,
    );
    close(&evaluate(&mut page, &at, "=BETA.INV(.5,2,2,-1e308,1e308)"), 0.0, 0.0);
}

#[test]
fn r212_density_width_and_exponential_limits_stay_finite_when_possible() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    close(
        &evaluate(&mut page, &at, "=BETA.DIST(0,1,1,FALSE,-1e308,1e308)"),
        5e-309,
        2e-13,
    );
    close(
        &evaluate(&mut page, &at, "=WEIBULL.DIST(1e300,2,1e-300,FALSE)"),
        0.0,
        0.0,
    );
    let x = f64::from_bits(1);
    close(
        &evaluate(&mut page, &at, &format!("=BETA.DIST(0,2,2,FALSE,0,{x})")),
        0.0,
        0.0,
    );
}
