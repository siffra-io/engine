//! S6: delimiter selection and splitting, contained in Lists or Arrays.
use super::text_common::{bad, bool_arg, boundaries, number_arg, output, text, text_arg};
use super::text_pattern::{pattern, prefix, units};
use super::transform::transform_at;
use crate::array::Array;
use crate::list::List;
use crate::{Call, EngineError, ErrorKind, Slot, Value};
use std::cell::Cell;

fn hits(source: &[String], needle: &[super::text_pattern::TextPart], reverse: bool) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    if reverse {
        let mut limit = source.len();
        for from in (0..=source.len()).rev() {
            if let Some(end) = prefix(source, needle, from)
                && end <= limit
                && end > from
            {
                result.push((from, end));
                limit = from;
            }
        }
    } else {
        let mut from = 0;
        while from < source.len() {
            if let Some(end) = prefix(source, needle, from)
                && end > from
            {
                result.push((from, end));
                from = end;
            } else {
                from += 1;
            }
        }
    }
    result
}
pub(crate) fn text_side(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if matches!(input, Value::Error(_)) {
        return Ok(input);
    }
    let delimiter = match text_arg(call, 1, "")? {
        Ok(t) => t,
        Err(e) => return Ok(e),
    };
    let instance = match number_arg(call, 2, 1.0)? {
        Ok(n) => n.trunc(),
        Err(e) => return Ok(e),
    };
    let mode = match number_arg(call, 3, 0.0)? {
        Ok(n) => n.trunc(),
        Err(e) => return Ok(e),
    };
    let match_end = match number_arg(call, 4, 0.0)? {
        Ok(n) => n.trunc(),
        Err(e) => return Ok(e),
    };
    if instance == 0.0 || ![0.0, 1.0].contains(&mode) || ![0.0, 1.0].contains(&match_end) {
        return Ok(bad(call, 0, "invalid_text_mode_or_instance"));
    }
    let after = call.name() == "TEXTAFTER";
    let needs = Cell::new(false);
    let result = transform_at(call, &input, 0, |value| {
        let source = match text(call, value, 0) {
            Ok(t) => t,
            Err(e) => return e,
        };
        side_value(call, source, &delimiter, instance, mode, match_end, after).unwrap_or_else(|| {
            needs.set(true);
            call.fail(ErrorKind::NotAvailable, "text_delimiter_not_found")
                .argument(2)
                .into()
        })
    })?;
    if needs.get() && call.len() > 5 && !call.is_omitted(5) {
        let fallback = call.value(5)?;
        transform_at(call, &input, 0, |value| {
            let source = match text(call, value, 0) {
                Ok(t) => t,
                Err(e) => return e,
            };
            side_value(call, source, &delimiter, instance, mode, match_end, after).unwrap_or_else(|| match &fallback {
                Value::Literal(crate::Literal::Text(t)) => output(call, t.to_string()),
                _ => fallback.clone(),
            })
        })
    } else {
        Ok(result)
    }
}

fn side_value(
    call: &Call<'_, '_>,
    source: &str,
    delimiter: &str,
    instance: f64,
    mode: f64,
    match_end: f64,
    after: bool,
) -> Option<Value> {
    let points = boundaries(source);
    let n = points.len() - 1;
    if (n > 0 && instance.abs() > n as f64) || (n == 0 && match_end == 1.0) {
        return Some(bad(call, 2, "invalid_instance"));
    }
    let found = if delimiter.is_empty() {
        Some(if instance < 0.0 { (n, n) } else { (0, 0) })
    } else {
        let mut found = hits(
            &units(source, mode == 1.0),
            &pattern(delimiter, mode == 1.0, false),
            instance < 0.0,
        );
        if match_end == 1.0 {
            found.push(if instance < 0.0 { (0, 0) } else { (n, n) });
        }
        found.get(instance.abs() as usize - 1).copied()
    };
    found.map(|(from, to)| {
        output(
            call,
            if after {
                source[points[to]..].into()
            } else {
                source[..points[from]].into()
            },
        )
    })
}

