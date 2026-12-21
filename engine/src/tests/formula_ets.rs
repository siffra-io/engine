//! R213: model identities, typed timelines and deterministic forecast contracts.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn numeric(value: &Value, expected: f64) {
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if (n - expected).abs() <= expected.abs().max(1.0) * 2e-12),
        "{value:?}, expected {expected}"
    );
}

#[test]
fn r213_ets_reproduces_linear_and_seasonal_identities() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS(8,[2,4,6,8,10,12],[1,2,3,4,5,6],0)"),
        16.0,
    );
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS(8.5,[2,4,6,8,10,12],[1,2,3,4,5,6],0)"),
        17.0,
    );
    numeric(
        &evaluate(
            &mut p,
            &at,
            "=FORECAST.ETS(14,[11,9,15,13,15,13,19,17,19,17,23,21],[1,2,3,4,5,6,7,8,9,10,11,12],4)",
        ),
        21.0,
    );
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS.STAT([5,5,5,5],[1,2,3,4],8,0)"),
        1.0,
    );
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS.CONFINT(1e308,[5,5,5,5],[1,2,3,4],0.95,0)"),
        0.0,
    );
}

#[test]
fn r213_ets_sorts_aggregates_and_completes_missing_steps() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    numeric(
        &evaluate(
            &mut p,
            &at,
            "=FORECAST.ETS.STAT(SEQUENCE(400),SEQUENCE(400,1,0,0.1),8,0)",
        ),
        0.1,
    );
    numeric(&evaluate(&mut p, &at, "=FORECAST.ETS(6,[4,2,8,6],[2,1,4,3],0)"), 12.0);
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS(6,[2,4,4,6,8],[1,2,2,3,4],0,1,1)"),
        12.0,
    );
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS(6,[2,4,8,10],[1,2,4,5],0,1)"),
        12.0,
    );
}

#[test]
fn r213_ets_distinguishes_timestamp_rounding_from_irregular_slots() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    numeric(
        &evaluate(
            &mut p,
            &at,
            "=FORECAST.ETS(1000000000.4,[0,1,2,3],[1000000000,1000000000.1,1000000000.2,1000000000.3],0)",
        ),
        4.000000397364362,
    );
    for irregular in [
        "[1000000000,1000000000.1,1000000000.20001,1000000000.3]",
        "[10000000000000000,10000000000000004,10000000000000010,10000000000000014]",
    ] {
        let result = evaluate(&mut p, &at, &format!("=FORECAST.ETS.STAT([0,1,2,3],{irregular},8,0)"));
        assert_eq!(result.error_kind(), Some(ErrorKind::Num));
    }
}

#[test]
fn r213_ets_margin_weights_large_horizons_before_squaring() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let values = "1e-300*ROUND(1000+100*SIN(SEQUENCE(48,1,0,0.5)),0)";
    for (horizon, expected) in [("1e80", 2.229512065965134e-179), ("1e200", 22.29512065965134)] {
        // For this fit beta is 1 and the cubic horizon term dominates.
        let result = evaluate(
            &mut p,
            &at,
            &format!("=FORECAST.ETS.CONFINT({horizon},{values},SEQUENCE(48),0.95,0)"),
        );
        assert!(
            matches!(&result, Value::Literal(Literal::Number(n)) if (n / expected - 1.0).abs() <= 2e-12),
            "{result:?}, expected {expected}"
        );
    }
}

#[test]
fn r213_ets_forecasts_over_dates_and_checks_the_timeline_kind() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "=DATE(2026,1,1)"),
            (1, 0, "=DATE(2026,1,2)"),
            (2, 0, "=DATE(2026,1,3)"),
            (3, 0, "4"),
        ],
    );
    let at = p.cell(b, 0, 9);
    numeric(
        &evaluate(&mut p, &at, "=FORECAST.ETS(DATE(2026,1,5),[1,2,3],A1:A3,0)"),
        5.0,
    );
    assert_eq!(
        evaluate(&mut p, &at, "=FORECAST.ETS(20458,[1,2,3],A1:A3,0)").error_kind(),
        Some(ErrorKind::Value)
    );
    assert_eq!(
        evaluate(&mut p, &at, "=FORECAST.ETS(DATE(2026,1,5),[1,2,3,4],A1:A4,0)").error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r213_ets_controls_do_not_convert_boolean_text_or_iterables() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for text in [
        "=FORECAST.ETS(4,[1,TRUE,3],[1,2,3])",
        "=FORECAST.ETS(4,[1,2,3],[1,\"2\",3])",
        "=FORECAST.ETS(4,[1,2,3],[1,2,3],TRUE)",
        "=FORECAST.ETS(4,[1,2,3],[1,2,3],[0])",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    for text in [
        "=FORECAST.ETS(4,[1,2,3],[1,2,3],-1)",
        "=FORECAST.ETS(2,[1,2,3],[1,2,3],0)",
        "=FORECAST.ETS(4,[1,2,3],[1,2,3],0,2)",
        "=FORECAST.ETS.CONFINT(4,[1,2,3],[1,2,3],0,0)",
        "=FORECAST.ETS.CONFINT(4,[1,2,3],[1,2,3],1,0)",
    ] {
        assert_eq!(evaluate(&mut p, &at, text).error_kind(), Some(ErrorKind::Num), "{text}");
    }
    let Value::List(list) = evaluate(&mut p, &at, "=FORECAST.ETS([4,5],[2,4,6],[1,2,3],0)") else {
        panic!("List")
    };
    numeric(list.get(0).and_then(Slot::value).unwrap(), 8.0);
    numeric(list.get(1).and_then(Slot::value).unwrap(), 10.0);
}

#[test]
fn r213_ets_fitting_adapts_to_a_changing_trend() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let y = "[1,1,1,1,1,1,2,4,8,16,32,64]";
    let x = "[1,2,3,4,5,6,7,8,9,10,11,12]";
    let alpha = evaluate(&mut p, &at, &format!("=FORECAST.ETS.STAT({y},{x},1,0)"));
    assert!(matches!(alpha,Value::Literal(Literal::Number(n)) if n>0.9 && n<=1.0));
    // Independent SciPy global fit: normalized SSE0.1739958899821549.
    // Require improvement over the zero-gain baseline SSE0.44266451322115385,
    // and convergence near the independent optimum, without asserting the
    // unidentifiable last digits of an optimizer's parameter estimate.
    let rmse = evaluate(&mut p, &at, &format!("=FORECAST.ETS.STAT({y},{x},7,0)"));
    assert!(matches!(rmse,Value::Literal(Literal::Number(n)) if n*n*12.0/(64.0*64.0) <= 0.1739958899821549*(1.0+1e-8)));
}
