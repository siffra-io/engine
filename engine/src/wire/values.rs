//! R111: one value, a kind byte and its payload.

use std::collections::BTreeMap;

use crate::address::Keys;
use crate::array::Array;
use crate::error::{EngineError, Question};
use crate::kinds::ValueKind;
use crate::limits::MAX_DEPTH;
use crate::list::List;
use crate::object::Object;
use crate::shared::{Shared, Text};
use crate::slot::{Input, Slot};
use crate::table::{Field, FieldId, Table};
use crate::value::{ErrorValue, Literal, Reason, Value};
use crate::wire::answer::bool_byte;
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::{error_byte, error_of, kind};
use crate::wire::references::{KeyTable, read_address, write_address};

/// A position counted from 1 (R44).
pub(crate) fn one(position: u32) -> u32 {
    position.saturating_add(1)
}

/// A position read as counted from 1: 0 doesn't read.
pub(crate) fn from_one(position: u32) -> Result<u32, EngineError> {
    position.checked_sub(1).ok_or_else(malformed)
}

/// Writes one value (R111). A Grid is never sent whole: it answers `invalid_shape` (R111), and a date or
/// time that doesn't fit its 4 bytes is open. A formula inside a value
/// goes as its text (kind 14); a compiled one is printed by the engine
/// before it is written, so one that reaches here answers `invalid_shape`.
pub(crate) fn write_value(w: &mut ByteWriter, value: &Value, keys: &Keys) -> Result<(), EngineError> {
    match value {
        Value::Empty => w.u8(kind::EMPTY),
        // R182: a function value never leaves its formula; one that would
        // goes as the `#CALC!` it reads as.
        Value::Function(_) => write_value(w, &Value::error(crate::kinds::ErrorKind::Calc), keys)?,
        Value::Literal(literal) => write_literal(w, literal)?,
        Value::Error(error) => {
            w.u8(kind::ERROR);
            w.u8(error_byte(error.kind));
            write_address(w, error.origin.as_ref(), keys);
            write_reason(w, error.reason.as_deref(), keys)?;
        }
        Value::Object(object) => {
            w.u8(kind::OBJECT);
            write_object(w, object, keys)?;
        }
        Value::List(list) => {
            w.u8(kind::LIST);
            w.count(list.len());
            for slot in list.iter() {
                write_slot_value(w, slot, keys)?;
            }
        }
        Value::Array(array) => {
            w.u8(kind::ARRAY);
            w.count(array.rows());
            w.count(array.columns());
            w.count(array.filled());
            for ((row, column), slot) in array.filled_cells() {
                w.u32(one(row as u32));
                w.u32(one(column as u32));
                write_slot_value(w, slot, keys)?;
            }
        }
        Value::Table(table) => {
            // R239: a Table with calculated fields brings their formulas,
            // and its calculated cells are Empty.
            let mut formulas = Vec::new();
            for (field, input) in table.field_formulas() {
                let Input::Text(text) = input else {
                    return Err(EngineError::InvalidShape);
                };
                formulas.push((field, text.clone()));
            }
            w.u8(if formulas.is_empty() {
                kind::TABLE
            } else {
                kind::CALCULATED_TABLE
            });
            w.count(table.fields().len());
            for field in table.fields() {
                w.u32(field.id.0);
                w.text(&field.name);
            }
            w.count(table.row_count());
            for row in 0..table.row_count() {
                for field in table.fields() {
                    match table.kept(row, field.id) {
                        Some(slot) => write_slot_value(w, &slot, keys)?,
                        None => w.u8(kind::EMPTY),
                    }
                }
            }
            if !formulas.is_empty() {
                write_field_formulas(w, &formulas);
            }
        }
        // A Grid is read only through windows (R111).
        Value::Grid(_) => return Err(EngineError::InvalidShape),
    }
    Ok(())
}

/// Calculated fields (R239): a count, then each field's id and its
/// formula's text.
pub(crate) fn write_field_formulas(w: &mut ByteWriter, formulas: &[(FieldId, String)]) {
    w.count(formulas.len());
    for (field, text) in formulas {
        w.u32(field.0);
        w.text(text);
    }
}

pub(crate) fn read_field_formulas(r: &mut ByteReader<'_>) -> Result<Vec<(FieldId, String)>, EngineError> {
    let count = r.count(8)?;
    (0..count)
        .map(|_| Ok((FieldId(r.u32()?), r.text()?.to_string())))
        .collect()
}

/// An Object's keys and values, in order (R27).
pub(crate) fn write_object(w: &mut ByteWriter, object: &Object, keys: &Keys) -> Result<(), EngineError> {
    w.count(object.len());
    for (key, slot) in object.entries() {
        w.text(key);
        write_slot_value(w, slot, keys)?;
    }
    Ok(())
}

pub(crate) fn write_slot_value(w: &mut ByteWriter, slot: &Slot, keys: &Keys) -> Result<(), EngineError> {
    match &slot.input {
        Input::Value(value) => write_value(w, value, keys),
        Input::Text(text) => {
            w.u8(kind::FORMULA);
            w.text(text);
            Ok(())
        }
        Input::Formula(_) => Err(EngineError::InvalidShape),
    }
}

