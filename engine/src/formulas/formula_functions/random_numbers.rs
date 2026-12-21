//! R207: deterministic draws and integer sampling over Number arithmetic.
use crate::{Call, ErrorKind, Value};

pub(super) fn bits(call: &Call<'_, '_>) -> Result<u64, Value> {
    call.random_bits()
        .ok_or_else(|| call.fail(ErrorKind::Num, "missing_recalculation_context").into())
}

pub(super) fn unit(call: &Call<'_, '_>) -> Result<f64, Value> {
    bits(call).map(|bits| (bits >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0))
}

pub(super) fn real(call: &Call<'_, '_>, lower: f64, upper: f64) -> Result<f64, Value> {
    let unit = unit(call)?;
    let span = upper - lower;
    let value = if span.is_finite() {
        span.mul_add(unit, lower)
    } else {
        // Opposite-sign endpoints: each product and their sum stays finite.
        lower * (1.0 - unit) + upper * unit
    };
    Ok(value.max(lower).min(upper.next_down()))
}

pub(super) fn integer(call: &Call<'_, '_>, lower: f64, upper: f64) -> Result<f64, Value> {
    // Every integer here is exactly representable. Sample all 64 random bits,
    // rejecting the short remainder rather than biasing non-power-of-two ranges.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    if lower >= -EXACT && upper <= EXACT {
        let first = lower as i64;
        let count = (i128::from(upper as i64) - i128::from(first) + 1) as u64;
        let threshold = count.wrapping_neg() % count;
        for _ in 0..128 {
            let draw = bits(call)?;
            if draw >= threshold {
                return Ok((i128::from(first) + i128::from(draw % count)) as f64);
            }
        }
        return Err(call.fail(ErrorKind::Num, "random_sampling_non_convergence").into());
    }
    if lower == upper {
        bits(call)?;
        return Ok(lower);
    }
    // Beyond 2^53, Number cannot represent unit-spaced integers. Keep the
    // existing binary64 domain and return a representable whole Number.
    let unit = unit(call)?;
    let span = upper - lower;
    let value = if span.is_finite() {
        (span + 1.0).mul_add(unit, lower)
    } else {
        lower * (1.0 - unit) + upper * unit
    };
    Ok(value.floor().max(lower).min(upper))
}
