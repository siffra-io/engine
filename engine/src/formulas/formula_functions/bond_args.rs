//! R214: strongly typed security inputs, scalar controls, one-level results.
use super::date_args::date;
use super::numeric::{finish, number};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(crate) fn bonds(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    let date_mask: u16 = match name.as_str() {
        "AMORLINC" | "AMORDEGRC" => 0b110,
        "ACCRINT" | "PRICEMAT" | "YIELDMAT" | "ODDLPRICE" | "ODDLYIELD" => 0b111,
        "ODDFPRICE" | "ODDFYIELD" => 0b1111,
        _ => 0b11,
    };
    let read = |call: &Call<'_, '_>, value: &Value, i: usize| {
        if date_mask & (1 << i) != 0 {
            date(call, value, i).map(|d| d as f64)
        } else if name == "ACCRINT" && i == 7 {
            match value {
                Value::Literal(Literal::Boolean(b)) => Ok(f64::from(*b)),
                Value::Error(_) => Err(value.clone()),
                _ => Err(call
                    .fail(ErrorKind::Value, "expected_boolean")
                    .argument(8)
                    .received(value)
                    .into()),
            }
        } else {
            number(call, value, i)
        }
    };
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(e) = read(call, &input, 0)
    {
        return Ok(e);
    }
    let mut args = [0.0; 9];
    if name == "ACCRINT" {
        args[4] = 1000.0;
        args[7] = 1.0;
    }
    if name == "ACCRINTM" {
        args[3] = 1000.0;
    }
    for (i, arg) in args.iter_mut().enumerate().take(call.len()).skip(1) {
        // An omitted date never stands for day 0 (1970-01-01): it reads as
        // Empty, which a date slot refuses with #VALUE!.
        let dated = date_mask & (1 << i) != 0;
        if dated || !call.is_omitted(i) {
            let value = if call.is_omitted(i) {
                Value::Empty
            } else {
                call.value(i)?
            };
            *arg = match read(call, &value, i) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
        }
    }
    transform(call, &input, |value| {
        let mut args = args;
        args[0] = match read(call, value, 0) {
            Ok(v) => v,
            Err(e) => return e,
        };
        match calculate(&name, args) {
            Ok(n) if name == "COUPNCD" || name == "COUPPCD" => super::date_args::result(call, Some(n as i64), 0),
            Ok(n) => finish(call, n),
            Err(kind) => call.fail(kind, "invalid_security_arguments").into(),
        }
    })
}

fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    match name {
        "PRICE" | "YIELD" | "DURATION" | "MDURATION" => super::bond_regular::calculate(name, a),
        "COUPDAYBS" | "COUPDAYS" | "COUPDAYSNC" | "COUPNCD" | "COUPNUM" | "COUPPCD" => {
            super::bond_coupon::calculate(name, a)
        }
        "ODDFPRICE" | "ODDFYIELD" | "ODDLPRICE" | "ODDLYIELD" => super::bond_odd::calculate(name, a),
        "ACCRINT" | "ACCRINTM" => super::bond_accrual::calculate(name, a),
        "AMORLINC" | "AMORDEGRC" => super::bond_depreciation::calculate(name, a),
        _ => super::bond_simple::calculate(name, a),
    }
}

pub(super) fn basis(n: f64) -> Result<u8, ErrorKind> {
    if (0.0..5.0).contains(&n) {
        Ok(n.trunc() as u8)
    } else {
        Err(ErrorKind::Num)
    }
}

pub(super) fn frequency(n: f64) -> Result<u8, ErrorKind> {
    match n.trunc() {
        1.0 => Ok(1),
        2.0 => Ok(2),
        4.0 => Ok(4),
        _ => Err(ErrorKind::Num),
    }
}