fn write_literal(w: &mut ByteWriter, literal: &Literal) -> Result<(), EngineError> {
    match literal {
        Literal::Number(n) => {
            w.u8(kind::NUMBER);
            w.f64(*n);
        }
        Literal::Text(text) => {
            w.u8(kind::TEXT);
            w.text(text);
        }
        Literal::Boolean(b) => {
            w.u8(kind::BOOLEAN);
            w.u8(u8::from(*b));
        }
        Literal::Date(day) => {
            w.u8(kind::DATE);
            w.i32(date_days(*day)?);
        }
        Literal::Time(ms) => {
            w.u8(kind::TIME);
            w.u32(time_ms(*ms)?);
        }
        Literal::DateTime(ms) => {
            w.u8(kind::DATETIME);
            w.f64(*ms);
        }
        Literal::Duration(ms) => {
            w.u8(kind::DURATION);
            w.f64(*ms);
        }
    }
    Ok(())
}

/// A date's 4 bytes: whole days since 1970-01-01 (R88). One that isn't a
/// whole number of days that fits is open.
pub(crate) fn date_days(day: f64) -> Result<i32, EngineError> {
    let fits = day.fract() == 0.0 && day >= f64::from(i32::MIN) && day <= f64::from(i32::MAX);
    if fits {
        Ok(day as i32)
    } else {
        Err(EngineError::Unspecified(Question::WideDates))
    }
}

/// A time's 4 bytes: whole milliseconds since midnight (R88).
pub(crate) fn time_ms(ms: f64) -> Result<u32, EngineError> {
    let fits = ms.fract() == 0.0 && (0.0..86_400_000.0).contains(&ms);
    if fits {
        Ok(ms as u32)
    } else {
        Err(EngineError::Unspecified(Question::WideDates))
    }
}

