//! R212: independently verified F tails must survive unrepresentable variances.
//! mpmath 1.3.0, 90 digits, exact IEEE inputs; df=1,1 gives 4/pi*atan(sd_x/sd_y).
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn relative(value: Value, expected: f64) {
    let Value::Literal(Literal::Number(actual)) = value else {
        panic!("{value:?}")
    };
    assert!(
        (actual - expected).abs() <= expected.abs() * 5e-13,
        "{actual} vs {expected}"
    );
}

#[test]
fn r212_f_test_retains_tails_when_the_variance_ratio_underflows() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for name in ["F.TEST", "FTEST"] {
        for (x, y, expected) in [
            ("[-1e-100,1e-100]", "[-1e200,1e200]", 1.2732395447351627e-300),
            ("[-1e-200,1e-200]", "[-1e100,1e100]", 1.2732395447351626e-300),
            ("[-1,1]", "[-1e300,1e300]", 1.2732395447351626e-300),
            ("[-1e-100,1e-100]", "[-1e200,0,1e200]", 2e-300),
            ("[-1e-100,0,1e-100]", "[-1e50,1e50]", 9.999999999999999e-301),
        ] {
            for args in [format!("{x},{y}"), format!("{y},{x}")] {
                relative(evaluate(&mut page, &at, &format!("={name}({args})")), expected);
            }
        }
    }
}

#[test]
fn r212_f_test_preserves_scale_invariance_and_zero_spread_contracts() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=SQRT(-1)")]);
    let at = page.cell(block, 0, 8);
    for name in ["F.TEST", "FTEST"] {
        let original = evaluate(&mut page, &at, "=A1");
        let propagated = evaluate(&mut page, &at, &format!("={name}(A1,[2,3])"));
        assert!(crate::same::same_value(&original, &propagated));
        for scale in [1e-200, 1.0, 1e200, 1e308] {
            relative(
                evaluate(
                    &mut page,
                    &at,
                    &format!("={name}([-{scale:e},{scale:e}],[-{scale:e},{scale:e}])"),
                ),
                1.0,
            );
        }
        for args in ["[1,1],[2,3]", "[1],[2,3]", "[],[2,3]"] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}({args})")).error_kind(),
                Some(ErrorKind::Div0)
            );
        }
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}([1,TRUE],[2,3])")).error_kind(),
            Some(ErrorKind::Value)
        );
    }
}