fn split_rows(source: &str, column: Option<&str>, row: Option<&str>, ignore: bool, folded: bool) -> Vec<Vec<String>> {
    let points = boundaries(source);
    let input = units(source, folded);
    let column = column.map(|s| pattern(s, folded, false));
    let row = row.map(|s| pattern(s, folded, false));
    let (mut result, mut line) = (Vec::new(), Vec::new());
    let (mut cursor, mut field_start, mut row_start) = (0, 0, 0);
    while cursor < input.len() {
        // Excel gives the column delimiter priority, including overlaps with a row delimiter.
        let col_end = column
            .as_ref()
            .and_then(|p| prefix(&input, p, cursor))
            .filter(|end| *end > cursor);
        let row_end = if col_end.is_none() {
            row.as_ref()
                .and_then(|p| prefix(&input, p, cursor))
                .filter(|end| *end > cursor)
        } else {
            None
        };
        if let Some(end) = col_end.or(row_end) {
            let part = &source[points[field_start]..points[cursor]];
            if !ignore || !part.is_empty() {
                line.push(part.to_owned());
            }
            if row_end.is_some() {
                if !ignore || cursor > row_start {
                    result.push(line);
                    line = Vec::new();
                }
                row_start = end;
            }
            field_start = end;
            cursor = end;
        } else {
            cursor += 1;
        }
    }
    let part = &source[points[field_start]..];
    if !ignore || !part.is_empty() {
        line.push(part.to_owned());
    }
    if !ignore || source.len() > points[row_start] {
        result.push(line);
    }
    result
}
pub(crate) fn split_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if matches!(input, Value::Error(_)) {
        return Ok(input);
    }
    let column = if call.is_omitted(1) {
        None
    } else {
        match text_arg(call, 1, "")? {
            Ok(t) if !t.is_empty() => Some(t),
            Ok(_) => return Ok(bad(call, 1, "empty_delimiter")),
            Err(e) => return Ok(e),
        }
    };
    let row = if call.len() > 2 && !call.is_omitted(2) {
        match text_arg(call, 2, "")? {
            Ok(t) if !t.is_empty() => Some(t),
            Ok(_) => return Ok(bad(call, 2, "empty_delimiter")),
            Err(e) => return Ok(e),
        }
    } else {
        None
    };
    if row.is_none() && column.is_none() {
        return Ok(bad(call, 1, "missing_delimiters"));
    }
    let ignore = match bool_arg(call, 3, false)? {
        Ok(b) => b,
        Err(e) => return Ok(e),
    };
    let mode = match number_arg(call, 4, 0.0)? {
        Ok(n) if [0.0, 1.0].contains(&n.trunc()) => n.trunc(),
        Ok(_) => return Ok(bad(call, 4, "invalid_match_mode")),
        Err(e) => return Ok(e),
    };
    let input_rows = |source: &str| split_rows(source, column.as_deref(), row.as_deref(), ignore, mode == 1.0);
    let needs_for = |value: &Value| {
        if let Ok(t) = text(call, value, 0) {
            let rows = input_rows(t);
            let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
            rows.iter().any(|r| r.len() < columns)
        } else {
            false
        }
    };
    let needs_pad = match &input {
        Value::List(list) => list.iter().any(|slot| needs_for(slot.value().unwrap_or(&Value::Empty))),
        Value::Array(array) => array
            .filled_cells()
            .any(|(_, slot)| needs_for(slot.value().unwrap_or(&Value::Empty))),
        value => needs_for(value),
    };
    let pad = if needs_pad && call.len() > 5 && !call.is_omitted(5) {
        let pad = call.value(5)?;
        if !matches!(pad, Value::Empty | Value::Literal(_) | Value::Error(_)) {
            return Ok(bad(call, 5, "expected_scalar_padding"));
        }
        match pad {
            Value::Literal(crate::Literal::Text(t)) => output(call, t.to_string()),
            value => value,
        }
    } else {
        Value::Empty
    };
    super::transform::try_transform(call, &input, |value| {
        let source = match text(call, value, 0) {
            Ok(t) if !t.is_empty() => t,
            Ok(_) => return Ok(bad(call, 0, "empty_split_text")),
            Err(e) => return Ok(e),
        };
        let rows = input_rows(source);
        if rows.iter().all(Vec::is_empty) {
            return Ok(call.fail(ErrorKind::Calc, "empty_split_result").into());
        }
        if row.is_none() {
            let mut list = List::new();
            for t in rows.into_iter().flatten() {
                list.push(Slot::new(output(call, t)))?;
            }
            return Ok(list.into());
        }
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut array = match Array::new(rows.len(), columns) {
            Ok(a) => a,
            Err(_) => return Ok(bad(call, 0, "split_result_too_large")),
        };
        for (r, line) in rows.into_iter().enumerate() {
            for c in 0..columns {
                array.set(
                    r,
                    c,
                    Slot::new(
                        line.get(c)
                            .map(|t| output(call, t.clone()))
                            .unwrap_or_else(|| pad.clone()),
                    ),
                )?;
            }
        }
        Ok(array.into())
    })
}
