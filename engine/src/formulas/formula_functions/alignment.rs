//! Item-by-item alignment for formulas that select items from Lists and Arrays.

use crate::value::Value;

pub(super) fn dimensions(value: &Value) -> Option<(usize, usize)> {
    match value {
        Value::List(list) => Some((list.len(), 1)),
        Value::Array(array) => Some((array.rows(), array.columns())),
        _ => None,
    }
}

pub(super) fn item(value: &Value, row: usize, column: usize) -> Option<&Value> {
    let slot = match value {
        Value::List(list) => list.get(if list.len() == 1 { 0 } else { row }),
        Value::Array(array) => array.get(
            if array.rows() == 1 { 0 } else { row },
            if array.columns() == 1 { 0 } else { column },
        ),
        scalar => return Some(scalar),
    };
    slot.map(|slot| slot.value().unwrap_or(&Value::Empty))
}
