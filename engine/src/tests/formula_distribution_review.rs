//! R212: regressions from the independent numerical review.
//! Constants use mpmath 1.3.0 at 100 digits on the exact parsed f64 inputs.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn relative(value: &Value, expected: f64) {
    let Value::Literal(Literal::Number(actual)) = value else {
        panic!("{value:?}")
    };
    assert!(
        (actual - expected).abs() <= expected.abs() * 5e-13,
        "{actual} vs {expected}"
    );
}
fn numerical_error(value: Value) {
    let Value::Error(error) = value else {
        panic!("expected numerical error, got {value:?}")
    };
    assert_eq!(error.kind, ErrorKind::Num);
    assert!(error.reason.is_some());
}

#[test]
fn r212_review_beta_symmetry_is_bounded_for_finite_controls() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for formula in [
        "=BETA.DIST(.4,1e308,1e308,TRUE)",
        "=BETA.DIST(.6,1e308,1e308,TRUE)",
        "=BETADIST(.4,1e308,1e308)",
    ] {
        numerical_error(evaluate(&mut page, &at, formula));
    }
    for (x, expected) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)] {
        relative(
            &evaluate(&mut page, &at, &format!("=BETA.DIST({x},1e308,1e308,TRUE)")),
            expected,
        );
    }
}
#[test]
fn r212_review_binomial_range_keeps_failed_tail_evaluations() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for formula in [
        "=BINOM.DIST.RANGE(1e308,.5,4e307,6e307)",
        "=BINOM.DIST.RANGE(1e308,.5,6e307,8e307)",
    ] {
        numerical_error(evaluate(&mut page, &at, formula));
    }
}
#[test]
fn r212_review_direct_t_tails_and_inverse_survive_central_rounding() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let tail = 8.335351479300033e-23;
    for formula in ["=T.DIST.RT(10,1000)", "=T.DIST(-10,1000,TRUE)", "=TDIST(10,1000,1)"] {
        relative(&evaluate(&mut page, &at, formula), tail);
    }
    for formula in ["=T.DIST.2T(10,1000)", "=TDIST(10,1000,2)"] {
        relative(&evaluate(&mut page, &at, formula), 2.0 * tail);
    }
    for formula in ["=T.INV.2T(1e-20,1000)", "=TINV(1e-20,1000)"] {
        relative(&evaluate(&mut page, &at, formula), 9.545697742493816);
    }
    relative(
        &evaluate(&mut page, &at, "=T.DIST.2T(T.INV.2T(1e-20,1000),1000)"),
        1e-20,
    );
}
#[test]
fn r212_review_z_test_keeps_normalized_deviation_and_standard_error() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for name in ["Z.TEST", "ZTEST"] {
        for scale in [1e-200, 1.0, 1e200, 1e308, 1.7e308] {
            let left = -scale;
            let args = format!("[{left:e},{scale:e}],{scale:e}");
            relative(
                &evaluate(&mut page, &at, &format!("={name}({args})")),
                0.8413447460685429,
            );
            if (scale * 2.0_f64.sqrt()).is_finite() {
                relative(
                    &evaluate(&mut page, &at, &format!("={name}({args},SQRT(2)*{scale:e})")),
                    0.8413447460685429,
                );
            }
        }
    }
    relative(
        &evaluate(&mut page, &at, "=Z.TEST([1e308,1e308],-1e308,1e308)"),
        0.002338867490523633,
    );
    assert_eq!(
        evaluate(&mut page, &at, "=Z.TEST([2,2],2)").error_kind(),
        Some(ErrorKind::Div0)
    );
}
#[test]
fn r212_review_erf_reflects_negative_intervals_and_reversed_limits() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=ERF(-10,-9)", 4.137031725628934e-37),
        ("=ERF(-9,-10)", -4.137031725628934e-37),
        ("=ERF(9,10)", 4.137031725628934e-37),
        ("=ERF(-7,-6)", 2.1519694874242835e-17),
        ("=ERF(-6,-7)", -2.1519694874242835e-17),
    ] {
        relative(&evaluate(&mut page, &at, formula), expected);
    }
}
#[test]
fn r212_review_normal_density_combines_location_and_scale_before_exp() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for formula in [
        "=NORM.DIST(4e-299,0,1e-300,FALSE)",
        "=NORMDIST(4e-299,0,1e-300,FALSE)",
        "=LOGNORM.DIST(1,-4e-299,1e-300,FALSE)",
    ] {
        relative(&evaluate(&mut page, &at, formula), 1.4632702508383808e-48);
    }
    for formula in [
        "=NORM.DIST(1e308,-1e308,1e308,FALSE)",
        "=NORMDIST(1e308,-1e308,1e308,FALSE)",
    ] {
        relative(&evaluate(&mut page, &at, formula), 5.3990966513188e-310);
    }
    for name in ["NORM.INV", "NORMINV"] {
        relative(
            &evaluate(&mut page, &at, &format!("={name}(.9772498680518208,-1e308,1e308)")),
            1e308,
        );
    }
}
/// Asserts every case within 1e-13 relative error and prints each error.
fn within(page: &mut Page, at: &Address, cases: &[(&str, f64)]) {
    let mut failures = Vec::new();
    for (formula, expected) in cases {
        let Value::Literal(Literal::Number(actual)) = evaluate(page, at, formula) else {
            panic!("{formula}")
        };
        let error = (actual - expected).abs() / expected.abs();
        eprintln!("{formula}: relative error {error:.2e}");
        if error > 1e-13 {
            failures.push(format!("{formula}: {actual} vs {expected} ({error:.2e})"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
#[test]
fn r212_review_large_mass_and_density_use_saddle_point_form() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    within(
        &mut page,
        &at,
        &[
            ("=BINOM.DIST(5000,10000,0.5,FALSE)", 0.007978646139382154),
            ("=BINOM.DIST(300000,1000000,0.3,FALSE)", 0.0008705631546366808),
            ("=BINOM.DIST(299000,1000000,0.3,FALSE)", 8.04494106861928e-05),
            ("=BINOM.DIST(40,100,0.3,FALSE)", 0.008490168837486477),
            ("=POISSON.DIST(1000,1000,FALSE)", 0.0126146113487215),
            ("=POISSON.DIST(100000,100300,FALSE)", 0.0008051321607507778),
            ("=POISSON.DIST(20,30.5,FALSE)", 0.011321148106819176),
            ("=GAMMA.DIST(1000,1000,1,FALSE)", 0.0126146113487215),
            ("=GAMMA.DIST(100000,50000,2,FALSE)", 0.0008920605713075277),
            ("=GAMMA.DIST(30,20,1.5,FALSE)", 0.059223544928056815),
            ("=BETA.DIST(0.5,1000,1000,FALSE)", 35.67802229170864),
            ("=BETA.DIST(0.3,100,200,FALSE)", 7.117601515729553),
            ("=POISSON.DIST(100,3,FALSE)", 2.7494028058340025e-112),
            ("=BINOM.DIST(300,1000,0.5,FALSE)", 5.065988280449261e-38),
            ("=BINOM.DIST(700,1000,0.5,FALSE)", 5.065988280449261e-38),
            ("=GAMMA.DIST(1,20,1,FALSE)", 3.02420270060242e-18),
        ],
    );
}
#[test]
fn r212_review_beta_lower_tail_keeps_small_ratio_to_mean() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    within(
        &mut page,
        &at,
        &[
            ("=BETA.DIST(0.01,20,20,TRUE)", 5.746696726347245e-30),
            ("=BETA.DIST(0.1,20,20,TRUE)", 1.0339119443744949e-10),
            ("=BETA.DIST(0.05,50,50,TRUE)", 3.8218064995398543e-38),
            ("=BETA.DIST(0.2,50,50,TRUE)", 1.3286199631860364e-11),
            ("=BETA.DIST(0.1,100,100,TRUE)", 1.4990328239114036e-46),
            ("=BETA.DIST(0.3,100,100,TRUE)", 1.841114111580053e-09),
            ("=BETA.DIST(0.2,200,200,TRUE)", 5.695767508593274e-41),
            ("=BETA.DIST(0.35,200,200,TRUE)", 4.173050313545593e-10),
            ("=BETA.DIST(1e-4,20,20,TRUE)", 6.879865320831438e-70),
            ("=BETA.DIST(1e-6,20,20,TRUE)", 6.892201723783451e-110),
            ("=BETA.DIST(1e-3,50,50,TRUE)", 4.807847716285362e-122),
            ("=BETA.DIST(1e-5,16,40,TRUE)", 2.9738333548541754e-67),
            ("=BETA.DIST(0.001,20,200,TRUE)", 8.952266430022315e-33),
            ("=BETA.DIST(1e-8,16,16,TRUE)", 3.0054015257079892e-120),
            ("=BETA.DIST(0.02,200,200,TRUE)", 1.5151585645736008e-223),
        ],
    );
}
