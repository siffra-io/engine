//! R213: whole paired datasets, scalar Boolean settings, contained fitted results.
use super::numeric::{finish, number};
use super::regression_data::read;
use super::regression_fit::RegressionFit;
use super::reshape_data::{boolean, build};
use super::transform::transform_at;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn regression(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let exponential = matches!(call.name(), "LOGEST" | "GROWTH");
    let predict = matches!(call.name(), "TREND" | "GROWTH");
    let data = match read(call, exponential)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let constant = match boolean(call, if predict { 3 } else { 2 }, true)? {
        Ok(value) => value,
        Err(error) => return Ok(error),
    };
    let stats = if predict {
        false
    } else {
        match boolean(call, 3, false)? {
            Ok(value) => value,
            Err(error) => return Ok(error),
        }
    };
    let fit = match RegressionFit::new(&data, constant, stats) {
        Ok(fit) => fit,
        Err(_) => return Ok(call.fail(ErrorKind::Num, "regression_numeric_failure").into()),
    };

    if predict {
        if call.len() <= 2 || call.is_omitted(2) {
            let (rows, columns) = data.shape;
            return build(rows, columns, false, |r, c| {
                Ok(outcome(call, fit.prediction(&data.query[r * columns + c]), exponential))
            });
        }
        if data.columns == 1 {
            let query = call.value(2)?;
            return transform_at(call, &query, 2, |value| match number(call, value, 2) {
                Ok(value) => outcome(call, fit.prediction(&[value]), exponential),
                Err(error) => error,
            });
        }
        return predict_rows(call, &fit, data.columns, exponential);
    }
    let columns = data.columns + 1;
    build(if stats { 5 } else { 1 }, columns, false, |r, c| {
        let n = data.columns;
        if r == 0 {
            let value = if c == n {
                fit.prediction(&vec![0.0; n])
            } else {
                fit.coefficient(n - c - 1)
            };
            return Ok(outcome(call, value, exponential));
        }
        if r == 1 {
            return Ok(if c == n && !constant {
                call.fail(ErrorKind::NotAvailable, "no_intercept_standard_error").into()
            } else {
                finish(call, fit.standard_error(if c == n { None } else { Some(n - c - 1) }))
            });
        }
        let regression = (fit.total - fit.residual).max(0.0);
        let value = match (r, c) {
            (2, 0) => {
                if fit.total == 0.0 {
                    1.0
                } else {
                    1.0 - fit.residual / fit.total
                }
            }
            (2, 1) => {
                if fit.df == 0 {
                    0.0
                } else {
                    (fit.residual / fit.df as f64).sqrt() * fit.y.scale
                }
            }
            (3, 0) if !fit.residual_resolved => f64::NAN,
            (3, 0) => {
                if regression == 0.0 && fit.total > 0.0 {
                    0.0
                } else {
                    (regression / fit.active.len().max(1) as f64) / (fit.residual / fit.df as f64)
                }
            }
            (3, 1) => fit.df as f64,
            (4, 0) => (regression * fit.y.scale) * fit.y.scale,
            (4, 1) => (fit.residual * fit.y.scale) * fit.y.scale,
            _ => {
                return Ok(call
                    .fail(ErrorKind::NotAvailable, "regression_statistic_padding")
                    .into());
            }
        };
        Ok(finish(call, value))
    })
}

fn predict_rows(
    call: &mut Call<'_, '_>,
    fit: &RegressionFit,
    columns: usize,
    exponential: bool,
) -> Result<Value, EngineError> {
    let query = match call.positions(2)? {
        Ok(query) => query,
        Err(error) => return Ok(error),
    };
    if query.columns() != columns {
        return Ok(call
            .fail(ErrorKind::NotAvailable, "predictor_column_count_mismatch")
            .argument(3)
            .into());
    }
    let mut predictors = Vec::with_capacity(columns);
    build(query.rows(), 1, false, |row, _| {
        predictors.clear();
        for column in 0..columns {
            match number(call, &query.get(row, column)?, 2) {
                Ok(predictor) => predictors.push(predictor),
                Err(error) => return Ok(error),
            }
        }
        Ok(outcome(call, fit.prediction(&predictors), exponential))
    })
}

fn outcome(call: &Call<'_, '_>, value: f64, exponential: bool) -> Value {
    finish(call, if exponential { value.exp() } else { value })
}
