//! R215: complex arithmetic, with first-input transforms and whole-data reductions.
use super::complex_print::output;
use super::complex_total::ComplexTotal;
use super::complex_value::Complex;
use super::numeric::{finish, number};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(crate) fn complex(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    match name.as_str() {
        "IMSUM" | "IMPRODUCT" => return reduce(call, name == "IMPRODUCT"),
        "COMPLEX" => return construct(call),
        _ => {}
    }
    let input = call.value(0)?;
    // Scalar input errors take precedence over scalar controls.
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = Complex::read(call, &input, 0)
    {
        return Ok(error);
    }
    for index in 0..call.len() {
        if call.is_omitted(index) {
            return Ok(call
                .fail(ErrorKind::NotAvailable, "missing_required_argument")
                .argument(index as u32 + 1)
                .into());
        }
    }
    let second = if matches!(name.as_str(), "IMSUB" | "IMDIV") {
        let value = call.value(1)?;
        match Complex::read(call, &value, 1) {
            Ok(value) => Some(value),
            Err(error) => return Ok(error),
        }
    } else {
        None
    };
    let power = if name == "IMPOWER" {
        let value = call.value(1)?;
        match number(call, &value, 1) {
            Ok(value) => value,
            Err(error) => return Ok(error),
        }
    } else {
        0.0
    };
    transform(call, &input, |value| {
        let mut z = match Complex::read(call, value, 0) {
            Ok(z) => z,
            Err(error) => return error,
        };
        if let Some(b) = second {
            z.suffix = match z.same_suffix(b) {
                Ok(suffix) => suffix,
                Err(kind) => return call.fail(kind, "mixed_complex_suffixes").into(),
            };
            return output(call, if name == "IMSUB" { z.sub(b) } else { z.div(b) });
        }
        unary(call, &name, z, power)
    })
}

fn unary(call: &Call<'_, '_>, name: &str, z: Complex, power: f64) -> Value {
    let result = match name {
        "IMREAL" => return finish(call, z.re),
        "IMAGINARY" => return finish(call, z.im),
        "IMABS" => return finish(call, z.re.hypot(z.im)),
        "IMARGUMENT" => {
            return if z.zero() {
                call.fail(ErrorKind::Div0, "zero_complex_argument").into()
            } else {
                finish(call, z.im.atan2(z.re))
            };
        }
        "IMCONJUGATE" => Complex { im: -z.im, ..z },
        "IMSQRT" => z.sqrt(),
        "IMEXP" => z.exp(),
        "IMPOWER" => {
            if z.zero() {
                if power <= 0.0 {
                    return call.fail(ErrorKind::Num, "zero_complex_power").into();
                }
                z
            } else {
                complex_power(z, power)
            }
        }
        "IMLN" | "IMLOG10" | "IMLOG2" => {
            if z.zero() {
                return call.fail(ErrorKind::Num, "zero_complex_logarithm").into();
            }
            let divisor = match name {
                "IMLOG10" => std::f64::consts::LN_10,
                "IMLOG2" => std::f64::consts::LN_2,
                _ => 1.0,
            };
            Complex {
                re: z.log_abs() / divisor,
                im: z.im.atan2(z.re) / divisor,
                ..z
            }
        }
        "IMSIN" => z.sin(),
        "IMCOS" => z.cos(),
        "IMTAN" => z.tan(false),
        "IMCOT" => z.tan(true),
        "IMSINH" => z.sinh(),
        "IMCOSH" => z.cosh(),
        "IMCSC" | "IMCSCH" | "IMSEC" | "IMSECH" => z.reciprocal_trig(name),
        _ => unreachable!("fixed complex function table"),
    };
    output(call, result)
}

