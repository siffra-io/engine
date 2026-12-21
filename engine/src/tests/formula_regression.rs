//! R213: independent exact linear models and shape/typing contracts.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn numeric(value: &Value, expected: f64) {
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if (n - expected).abs() <= expected.abs().max(1.0) * 2e-12),
        "{value:?}, expected {expected}"
    );
}

fn array(value: &Value) -> &Array {
    let Value::Array(array) = value else {
        panic!("{value:?}")
    };
    array
}
fn item(array: &Array, row: usize, col: usize) -> &Value {
    array.get(row, col).and_then(Slot::value).unwrap()
}

#[test]
fn r213_linest_fits_multivariate_models_and_retains_arrays() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let result = evaluate(&mut p, &at, "=LINEST([8,15,14,25,24],{1,0;2,1;3,0;4,2;5,1})");
    let a = array(&result);
    assert_eq!((a.rows(), a.columns()), (1, 3));
    numeric(item(a, 0, 0), 4.0);
    numeric(item(a, 0, 1), 3.0);
    numeric(item(a, 0, 2), 5.0);
    let result = evaluate(&mut p, &at, "=LINEST([3,5,7],[1,2,3],FALSE)");
    numeric(item(array(&result), 0, 0), 17.0 / 7.0);
    numeric(item(array(&result), 0, 1), 0.0);
}

#[test]
fn r213_linest_drops_redundant_columns_and_scales_extreme_data() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let result = evaluate(&mut p, &at, "=LINEST([3,5,7,9],{1,2;2,4;3,6;4,8})");
    let a = array(&result);
    numeric(item(a, 0, 0), 1.0);
    numeric(item(a, 0, 1), 0.0);
    numeric(item(a, 0, 2), 1.0);
    for scale in ["1e-200", "1e200"] {
        let result = evaluate(
            &mut p,
            &at,
            &format!(
                "=LINEST([{},{},{},{}],[{},{},{},{}])",
                3.0 * scale.parse::<f64>().unwrap(),
                5.0 * scale.parse::<f64>().unwrap(),
                7.0 * scale.parse::<f64>().unwrap(),
                9.0 * scale.parse::<f64>().unwrap(),
                scale.parse::<f64>().unwrap(),
                2.0 * scale.parse::<f64>().unwrap(),
                3.0 * scale.parse::<f64>().unwrap(),
                4.0 * scale.parse::<f64>().unwrap()
            ),
        );
        numeric(item(array(&result), 0, 0), 2.0);
    }
}

#[test]
fn r213_regression_keeps_near_parallel_independent_predictors() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let y = "[1,-1,1,-1,1]";
    let x = "{100000000,100000001;200000000,199999999;300000000,300000001;400000000,399999999;500000000,500000001}";
    // The second predictor differs from the first by y exactly.
    let coefficients = evaluate(&mut p, &at, &format!("=LINEST({y},{x})"));
    let coefficients = array(&coefficients);
    for (column, expected) in [1.0, -1.0, 0.0].into_iter().enumerate() {
        numeric(item(coefficients, 0, column), expected);
    }
    let predictions = evaluate(
        &mut p,
        &at,
        &format!("=TREND({y},{x},{{600000000,600000001;700000000,699999999}})"),
    );
    let predictions = array(&predictions);
    numeric(item(predictions, 0, 0), 1.0);
    numeric(item(predictions, 1, 0), -1.0);
}

#[test]
fn r213_logest_is_exponential_regression_and_predictions_map() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let result = evaluate(&mut p, &at, "=LOGEST([2,4,8,16],[1,2,3,4])");
    let a = array(&result);
    numeric(item(a, 0, 0), 2.0);
    numeric(item(a, 0, 1), 1.0);
    let Value::List(list) = evaluate(&mut p, &at, "=GROWTH([2,4,8],[1,2,3],[4,5])") else {
        panic!("List")
    };
    numeric(list.get(0).and_then(Slot::value).unwrap(), 16.0);
    numeric(list.get(1).and_then(Slot::value).unwrap(), 32.0);
    numeric(&evaluate(&mut p, &at, "=TREND([3,5,7],[1,2,3],4)"), 9.0);
}

