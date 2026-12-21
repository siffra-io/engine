//! R190: bounded integer bits and typed DELTA/GESTEP comparisons.
use super::numeric::with_settings;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn engineering_bits(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    if matches!(name.as_str(), "DELTA" | "GESTEP") && call.is_omitted(0) {
        return Ok(call
            .fail(ErrorKind::NotAvailable, "missing_required_argument")
            .argument(1)
            .into());
    }
    with_settings(call, &[0.0, 0.0], |n| {
        if name == "DELTA" {
            return Ok(f64::from(n[0] == n[1]));
        }
        if name == "GESTEP" {
            return Ok(f64::from(n[0] >= n[1]));
        }
        const MAX: u64 = (1 << 48) - 1;
        let whole = |n: f64| n.fract() == 0.0 && (0.0..=MAX as f64).contains(&n);
        if !whole(n[0]) {
            return Err(ErrorKind::Num);
        }
        let a = n[0] as u64;
        if matches!(name.as_str(), "BITAND" | "BITOR" | "BITXOR") {
            if !whole(n[1]) {
                return Err(ErrorKind::Num);
            }
            let b = n[1] as u64;
            return Ok(match name.as_str() {
                "BITAND" => a & b,
                "BITOR" => a | b,
                _ => a ^ b,
            } as f64);
        }
        let shift = n[1].trunc();
        if shift.abs() > 53.0 {
            return Err(ErrorKind::Num);
        }
        let left = (name == "BITLSHIFT") == (shift >= 0.0);
        let shift = shift.abs() as u32;
        if left {
            if a > (MAX >> shift) {
                return Err(ErrorKind::Num);
            }
            Ok((a << shift) as f64)
        } else {
            Ok((a >> shift) as f64)
        }
    })
}
