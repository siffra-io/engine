//! R238: TEXT and FIXED. The value as a cell shows it, written by the
//! host's formatter (`format_host`): the engine has none of its own.
use super::decimal_round::decimal;
use super::numeric::{number, snap_integer};
use super::text_common::{bad, bool_arg, number_arg, output, text_arg};
use super::transform::transform;
use crate::eval::written_reference;
use crate::format_host::{FormatAsk, FormatValue, Formatter};
use crate::read::Place;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

/// FIXED's decimals, as Excel limits them.
const MAX_DECIMALS: f64 = 127.0;

fn unavailable(call: &Call<'_, '_>) -> Value {
    call.fail(ErrorKind::NotAvailable, "not_available_yet").into()
}

fn now(call: &Call<'_, '_>) -> f64 {
    call.eval
        .doc
        .calc
        .context
        .map_or(f64::NAN, crate::RecalcContext::local_millis)
}

/// `[Relative]` ("3 days ago") reads the day: a cell may show it, a text
/// never holds it.
fn reads_the_day(code: &str) -> bool {
    code.trim_start()
        .get(..10)
        .is_some_and(|start| start.eq_ignore_ascii_case("[relative]"))
}

/// The format code of the cell the first argument names, when it names one
/// slot: the slot's shown style (R63), then the named style its look is
/// based on (R226). None is Automatic.
fn cell_code(call: &Call<'_, '_>) -> Option<String> {
    let reference = written_reference(call.arguments.first()?)?;
    let doc = call.eval.doc;
    let Place::Slot(at) = doc.place(reference, call.eval.ctx) else {
        return None;
    };
    let look = doc.styles().look(doc.shown_style(&at).ok()??)?;
    let format = look.number_format.or_else(|| {
        let named = doc.named_style(look.based_on?)?;
        doc.styles().look(named.look)?.number_format
    })?;
    doc.styles().format(format).map(str::to_owned)
}

fn shown(call: &Call<'_, '_>, formatter: Formatter, code: &str, cell: bool, value: FormatValue<'_>) -> Value {
    let ask = FormatAsk {
        code,
        value,
        cell,
        now: now(call),
    };
    match formatter(&ask) {
        Some(text) => output(call, text),
        None => call
            .fail(ErrorKind::Value, "bad_format")
            .argument(2)
            .with(Value::text(code))
            .into(),
    }
}

/// `TEXT(value, [format])`: the value written the way a cell with that
/// format shows it. With no format, a value read from one cell follows
/// that cell's format and any other value is Automatic.
pub(crate) fn text_format(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let Some(formatter) = call.eval.doc.calc.formatter else {
        return Ok(unavailable(call));
    };
    let given = call.len() > 1 && !call.is_omitted(1);
    let code = if given {
        match text_arg(call, 1, "")? {
            Ok(code) if reads_the_day(&code) => {
                return Ok(call
                    .fail(ErrorKind::Value, "bad_format")
                    .argument(2)
                    .with(Value::text(&code))
                    .into());
            }
            Ok(code) => code,
            Err(error) => return Ok(error),
        }
    } else {
        cell_code(call).unwrap_or_default()
    };
    let value = call.value(0)?;
    transform(call, &value, |item| match item {
        Value::Empty => Value::text(""),
        Value::Error(_) => item.clone(),
        Value::Literal(literal) => match literal {
            Literal::Boolean(true) => Value::text("TRUE"),
            Literal::Boolean(false) => Value::text("FALSE"),
            // Text with no format is itself; a format may have a text
            // section.
            Literal::Text(_) if code.is_empty() => item.clone(),
            Literal::Text(text) => shown(call, formatter, &code, !given, FormatValue::Text(text)),
            Literal::Number(n) => shown(call, formatter, &code, !given, FormatValue::Number(*n)),
            Literal::Date(n) => shown(call, formatter, &code, !given, FormatValue::Date(*n)),
            Literal::Time(n) => shown(call, formatter, &code, !given, FormatValue::Time(*n)),
            Literal::DateTime(n) => shown(call, formatter, &code, !given, FormatValue::DateTime(*n)),
            Literal::Duration(n) => shown(call, formatter, &code, !given, FormatValue::Duration(*n)),
        },
        _ => bad(call, 0, "unsupported_nested_value"),
    })
}

/// `FIXED(number, [decimals], [no_commas])`: the number rounded to that
/// many decimals (2 when left out; negative rounds left of the point) as
/// Text, with thousands separators unless `no_commas` is TRUE.
pub(crate) fn fixed(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let Some(formatter) = call.eval.doc.calc.formatter else {
        return Ok(unavailable(call));
    };
    let decimals = match number_arg(call, 1, 2.0)? {
        Ok(decimals) => decimals.trunc(),
        Err(error) => return Ok(error),
    };
    if decimals > MAX_DECIMALS {
        return Ok(call.fail(ErrorKind::Value, "too_many_decimals").argument(2).into());
    }
    let plain = match bool_arg(call, 2, false)? {
        Ok(plain) => plain,
        Err(error) => return Ok(error),
    };
    let mut code = String::from(if plain { "0" } else { "#,##0" });
    if decimals > 0.0 {
        code.push('.');
        code.push_str(&"0".repeat(decimals as usize));
    }
    let value = call.value(0)?;
    transform(call, &value, |item| {
        if let Value::Error(_) = item {
            return item.clone();
        }
        let n = match number(call, item, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        let rounded = decimal(
            n,
            decimals,
            |n| {
                if n < 4_503_599_627_370_496.0 {
                    (snap_integer(n * 2.0) / 2.0).round()
                } else {
                    n.round()
                }
            },
            false,
        );
        shown(call, formatter, &code, false, FormatValue::Number(rounded))
    })
}
