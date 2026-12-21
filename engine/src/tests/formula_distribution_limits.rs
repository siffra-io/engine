//! R212: second review: whole-sheet reads and extreme controls.
//! Constants use mpmath at 60 digits on the exact parsed f64 inputs.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

/// Asserts every case within `tolerance` relative error and prints each error.
fn within(page: &mut Page, at: &Address, tolerance: f64, cases: &[(&str, f64)]) {
    let mut failures = Vec::new();
    for (formula, expected) in cases {
        let value = evaluate(page, at, formula);
        let Value::Literal(Literal::Number(actual)) = value else {
            failures.push(format!("{formula}: {value:?}"));
            continue;
        };
        let error = (actual - expected).abs() / expected.abs();
        eprintln!("{formula}: relative error {error:.2e}");
        if error > tolerance {
            failures.push(format!("{formula}: {actual} vs {expected} ({error:.2e})"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
fn data(page: &mut Page) -> Address {
    page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (2, 0, "3"),
            (0, 1, "1"),
            (1, 1, "2"),
            (2, 1, "4"),
            (0, 2, ".2"),
            (1, 2, ".3"),
            (2, 2, ".5"),
        ],
    );
    let other = page.grid("Other", &[]);
    page.cell(other, 0, 0)
}
#[test]
fn r212_limits_paired_tests_read_only_filled_cells() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let at = data(&mut page);
    let started = std::time::Instant::now();
    let t = evaluate(&mut page, &at, "=T.TEST(Sheet!A:Z,Sheet!A:Z,2,1)");
    assert_eq!(t.error_kind(), Some(ErrorKind::Div0), "{t:?}");
    within(
        &mut page,
        &at,
        1e-15,
        &[
            ("=PROB(Sheet!A:A,Sheet!C:C,2,3)", 0.8),
            ("=CHISQ.TEST(Sheet!A:Z,Sheet!A:Z)", 1.0),
        ],
    );
    // Reading every position of A:Z took seconds; its filled cells take microseconds.
    super::timing::within(started, 1000, "reading A:Z");
    within(
        &mut page,
        &at,
        1e-15,
        &[
            ("=CHISQ.TEST(Sheet!A1:XFD1048576,Sheet!A1:XFD1048576)", 1.0),
            ("=CHITEST(Sheet!A1:XFD1048576,Sheet!A1:XFD1048576)", 1.0),
        ],
    );
    let t = evaluate(&mut page, &at, "=T.TEST(Sheet!A1:XFD1048576,Sheet!A1:XFD1048576,2,1)");
    assert_eq!(t.error_kind(), Some(ErrorKind::Div0), "{t:?}");
}
#[test]
fn r212_limits_chi_square_degrees_count_kept_pairs() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let at = data(&mut page);
    within(
        &mut page,
        &at,
        1e-14,
        &[
            // Three kept pairs in one column: 2 degrees, whatever the range's length.
            ("=CHISQ.TEST(Sheet!A:A,Sheet!B:B)", 0.8824969025845954),
            ("=CHISQ.TEST(Sheet!A1:A10,Sheet!B1:B10)", 0.8824969025845954),
            ("=CHISQ.TEST({1,2,3},{1,2,4})", 0.8824969025845954),
            // Three kept rows of two columns: (3-1)(2-1) = 2 degrees.
            ("=CHISQ.TEST(Sheet!A1:B4,Sheet!B1:C4)", 6.900536555728723e-9),
        ],
    );
    let none = evaluate(&mut page, &at, "=CHISQ.TEST(Sheet!E:E,Sheet!F:F)");
    assert_eq!(none.error_kind(), Some(ErrorKind::NotAvailable), "{none:?}");
}
#[test]
fn r212_limits_student_t_reaches_its_normal_limit() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    within(
        &mut page,
        &at,
        1e-13,
        &[
            ("=T.DIST(1,1e6,TRUE)", 0.841344625083211),
            ("=T.DIST(-3,1e6,TRUE)", 0.0013499312707108985),
            ("=T.DIST(1,1e6,FALSE)", 0.2419706035338315),
            ("=T.DIST.RT(5,1e6)", 2.866998935445371e-07),
            ("=T.DIST.RT(10,1e6)", 7.639305384089125e-24),
            ("=T.DIST.2T(2,1e6)", 0.045500533851319205),
            ("=T.INV(0.975,1e6)", 1.9599663568141066),
            ("=T.INV(0.6,1e6)", 0.2533471705378416),
            ("=T.INV(1e-10,1e6)", -6.361406848876743),
            ("=T.DIST(1,1e7,TRUE)", 0.841344733970007),
            ("=T.DIST(-3,1e7,TRUE)", 0.0013499013555185806),
            ("=T.DIST(1,1e7,FALSE)", 0.24197071242060764),
            ("=T.DIST.RT(5,1e7)", 2.8665640375042696e-07),
            ("=T.DIST.RT(10,1e7)", 7.621796145136878e-24),
            ("=T.DIST.2T(2,1e7)", 0.04550029089184295),
            ("=T.INV(0.975,1e7)", 1.959964221767205),
            ("=T.INV(0.6,1e7)", 0.25334710987600295),
            ("=T.INV(1e-10,1e7)", -6.361347496998616),
            ("=T.DIST(1,1e8,TRUE)", 0.8413447448586894),
            ("=T.DIST(-3,1e8,TRUE)", 0.0013498983640187472),
            ("=T.DIST(1,1e8,FALSE)", 0.24197072330928973),
            ("=T.DIST.RT(5,1e8)", 2.866520550633643e-07),
            ("=T.DIST.RT(10,1e8)", 7.620047315123921e-24),
            ("=T.DIST.2T(2,1e8)", 0.04550026659590675),
            ("=T.INV(0.975,1e8)", 1.9599640082627665),
            ("=T.INV(0.6,1e8)", 0.25334710380982006),
            ("=T.INV(1e-10,1e8)", -6.361341561862985),
            ("=T.DIST(1,1e10,TRUE)", 0.8413447460564444),
            ("=T.DIST(-3,1e10,TRUE)", 0.0013498980349539809),
            ("=T.DIST(1,1e10,FALSE)", 0.24197072450704482),
            ("=T.DIST.RT(5,1e10)", 2.8665157671103237e-07),
            ("=T.DIST.RT(10,1e10)", 7.619854967046914e-24),
            ("=T.DIST.2T(2,1e10)", 0.0455002639233539),
            ("=T.INV(0.975,1e10)", 1.959963984777281),
            ("=T.INV(0.6,1e10)", 0.25334710314253994),
            ("=T.INV(1e-10,1e10)", -6.361340908998645),
            ("=T.DIST(1,1e12,TRUE)", 0.8413447460684219),
            ("=T.DIST(-3,1e12,TRUE)", 0.0013498980316633334),
            ("=T.DIST(1,1e12,FALSE)", 0.24197072451902235),
            ("=T.DIST.RT(5,1e12)", 2.8665157192751227e-07),
            ("=T.DIST.RT(10,1e12)", 7.619853043589387e-24),
            ("=T.DIST.2T(2,1e12)", 0.04550026389662837),
            ("=T.INV(0.975,1e12)", 1.9599639845424262),
            ("=T.INV(0.6,1e12)", 0.25334710313586717),
            ("=T.INV(1e-10,1e12)", -6.361340902470002),
            ("=T.DIST(1,1e15,TRUE)", 0.8413447460685428),
            ("=T.DIST(-3,1e15,TRUE)", 0.0013498980316301278),
            ("=T.DIST(1,1e15,FALSE)", 0.24197072451914323),
            ("=T.DIST.RT(5,1e15)", 2.8665157187924225e-07),
            ("=T.DIST.RT(10,1e15)", 7.619853024179955e-24),
            ("=T.DIST.2T(2,1e15)", 0.04550026389635869),
            ("=T.INV(0.975,1e15)", 1.9599639845400563),
            ("=T.INV(0.6,1e15)", 0.25334710313579983),
            ("=T.INV(1e-10,1e15)", -6.361340902404122),
            ("=T.DIST(1,1e18,TRUE)", 0.8413447460685429),
            ("=T.DIST(-3,1e18,TRUE)", 0.0013498980316300946),
            ("=T.DIST(1,1e18,FALSE)", 0.24197072451914334),
            ("=T.DIST.RT(5,1e18)", 2.8665157187919396e-07),
            ("=T.DIST.RT(10,1e18)", 7.619853024160546e-24),
            ("=T.DIST.2T(2,1e18)", 0.04550026389635842),
            ("=T.INV(0.975,1e18)", 1.9599639845400538),
            ("=T.INV(0.6,1e18)", 0.2533471031357997),
            ("=T.INV(1e-10,1e18)", -6.361340902404057),
            ("=T.DIST(1,1e100,TRUE)", 0.8413447460685429),
            ("=T.DIST(-3,1e100,TRUE)", 0.0013498980316300946),
            ("=T.DIST(1,1e100,FALSE)", 0.24197072451914334),
            ("=T.DIST.RT(5,1e100)", 2.866515718791939e-07),
            ("=T.DIST.RT(10,1e100)", 7.619853024160525e-24),
            ("=T.DIST.2T(2,1e100)", 0.04550026389635842),
            ("=T.INV(0.975,1e100)", 1.9599639845400538),
            ("=T.INV(0.6,1e100)", 0.2533471031357997),
            ("=T.INV(1e-10,1e100)", -6.361340902404057),
        ],
    );
}
#[test]
fn r212_limits_gamma_and_weibull_keep_extreme_scales() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    within(
        &mut page,
        &at,
        1e-13,
        &[
            ("=GAMMA.DIST(1e-10,0.5,1e308,TRUE)", 1.1283791670955126e-159),
            ("=GAMMA.DIST(1e-10,0.5,1e308,FALSE)", 5.641895835477563e-150),
            ("=GAMMA.DIST(1e-300,0.5,1e308,TRUE)", 1.1283791670955126e-304),
            ("=GAMMA.DIST(1e-300,0.5,1e308,FALSE)", 5.641895835477563e-05),
            ("=WEIBULL.DIST(1e300,30,1e308,TRUE)", 1.0000000000000013e-240),
            ("=WEIBULL.DIST(1e-300,0.5,1e308,TRUE)", 1e-304),
        ],
    );
    for (formula, expected) in [
        ("=GAMMA.DIST(1e300,2,1e-10,FALSE)", 0.0),
        ("=GAMMA.DIST(1e300,20,1e-10,FALSE)", 0.0),
        ("=GAMMA.DIST(1e300,0.5,1e-300,TRUE)", 1.0),
        ("=WEIBULL.DIST(1e300,2,1e-300,FALSE)", 0.0),
    ] {
        let value = evaluate(&mut page, &at, formula);
        assert!(
            matches!(value, Value::Literal(Literal::Number(n)) if n == expected),
            "{formula}: {value:?}"
        );
    }
}
#[test]
fn r212_limits_gamma_function_keeps_full_precision() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    within(
        &mut page,
        &at,
        1e-15,
        &[
            ("=GAMMALN(1e-300)", 690.7755278982137),
            ("=GAMMA(1e-300)", 9.999999999999999e+299),
            ("=GAMMALN(1e-10)", 23.025850929882736),
            ("=GAMMA(1e-10)", 9999999999.422785),
            ("=GAMMALN(0.001)", 6.907178885383853),
            ("=GAMMA(0.001)", 999.4237724845955),
            ("=GAMMALN(0.3)", 1.0957979948180756),
            ("=GAMMA(0.3)", 2.991568987687591),
            ("=GAMMALN(0.75)", 0.20328095143129538),
            ("=GAMMA(0.75)", 1.2254167024651776),
            ("=GAMMALN(0.999)", 0.0005780385328913802),
            ("=GAMMA(0.999)", 1.0005782056293586),
            ("=GAMMALN(0.99999999)", 5.772156760265731e-09),
            ("=GAMMA(0.99999999)", 1.0000000057721568),
            ("=GAMMALN(1.00000001)", -5.772156531688512e-09),
            ("=GAMMA(1.00000001)", 0.9999999942278435),
            ("=GAMMALN(1.0001)", -5.771334222047127e-05),
            ("=GAMMA(1.0001)", 0.9999422883231625),
            ("=GAMMALN(1.25)", -0.09827183642181316),
            ("=GAMMA(1.25)", 0.906402477055477),
            ("=GAMMALN(1.4616321449683622)", -0.12148629053584961),
            ("=GAMMA(1.4616321449683622)", 0.8856031944108887),
            ("=GAMMALN(1.75)", -0.08440112102048555),
            ("=GAMMA(1.75)", 0.9190625268488832),
            ("=GAMMALN(1.9999)", -4.227520877215346e-05),
            ("=GAMMA(1.9999)", 0.9999577256848119),
            ("=GAMMALN(1.99999999)", -4.227843293043373e-09),
            ("=GAMMA(1.99999999)", 0.9999999957721567),
            ("=GAMMALN(2.00000001)", 4.227843357536779e-09),
            ("=GAMMA(2.00000001)", 1.0000000042278434),
            ("=GAMMALN(2.0001)", 4.2281658112919945e-05),
            ("=GAMMA(2.0001)", 1.0000422825519948),
            ("=GAMMALN(2.4)", 0.21685932244884157),
            ("=GAMMA(2.4)", 1.2421693445043054),
            ("=GAMMALN(2.6)", 0.35741186354897986),
            ("=GAMMA(2.6)", 1.4296245588603045),
            ("=GAMMALN(3.7)", 1.428072326665388),
            ("=GAMMA(3.7)", 4.170651783796604),
            ("=GAMMALN(7.3)", 7.147892523022248),
            ("=GAMMA(7.3)", 1271.4236336639087),
            ("=GAMMALN(10.3)", 13.482036786138359),
            ("=GAMMA(10.3)", 716430.6890623764),
            ("=GAMMALN(15.9)", 27.625493215168692),
            ("=GAMMA(15.9)", 994487349969.1031),
            ("=GAMMALN(16.5)", 29.277754515040815),
            ("=GAMMA(16.5)", 5189998453040.125),
            ("=GAMMALN(20.7)", 41.43166473061464),
            ("=GAMMA(20.7)", 9.852430240890132e+17),
            ("=GAMMALN(50.5)", 146.51925549072064),
            ("=GAMMA(50.5)", 4.29046291235196e+63),
            ("=GAMMALN(100.3)", 360.5147057290581),
            ("=GAMMA(100.3)", 3.711481867182677e+156),
            ("=GAMMALN(170.5)", 704.0044277342047),
            ("=GAMMA(170.5)", 5.56209241456e+305),
            ("=GAMMALN(171.6)", 709.6573587630563),
            ("=GAMMA(171.6)", 1.5858969096672565e+308),
            ("=GAMMALN(1e6)", 12815504.569147611),
            ("=GAMMALN(1e15)", 3.3538776394910668e+16),
            ("=GAMMA(-0.5)", -3.544907701811032),
            ("=GAMMA(-1.5)", 2.363271801207355),
            ("=GAMMA(-0.001)", -1000.5782056293586),
            ("=GAMMA(-1e-10)", -10000000000.577215),
            ("=GAMMA(-2.7)", -0.931082784838964),
            ("=GAMMA(-10.3)", -5.26236323953561e-07),
            ("=GAMMA(-100.5)", -3.3536908198076787e-159),
            ("=GAMMA(-150.3)", -1.5097598047749159e-263),
            ("=GAMMA(-170.5)", -3.3127395215386074e-308),
            ("=GAMMA(-0.99999999)", -99999999.92030843),
            ("=GAMMA(20)", 1.21645100408832e+17),
            ("=GAMMA(25)", 6.204484017332394e+23),
            ("=GAMMA(100)", 9.332621544394415e+155),
            ("=GAMMA(170)", 4.269068009004705e+304),
        ],
    );
}
#[test]
fn r212_limits_beta_with_a_huge_shape_reaches_its_limits() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=BETA.DIST(0.4,1e300,1e300,TRUE)", 0.0),
        ("=BETA.DIST(0.6,1e300,1e300,TRUE)", 1.0),
        ("=BETA.DIST(0.3,2,1e300,TRUE)", 1.0),
        ("=BETA.DIST(0.3,1e300,2,TRUE)", 0.0),
        ("=BETA.DIST(0.4,1e200,1e200,TRUE)", 0.0),
        ("=BETADIST(0.6,1e300,1e300)", 1.0),
    ] {
        let value = evaluate(&mut page, &at, formula);
        assert!(
            matches!(value, Value::Literal(Literal::Number(n)) if n == expected),
            "{formula}: {value:?}"
        );
    }
    within(
        &mut page,
        &at,
        1e-14,
        &[("=BETA.DIST(1e-301,2,1e300,TRUE)", 0.00467884016044447)],
    );
}
#[test]
fn r212_limits_negative_binomial_and_hypergeometric_mass_use_saddle_point_form() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    within(
        &mut page,
        &at,
        1e-14,
        &[
            ("=NEGBINOM.DIST(5000,5000,0.5,FALSE)", 0.003989323069691077),
            ("=NEGBINOM.DIST(700000,300000,0.3,FALSE)", 0.00026116894639100424),
            ("=NEGBINOM.DIST(40,30,0.4,FALSE)", 0.0365571947613627),
            ("=HYPGEOM.DIST(5000,10000,10000,20000,FALSE)", 0.011283368536702164),
            ("=HYPGEOM.DIST(30000,100000,60000,200000,FALSE)", 0.0038932596978268337),
            ("=HYPGEOM.DIST(40,100,80,200,FALSE)", 0.1147097686903148),
        ],
    );
}