fn complex_power(z: Complex, power: f64) -> Complex {
    if power == 0.5 {
        return z.sqrt();
    }
    if z.im == 0.0 && z.re > 0.0 {
        return Complex {
            re: z.re.powf(power),
            im: 0.0,
            ..z
        };
    }
    if z.im == 0.0 && z.re < 0.0 && (2.0 * power).fract() == 0.0 && power.abs() < 1e15 {
        let magnitude = (-z.re).powf(power);
        return match (2.0 * power).rem_euclid(4.0) as u32 {
            0 => Complex {
                re: magnitude,
                im: 0.0,
                ..z
            },
            1 => Complex {
                re: 0.0,
                im: magnitude,
                ..z
            },
            2 => Complex {
                re: -magnitude,
                im: 0.0,
                ..z
            },
            _ => Complex {
                re: 0.0,
                im: -magnitude,
                ..z
            },
        };
    }
    if power.fract() == 0.0 {
        // Binary64 integers can exceed machine integer widths. Halving the
        // represented integer takes at most 1,024 steps, preserving the exact
        // i/-1 axes even for enormous powers without multiplying by pi.
        let mut n = power.abs();
        let mut factor = if power < 0.0 { Complex::new(1.0, 0.0).div(z) } else { z };
        // 1, -1, i and -i repeat every fourth power, and their products are
        // exact, so only the power's remainder by 4 matters.
        let axis = |c: f64| c == 0.0 || c.abs() == 1.0;
        if axis(factor.re) && axis(factor.im) && (factor.re == 0.0) != (factor.im == 0.0) {
            n %= 4.0;
        }
        let mut result = Complex { re: 1.0, im: 0.0, ..z };
        while n > 0.0 {
            if n % 2.0 == 1.0 {
                result = result.mul(factor);
            }
            n = (n * 0.5).floor();
            if n != 0.0 {
                factor = factor.mul(factor);
                // The top bit always multiplies the last factor in, so an
                // overflowed factor already decides the answer (#NUM!).
                if !factor.finite() {
                    return factor;
                }
            }
        }
        return result;
    }
    // DLMF4.2: the principal power exp(p*(ln|z|+i*arg(z))).
    let logarithm = power * z.log_abs();
    let angle = power * z.im.atan2(z.re);
    Complex {
        re: logarithm,
        im: angle,
        ..z
    }
    .exp()
}

fn construct(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    for index in 0..2 {
        if call.is_omitted(index) {
            return Ok(call
                .fail(ErrorKind::NotAvailable, "missing_required_argument")
                .argument(index as u32 + 1)
                .into());
        }
    }
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(error);
    }
    let imaginary = call.value(1)?;
    let imaginary = match number(call, &imaginary, 1) {
        Ok(n) => n,
        Err(error) => return Ok(error),
    };
    let suffix = if call.len() < 3 || call.is_omitted(2) {
        'i'
    } else {
        let value = call.value(2)?;
        match value {
            Value::Empty => 'i',
            Value::Literal(Literal::Text(t)) if t.is_empty() || t.as_ref() == "i" => 'i',
            Value::Literal(Literal::Text(t)) if t.as_ref() == "j" => 'j',
            Value::Error(_) => return Ok(value),
            _ => {
                return Ok(call
                    .fail(ErrorKind::Value, "expected_i_or_j_suffix")
                    .argument(3)
                    .received(&value)
                    .into());
            }
        }
    };
    transform(call, &input, |value| match number(call, value, 0) {
        Ok(re) => output(
            call,
            Complex {
                re,
                im: imaginary,
                suffix: Some(suffix),
            },
        ),
        Err(error) => error,
    })
}

fn reduce(call: &mut Call<'_, '_>, product: bool) -> Result<Value, EngineError> {
    let mut total = ComplexTotal::new(product);
    let mut seen = false;
    for index in 0..call.len() {
        if call.is_omitted(index) {
            return Ok(call
                .fail(ErrorKind::NotAvailable, "missing_required_argument")
                .argument(index as u32 + 1)
                .into());
        }
        let mut bad = None;
        call.each(index, &mut |value| {
            if bad.is_some() {
                return;
            }
            let z = match Complex::parse_value(value) {
                Ok(z) => z,
                Err(kind) => {
                    bad = Some((kind, value.clone()));
                    return;
                }
            };
            if let Err(kind) = total.push(z) {
                bad = Some((kind, value.clone()));
                return;
            }
            seen = true;
        })?;
        if let Some((kind, value)) = bad {
            return Ok(if matches!(value, Value::Error(_)) {
                value
            } else {
                call.fail(kind, "expected_compatible_complex_number")
                    .argument(index as u32 + 1)
                    .received(&value)
                    .into()
            });
        }
    }
    let total = if seen { total.finish() } else { Complex::new(0.0, 0.0) };
    Ok(output(call, total))
}
