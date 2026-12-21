//! R174: reduce immediate Numbers through the existing sparse range reader.
use super::aggregate::invalid;
use super::combinatorics::choose_count;
use super::numeric::finish;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

fn gcd(mut a: f64, mut b: f64) -> f64 {
    while b != 0.0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}

pub(crate) fn integer_reduce(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    let mut result = if name == "GCD" { 0.0 } else { 1.0 };
    let mut total = 0.0;
    let mut seen = false;
    for argument in 0..call.len() {
        let mut bad = None;
        let mut domain = false;
        call.each(argument, &mut |value| match value {
            Value::Literal(Literal::Number(n)) => {
                if *n < 0.0 || !n.is_finite() {
                    domain = true;
                    return;
                }
                seen = true;
                let n = n.trunc();
                if domain {
                    return;
                }
                result = match name.as_str() {
                    "GCD" => gcd(result, n),
                    "LCM" => {
                        if result == 0.0 || n == 0.0 {
                            0.0
                        } else {
                            (result / gcd(result, n)) * n
                        }
                    }
                    _ => match choose_count(total, n) {
                        Ok(ways) => {
                            total += n;
                            result * ways
                        }
                        Err(_) => {
                            domain = true;
                            result
                        }
                    },
                };
                if !result.is_finite() {
                    domain = true;
                }
            }
            Value::Empty => {}
            other => {
                if bad.is_none() {
                    bad = Some(other.clone());
                }
            }
        })?;
        if let Some(bad) = bad {
            return Ok(invalid(call, bad, argument));
        }
        if domain {
            return Ok(call
                .fail(ErrorKind::Num, "nonnegative_integer_domain_or_overflow")
                .argument(argument as u32 + 1)
                .into());
        }
    }
    Ok(finish(call, if !seen && name == "LCM" { 0.0 } else { result }))
}
