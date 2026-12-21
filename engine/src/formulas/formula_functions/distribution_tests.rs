//! R212 tests consume typed data whole; pair positions before dropping Empty.
use super::distribution_math::{gamma_q, t_sf};
use super::numeric::{finish, number};
use super::paired_statistics::numeric;
use super::statistical_moments::Centered;
use super::statistics::visit_numbers;
use crate::positions::{Positional, Track};
use crate::{Call, EngineError, ErrorKind, Value};
use std::collections::BTreeSet;
use std::ops::ControlFlow;
fn sample(call: &mut Call<'_, '_>, index: usize) -> Result<Result<Vec<f64>, Value>, EngineError> {
    let mut data = Vec::new();
    if let Some(error) = visit_numbers(call, index, &mut |run| data.extend_from_slice(run))? {
        return Ok(Err(error));
    }
    Ok(Ok(data))
}
/// The positions that hold something, counted row by row and in that order.
/// A range is read where its cells are, so a whole sheet costs its filled cells.
fn filled(positions: &Positional<'_>) -> Result<Vec<(u64, Value)>, EngineError> {
    let mut found = Vec::new();
    let columns = positions.columns() as u64;
    for column in 0..positions.columns() {
        positions.scan(Track::Column(column), false, &mut |row, value| {
            found.push((row as u64 * columns + column as u64, value.clone()));
            ControlFlow::Continue(())
        })?;
    }
    found.sort_by_key(|(at, _)| *at);
    Ok(found)
}
/// Numeric pairs at matching positions, and how many distinct rows and
/// columns of the first argument the kept pairs sit in.
#[allow(clippy::type_complexity)] // One private positional read returns its pairs and shape.
fn pairs(call: &mut Call<'_, '_>) -> Result<Result<(Vec<f64>, Vec<f64>, usize, usize), Value>, EngineError> {
    let a = match call.positions(0)? {
        Ok(a) => a,
        Err(e) => return Ok(Err(e)),
    };
    let b = match call.positions(1)? {
        Ok(b) => b,
        Err(e) => return Ok(Err(e)),
    };
    let count = a.rows() as u64 * a.columns() as u64;
    if count != b.rows() as u64 * b.columns() as u64 {
        return Ok(Err(call
            .fail(ErrorKind::NotAvailable, "paired_position_count_mismatch")
            .into()));
    }
    let width = a.columns() as u64;
    let mut a = filled(&a)?.into_iter().peekable();
    let mut b = filled(&b)?.into_iter().peekable();
    let (mut x, mut y) = (Vec::new(), Vec::new());
    let (mut rows, mut columns) = (BTreeSet::new(), BTreeSet::new());
    // Positions empty on both sides are skipped; an invalid value on either
    // side still answers in position order, the first argument first.
    loop {
        let at = match (a.peek(), b.peek()) {
            (None, None) => break,
            (Some((i, _)), None) => *i,
            (None, Some((j, _))) => *j,
            (Some((i, _)), Some((j, _))) => (*i).min(*j),
        };
        let va = a.next_if(|(i, _)| *i == at).map_or(Value::Empty, |(_, v)| v);
        let vb = b.next_if(|(j, _)| *j == at).map_or(Value::Empty, |(_, v)| v);
        let va = match numeric(call, va, 0) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        let vb = match numeric(call, vb, 1) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        if let (Some(va), Some(vb)) = (va, vb) {
            x.push(va);
            y.push(vb);
            rows.insert(at / width);
            columns.insert(at % width);
        }
    }
    Ok(Ok((x, y, rows.len(), columns.len())))
}
fn mean_variance(data: &[f64]) -> (f64, f64) {
    let centered = Centered::new(data);
    let ss = centered.deviations.iter().map(|v| v * v).sum::<f64>();
    (
        centered.value(0.0),
        (ss / (data.len() - 1) as f64) * centered.scale * centered.scale,
    )
}
fn control(call: &mut Call<'_, '_>, index: usize) -> Result<Result<f64, Value>, EngineError> {
    let value = call.value(index)?;
    Ok(number(call, &value, index))
}
fn normalize_samples(x: &mut [f64], y: &mut [f64]) {
    let data: Vec<f64> = x.iter().chain(y.iter()).copied().collect();
    if data.is_empty() {
        return;
    }
    let centered = Centered::new(&data);
    for value in x.iter_mut().chain(y.iter_mut()) {
        *value = centered.offset(*value);
    }
}
pub(crate) fn statistical_test(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    if matches!(name.as_str(), "PROB" | "CHISQ.TEST" | "CHITEST") {
        return paired_test(call, &name);
    }
    let mut x = match sample(call, 0)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if matches!(name.as_str(), "Z.TEST" | "ZTEST") {
        return super::distribution_z_test::z_test(call, &x);
    }
    let mut y = match sample(call, 1)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if matches!(name.as_str(), "F.TEST" | "FTEST") {
        return Ok(super::distribution_f_test::f_test(call, &x, &y));
    }
    let tails = match control(call, 2)? {
        Ok(v) => v.trunc(),
        Err(e) => return Ok(e),
    };
    let kind = match control(call, 3)? {
        Ok(v) => v.trunc(),
        Err(e) => return Ok(e),
    };
    if ![1.0, 2.0].contains(&tails) || ![1.0, 2.0, 3.0].contains(&kind) {
        return Ok(call.fail(ErrorKind::Num, "invalid_test_mode").into());
    }
    if kind == 1.0 {
        let (mut a, mut b, _, _) = match pairs(call)? {
            Ok(v) => v,
            Err(e) => return Ok(e),
        };
        normalize_samples(&mut a, &mut b);
        x = a.into_iter().zip(b).map(|(a, b)| a - b).collect();
        y.clear();
    } else {
        normalize_samples(&mut x, &mut y);
    }
    if x.len() < 2 || (kind != 1.0 && y.len() < 2) {
        return Ok(call.fail(ErrorKind::Div0, "insufficient_numeric_values").into());
    }
    let nx = x.len() as f64;
    let (mx, vx) = mean_variance(&x);
    let (stat, df) = if kind == 1.0 {
        if vx == 0.0 {
            return Ok(call.fail(ErrorKind::Div0, "zero_spread").into());
        }
        (mx.abs() / (vx / nx).sqrt(), nx - 1.0)
    } else {
        let ny = y.len() as f64;
        let (my, vy) = mean_variance(&y);
        if vx == 0.0 && vy == 0.0 {
            return Ok(call.fail(ErrorKind::Div0, "zero_spread").into());
        }
        if kind == 2.0 {
            let df = nx + ny - 2.0;
            let se = (((nx - 1.0) * vx + (ny - 1.0) * vy) / df * (1.0 / nx + 1.0 / ny)).sqrt();
            ((mx - my).abs() / se, df)
        } else {
            let (a, b) = (vx / nx, vy / ny);
            (
                (mx - my).abs() / (a + b).sqrt(),
                (a + b).powi(2) / (a * a / (nx - 1.0) + b * b / (ny - 1.0)),
            )
        }
    };
    if stat.is_nan() || df.is_nan() {
        return Ok(call.fail(ErrorKind::Div0, "zero_spread").into());
    }
    Ok(finish(call, tails * t_sf(stat, df)))
}
fn paired_test(call: &mut Call<'_, '_>, name: &str) -> Result<Value, EngineError> {
    let (x, p, rows, cols) = match pairs(call)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if name == "PROB" {
        let low = match control(call, 2)? {
            Ok(v) => v,
            Err(e) => return Ok(e),
        };
        let high = if call.len() > 3 {
            match control(call, 3)? {
                Ok(v) => v,
                Err(e) => return Ok(e),
            }
        } else {
            low
        };
        let total = p.iter().sum::<f64>();
        if p.iter().any(|v| *v < 0.0 || *v > 1.0) || (total - 1.0).abs() > 4.0 * f64::EPSILON * p.len() as f64 {
            return Ok(call.fail(ErrorKind::Num, "invalid_probability_weights").into());
        }
        return Ok(finish(
            call,
            x.iter()
                .zip(p)
                .filter(|(v, _)| **v >= low && **v <= high)
                .map(|(_, p)| p)
                .sum(),
        ));
    }
    // Degrees of freedom count the kept pairs: Empty positions are not cells
    // of the table, so trailing empties of a whole column change nothing.
    let df = if rows <= 1 || cols <= 1 {
        x.len().saturating_sub(1)
    } else {
        (rows - 1) * (cols - 1)
    };
    if df == 0 {
        return Ok(call.fail(ErrorKind::NotAvailable, "insufficient_positions").into());
    }
    if p.iter().any(|n| *n < 0.0) {
        return Ok(call.fail(ErrorKind::Num, "negative_observed_or_expected").into());
    }
    if p.contains(&0.0) {
        return Ok(call.fail(ErrorKind::Div0, "zero_expected_frequency").into());
    }
    let statistic = x.iter().zip(p).map(|(x, p)| (x - p).powi(2) / p).sum::<f64>();
    Ok(finish(call, gamma_q(df as f64 / 2.0, statistic / 2.0)))
}