#[test]
fn r213_regression_rejects_implicit_conversions_and_keeps_error_sources() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for text in [
        "=LINEST([1,TRUE],[1,2])",
        "=LINEST([1,2],[1,2],1)",
        "=LINEST([1,2],[1,2],TRUE,[TRUE])",
        "=TREND([1,2],[1,2],\"3\")",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    assert_eq!(
        evaluate(&mut p, &at, "=LINEST([1,2],[1,2,3])").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    assert_eq!(
        evaluate(&mut p, &at, "=LOGEST([0,2],[1,2])").error_kind(),
        Some(ErrorKind::Num)
    );
    assert_eq!(
        evaluate(&mut p, &at, "=LINEST({1;#N/A},[1,2])").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
}

#[test]
fn r213_multivariate_prediction_returns_one_position_per_row() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let known_x = "{1,0;2,1;3,0;4,2;5,1}";
    let result = evaluate(
        &mut p,
        &at,
        &format!("=TREND([8,15,14,25,24],{known_x},{{0,0;TRUE,1;1,#DIV/0!;1,2}})"),
    );
    let output = array(&result);
    assert_eq!((output.rows(), output.columns()), (4, 1));
    numeric(item(output, 0, 0), 5.0);
    assert_eq!(item(output, 1, 0).error_kind(), Some(ErrorKind::Value));
    assert_eq!(item(output, 2, 0).error_kind(), Some(ErrorKind::Div0));
    numeric(item(output, 3, 0), 16.0);

    let result = evaluate(&mut p, &at, "=GROWTH([2,12,8,144,96],{1,0;2,1;3,0;4,2;5,1},{1,2})");
    let output = array(&result);
    assert_eq!((output.rows(), output.columns()), (1, 1));
    numeric(item(output, 0, 0), 18.0);

    let result = evaluate(&mut p, &at, &format!("=TREND([8,15,14,25,24],{known_x},[1,2])"));
    assert_eq!(result.error_kind(), Some(ErrorKind::NotAvailable));
}

#[test]
fn r213_compensated_regression_retains_genuine_small_residuals() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    // Exact-rational normal equations on parsed binary64 data, independently
    // solved with Fraction; 100-digit square roots. This F is finite and must
    // not be confused with noise from a mathematically exact integer fit.
    let result = evaluate(
        &mut p,
        &at,
        "=LINEST({3e100;5e100;7e100;9e100},{1e100;2e100;3e100;4e100},TRUE,TRUE)",
    );
    let a = array(&result);
    numeric(item(a, 3, 0), 2.2081124280741597e32);
    numeric(item(a, 4, 1), 1.8115019639143394e169);
    let exact = evaluate(&mut p, &at, "=LINEST([3,5,7,9],[1,2,3,4],TRUE,TRUE)");
    assert_eq!(item(array(&exact), 3, 0).error_kind(), Some(ErrorKind::Num));
    let tiny = evaluate(
        &mut p,
        &at,
        "=LINEST([3e-320,5e-320,7e-320,9e-320],[1e-320,2e-320,3e-320,4e-320])",
    );
    numeric(item(array(&tiny), 0, 0), 2.0);
    let wide = evaluate(&mut p, &at, "=LINEST([-1e308,0,1e308],[-1e308,0,1e308])");
    numeric(item(array(&wide), 0, 0), 1.0);
    numeric(item(array(&wide), 0, 1), 0.0);
    numeric(
        &evaluate(
            &mut p,
            &at,
            "=TREND([1e-200,2e-200,3e-200],[1e-200,2e-200,3e-200],1e200)",
        ),
        1e200,
    );
}

#[test]
fn r213_predictions_over_known_x_keep_a_row_a_row() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for formula in [
        "=TREND({3,5,7},{1,2,3})",
        "=TREND({3,5,7})",
        "=GROWTH({2,4,8},{1,2,3})",
        "=TREND({3;5;7},{1,2,3})",
    ] {
        let value = evaluate(&mut p, &at, formula);
        let a = array(&value);
        assert_eq!((a.rows(), a.columns()), (1, 3), "{formula}");
        numeric(item(a, 0, 2), if formula.contains("GROWTH") { 8.0 } else { 7.0 });
    }
    let value = evaluate(&mut p, &at, "=TREND({3;5;7},{1;2;3})");
    let a = array(&value);
    assert_eq!((a.rows(), a.columns()), (3, 1));
    numeric(item(a, 2, 0), 7.0);
}
