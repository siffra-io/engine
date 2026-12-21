//! R212: form the z statistic without materializing scale squared.
use super::distribution_location::standardize;
use super::distribution_math::normal_sf;
use super::numeric::{finish, number};
use super::statistical_moments::Centered;
use crate::{Call, EngineError, ErrorKind, Value};

pub(super) fn z_test(call: &mut Call<'_, '_>, data: &[f64]) -> Result<Value, EngineError> {
    let target = call.value(1)?;
    let target = match number(call, &target, 1) {
        Ok(value) => value,
        Err(error) => return Ok(error),
    };
    if data.is_empty() {
        return Ok(call.fail(ErrorKind::NotAvailable, "no_numeric_values").into());
    }
    let centered = Centered::new(data);
    let score = if call.len() > 2 {
        let sigma = call.value(2)?;
        let sigma = match number(call, &sigma, 2) {
            Ok(value) => value,
            Err(error) => return Ok(error),
        };
        if sigma <= 0.0 {
            return Ok(call.fail(ErrorKind::Num, "nonpositive_standard_deviation").into());
        }
        standardize(centered.value(0.0), target, sigma)
    } else {
        if data.len() < 2 {
            return Ok(call.fail(ErrorKind::Div0, "insufficient_numeric_values").into());
        }
        let ss = centered.deviations.iter().map(|value| value * value).sum::<f64>();
        let normalized_deviation = (ss / (data.len() - 1) as f64).sqrt();
        if normalized_deviation == 0.0 {
            return Ok(call.fail(ErrorKind::Div0, "nonpositive_standard_deviation").into());
        }
        // Both the mean's offset and sample deviation use the same scale,
        // which cancels before either a square or a product can overflow.
        -centered.offset(target) / normalized_deviation
    };
    Ok(finish(call, normal_sf(score * (data.len() as f64).sqrt())))
}