/// Reads one value (R111). Containers count toward the depth limit (R90).
pub(crate) fn read_value(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Value, EngineError> {
    read_nested(r, keys, 0)
}

fn read_nested(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>, depth: usize) -> Result<Value, EngineError> {
    if depth > MAX_DEPTH {
        return Err(EngineError::TooDeep);
    }
    let byte = r.u8()?;
    Ok(match byte {
        kind::EMPTY => Value::Empty,
        kind::NUMBER => Value::number(finite(r.f64()?)?),
        kind::TEXT => Value::text(r.text()?),
        kind::BOOLEAN => match r.u8()? {
            0 => Value::boolean(false),
            1 => Value::boolean(true),
            _ => return Err(malformed()),
        },
        kind::DATE => Value::Literal(Literal::Date(f64::from(r.i32()?))),
        kind::TIME => {
            let ms = r.u32()?;
            if ms >= 86_400_000 {
                return Err(malformed());
            }
            Value::Literal(Literal::Time(f64::from(ms)))
        }
        kind::DATETIME => Value::Literal(Literal::DateTime(finite(r.f64()?)?)),
        kind::DURATION => Value::Literal(Literal::Duration(finite(r.f64()?)?)),
        kind::ERROR => {
            let kind = error_of(r.u8()?).ok_or_else(malformed)?;
            let origin = read_address(r, keys)?;
            let reason = read_reason(r, keys)?.map(Shared::new);
            Value::Error(Shared::new(ErrorValue {
                kind,
                origin,
                addresses: Shared::default(),
                reason,
            }))
        }
        kind::OBJECT => Value::from(read_object_nested(r, keys, depth)?),
        kind::LIST => {
            let count = r.count(1)?;
            let mut list = List::new();
            for _ in 0..count {
                list.push(read_slot_nested(r, keys, depth + 1)?)?;
            }
            Value::from(list)
        }
        kind::ARRAY => {
            let (rows, columns, filled) = (r.u32()? as usize, r.u32()? as usize, r.count(9)?);
            let mut array = Array::new(rows, columns)?;
            for _ in 0..filled {
                let (row, column) = (from_one(r.u32()?)? as usize, from_one(r.u32()?)? as usize);
                let slot = read_slot_nested(r, keys, depth + 1)?;
                array.set(row, column, slot)?;
            }
            Value::from(array)
        }
        kind::TABLE | kind::CALCULATED_TABLE => {
            let count = r.count(8)?;
            let mut fields = Vec::with_capacity(count);
            for _ in 0..count {
                let id = FieldId(r.u32()?);
                fields.push(Field {
                    id,
                    name: Text::from(r.text()?),
                });
            }
            let next = fields
                .iter()
                .map(|field| field.id.0.saturating_add(1))
                .max()
                .unwrap_or(0);
            // A row of no fields still costs a byte, so a count can't
            // outgrow the message.
            let rows = r.count(count.max(1))?;
            let mut stored = Vec::new();
            for _ in 0..rows {
                let mut cells = Vec::with_capacity(count);
                for _ in 0..count {
                    cells.push(read_slot_nested(r, keys, depth + 1)?);
                }
                stored.push((cells, None, None));
            }
            let table = Table::from_parts(fields, next, stored, BTreeMap::new(), BTreeMap::new())?;
            let formulas = if byte == kind::CALCULATED_TABLE {
                read_field_formulas(r)?
            } else {
                Vec::new()
            };
            let texts = formulas.into_iter().map(|(field, text)| (field, Input::Text(text)));
            Value::from(table.with_field_formulas(texts.collect())?)
        }
        // Write-only, and only as a block's `data` (R111).
        kind::EMPTY_GRID => return Err(EngineError::InvalidShape),
        // A formula is a slot's input, never a value of its own.
        kind::FORMULA => return Err(EngineError::InvalidShape),
        _ => return Err(malformed()),
    })
}

/// A slot inside a value: a formula's text (kind 14), or a value.
pub(crate) fn read_slot_nested(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
    depth: usize,
) -> Result<Slot, EngineError> {
    if r.peek()? == kind::FORMULA {
        r.u8()?;
        return Ok(Slot {
            input: Input::Text(r.text()?.to_string()),
            style: None,
            validation: None,
        });
    }
    Ok(Slot::new(read_nested(r, keys, depth)?))
}

/// An Object's keys and values (R111).
pub(crate) fn read_object(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Object, EngineError> {
    read_object_nested(r, keys, 0)
}

fn read_object_nested(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>, depth: usize) -> Result<Object, EngineError> {
    let count = r.count(5)?;
    let mut object = Object::new();
    for _ in 0..count {
        let key = r.text()?;
        // A stored key has its id, so find can reach it (R40).
        keys.id(key);
        let slot = read_slot_nested(r, keys, depth + 1)?;
        object.set(key, slot)?;
    }
    Ok(object)
}

/// A number read from the wire: NaN and the infinities are never stored
/// (R60, `invalid_shape`), and -0 is 0 (gate 7).
fn finite(n: f64) -> Result<f64, EngineError> {
    if !n.is_finite() {
        return Err(EngineError::InvalidShape);
    }
    Ok(if n == 0.0 { 0.0 } else { n })
}

/// A value sent on its own: the flags byte, then the value (R111).
pub(crate) fn write_lone(w: &mut ByteWriter, flags: u8, value: &Value, keys: &Keys) -> Result<(), EngineError> {
    w.u8(flags);
    write_value(w, value, keys)
}

pub(crate) fn read_lone(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<(u8, Value), EngineError> {
    let flags = r.u8()?;
    Ok((flags, read_value(r, keys)?))
}

/// A piece of text that may be missing, written as a value: Text or Empty
/// (R111).
pub(crate) fn write_optional_text(w: &mut ByteWriter, text: Option<&str>) {
    match text {
        Some(text) => {
            w.u8(kind::TEXT);
            w.text(text);
        }
        None => w.u8(kind::EMPTY),
    }
}

pub(crate) fn read_optional_text<'a>(r: &mut ByteReader<'a>) -> Result<Option<&'a str>, EngineError> {
    match r.u8()? {
        kind::EMPTY => Ok(None),
        kind::TEXT => Ok(Some(r.text()?)),
        _ => Err(malformed()),
    }
}

/// R141: a reason, 0 for none, or 1 then the code, the function (Text or
/// Empty), the argument (0 for none), each value as a lone value, and the
/// kind it received: 0 for none, else its place in
/// `ValueKind::ALL` from 1.
pub(crate) fn write_reason(w: &mut ByteWriter, reason: Option<&Reason>, keys: &Keys) -> Result<(), EngineError> {
    let Some(reason) = reason else {
        w.u8(0);
        return Ok(());
    };
    w.u8(1);
    w.text(&reason.code);
    write_optional_text(w, reason.function.as_deref());
    w.u32(reason.argument);
    w.count(reason.values.len());
    for value in &reason.values {
        write_lone(w, 0, &Value::Literal(value.clone()), keys)?;
    }
    w.u8(reason.received.map_or(0, received_byte));
    Ok(())
}

pub(crate) fn read_reason(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Option<Reason>, EngineError> {
    if !bool_byte(r)? {
        return Ok(None);
    }
    let mut reason = Reason::new(r.text()?);
    reason.function = read_optional_text(r)?.map(Text::from);
    reason.argument = r.u32()?;
    for _ in 0..r.count(2)? {
        match read_lone(r, keys)? {
            (0, Value::Literal(literal)) => reason.values.push(literal),
            _ => return Err(malformed()),
        }
    }
    reason.received = match r.u8()? {
        0 => None,
        byte => Some(*ValueKind::ALL.get(usize::from(byte) - 1).ok_or_else(malformed)?),
    };
    Ok(Some(reason))
}

fn received_byte(kind: ValueKind) -> u8 {
    ValueKind::ALL
        .iter()
        .position(|&k| k == kind)
        .map_or(0, |i| i as u8 + 1)
}
