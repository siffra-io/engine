//! Pair positions before removing Empty; never flatten the two sides separately.
use super::aggregate::invalid;
use super::numeric::{finish, number};
use super::statistical_moments::Centered;
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(super) fn numeric(call: &Call<'_, '_>, value: Value, argument: usize) -> Result<Option<f64>, Value> {
    match value {
        Value::Empty => Ok(None),
        Value::Literal(Literal::Number(n)) if n.is_finite() => Ok(Some(n)),
        value => Err(invalid(call, value, argument)),
    }
}

fn slope(beta: f64, x: &Centered, y: &Centered) -> f64 {
    if beta == 0.0 {
        return 0.0;
    }
    let ratio = y.scale / x.scale;
    if ratio.is_finite() && ratio != 0.0 {
        beta * ratio
    } else {
        (beta * y.scale) / x.scale
    }
}

fn prediction(beta: f64, x: &Centered, y: &Centered, query: f64) -> f64 {
    let result = y.value(if beta == 0.0 { 0.0 } else { beta * x.offset(query) });
    if result.is_finite() {
        return result;
    }
    // Far extrapolation can overflow the normalized coordinate, even for y=x.
    // Use the same fitted line in original coordinates in that case.
    let (slope, mean_x, mean_y) = (slope(beta, x, y), x.value(0.0), y.value(0.0));
    let delta = query - mean_x;
    if delta.is_finite() {
        mean_y + slope * delta
    } else {
        (mean_y - slope * mean_x) + slope * query
    }
}

pub(crate) fn paired(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let forecast = matches!(call.name(), "FORECAST.LINEAR" | "FORECAST");
    let query = if forecast { Some(call.value(0)?) } else { None };
    if let Some(value) = &query
        && !matches!(value, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, value, 0)
    {
        return Ok(error);
    }
    let first = usize::from(forecast);
    let a = match call.positions(first)? {
        Ok(a) => a,
        Err(error) => return Ok(error),
    };
    let b = match call.positions(first + 1)? {
        Ok(b) => b,
        Err(error) => return Ok(error),
    };
    let count = a.rows() as u64 * a.columns() as u64;
    if count != b.rows() as u64 * b.columns() as u64 {
        return Ok(call
            .fail(ErrorKind::NotAvailable, "paired_position_count_mismatch")
            .into());
    }
    let (mut ay, mut bx) = (Vec::new(), Vec::new());
    for i in 0..count {
        let va = a.get((i / a.columns() as u64) as usize, (i % a.columns() as u64) as usize)?;
        let vb = b.get((i / b.columns() as u64) as usize, (i % b.columns() as u64) as usize)?;
        let y = match numeric(call, va, first) {
            Ok(n) => n,
            Err(error) => return Ok(error),
        };
        let x = match numeric(call, vb, first + 1) {
            Ok(n) => n,
            Err(error) => return Ok(error),
        };
        if let (Some(y), Some(x)) = (y, x) {
            ay.push(y);
            bx.push(x);
        }
    }
    let name = call.name();
    let minimum = if matches!(name, "COVARIANCE.P" | "COVAR") {
        1
    } else if name == "STEYX" {
        3
    } else {
        2
    };
    if ay.len() < minimum {
        return Ok(call.fail(ErrorKind::Div0, "insufficient_numeric_pairs").into());
    }
    let (y, x) = (Centered::new(&ay), Centered::new(&bx));
    let yy = y.deviations.iter().map(|d| d * d).sum::<f64>();
    let xx = x.deviations.iter().map(|d| d * d).sum::<f64>();
    let xy = x.deviations.iter().zip(&y.deviations).map(|(x, y)| x * y).sum::<f64>();
    if name.starts_with("COVARIANCE") || name == "COVAR" {
        let divisor = ay.len() as f64 - f64::from(name.ends_with('S'));
        let covariance = ((xy / divisor) * x.scale) * y.scale;
        return Ok(finish(
            call,
            if !covariance.is_finite() || (covariance == 0.0 && xy != 0.0) {
                ((xy / divisor) * y.scale) * x.scale
            } else {
                covariance
            },
        ));
    }
    if xx == 0.0 || (matches!(name, "CORREL" | "PEARSON" | "RSQ") && yy == 0.0) {
        return Ok(call.fail(ErrorKind::Div0, "zero_spread").into());
    }
    let beta = xy / xx;
    if let Some(input) = query {
        return transform(call, &input, |value| match number(call, value, 0) {
            Ok(n) => finish(call, prediction(beta, &x, &y, n)),
            Err(error) => error,
        });
    }
    let result = match name {
        "CORREL" | "PEARSON" | "RSQ" => {
            let r = ((xy / xx.sqrt()) / yy.sqrt()).clamp(-1.0, 1.0);
            if name == "RSQ" { r * r } else { r }
        }
        "SLOPE" => slope(beta, &x, &y),
        "INTERCEPT" => prediction(beta, &x, &y, 0.0),
        "STEYX" => {
            let residual = y
                .deviations
                .iter()
                .zip(&x.deviations)
                .map(|(y, x)| (y - beta * x).powi(2))
                .sum::<f64>();
            (residual / (ay.len() - 2) as f64).sqrt() * y.scale
        }
        _ => unreachable!(),
    };
    Ok(finish(call, result))
}
