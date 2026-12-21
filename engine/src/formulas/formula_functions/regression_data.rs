//! R213: rows retain their paired positions until Empty rows are removed.
use super::paired_statistics::numeric;
use crate::{Call, EngineError, ErrorKind, Value};

pub(super) struct RegressionData {
    pub y: Vec<f64>,
    pub x: Vec<Vec<f64>>,
    pub columns: usize,
    pub query: Vec<Vec<f64>>,
    /// The rows and columns a prediction over the known x's takes: the
    /// known x's own shape for one predictor (a row stays a row), else
    /// one position per observation.
    pub shape: (usize, usize),
}

pub(super) fn read(call: &mut Call<'_, '_>, exponential: bool) -> Result<Result<RegressionData, Value>, EngineError> {
    let ys = match call.positions(0)? {
        Ok(data) => data,
        Err(error) => return Ok(Err(error)),
    };
    if ys.rows() > 1 && ys.columns() > 1 {
        return Ok(Err(call.fail(ErrorKind::Value, "expected_y_vector").argument(1).into()));
    }
    let rows = ys.rows() * ys.columns();
    let xs = if call.len() > 1 && !call.is_omitted(1) {
        match call.positions(1)? {
            Ok(data) => Some(data),
            Err(error) => return Ok(Err(error)),
        }
    } else {
        None
    };
    let vector = xs
        .as_ref()
        .is_none_or(|x| x.rows().min(x.columns()) <= 1 && x.rows() * x.columns() == rows);
    if let Some(x) = &xs
        && !vector
        && x.rows() != rows
    {
        return Ok(Err(call
            .fail(ErrorKind::NotAvailable, "paired_row_count_mismatch")
            .into()));
    }
    let columns = if vector { 1 } else { xs.as_ref().unwrap().columns() };
    let shape = match &xs {
        _ if !vector => (rows, 1),
        Some(x) => (x.rows(), x.columns()),
        None => (ys.rows(), ys.columns()),
    };
    let mut data = RegressionData {
        y: Vec::new(),
        x: Vec::new(),
        columns,
        query: Vec::new(),
        shape,
    };
    for row in 0..rows {
        let y = match numeric(call, ys.get(row / ys.columns(), row % ys.columns())?, 0) {
            Ok(y) => y,
            Err(error) => return Ok(Err(error)),
        };
        let mut values = Vec::with_capacity(columns);
        let mut complete = y.is_some();
        for column in 0..columns {
            let x = match &xs {
                None => Some((row + 1) as f64),
                Some(x) => {
                    let (r, c) = if vector {
                        (row / x.columns(), row % x.columns())
                    } else {
                        (row, column)
                    };
                    match numeric(call, x.get(r, c)?, 1) {
                        Ok(x) => x,
                        Err(error) => return Ok(Err(error)),
                    }
                }
            };
            complete &= x.is_some();
            values.push(x.unwrap_or(0.0));
        }
        data.query.push(values.clone());
        if complete {
            let y = y.unwrap();
            if exponential && y <= 0.0 {
                return Ok(Err(call
                    .fail(ErrorKind::Num, "nonpositive_exponential_observation")
                    .argument(1)
                    .into()));
            }
            data.y.push(if exponential { y.ln() } else { y });
            data.x.push(values);
        }
    }
    if data.y.is_empty() || columns == 0 {
        return Ok(Err(call.fail(ErrorKind::Value, "empty_regression_data").into()));
    }
    Ok(Ok(data))
}
