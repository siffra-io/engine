//! Explicit signed positions; Lists have only one selectable column.
use super::lookup::fail;
use super::numeric::number;
use super::reshape_data::{project, read};
use crate::{Call, EngineError, Value};

pub(crate) fn choose_axis(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let columns = call.name() == "CHOOSECOLS";
    let length = if columns { data.columns() } else { data.rows() };
    let mut selected = Vec::new();
    for index in 1..call.len() {
        let value = call.value(index)?;
        let values = match &value {
            Value::List(list) if call.len() == 2 => {
                list.iter().map(|s| s.value().cloned().unwrap_or_default()).collect()
            }
            value => vec![value.clone()],
        };
        for value in values {
            let n = match number(call, &value, index) {
                Ok(n) => n.trunc(),
                Err(e) => return Ok(e),
            };
            if n == 0.0 || n.abs() > length as f64 {
                return Ok(fail(call, index, "invalid_selection_index"));
            }
            selected.push(if n > 0.0 {
                n as usize - 1
            } else {
                length - n.abs() as usize
            });
        }
    }
    if selected.is_empty() {
        return Ok(call.fail(crate::ErrorKind::Calc, "empty_selection").into());
    }
    if columns {
        if data.is_list() && selected.len() != 1 {
            return Ok(fail(call, 1, "repeated_list_columns"));
        }
        project(&data, &(0..data.rows()).collect::<Vec<_>>(), &selected)
    } else {
        project(&data, &selected, &(0..data.columns()).collect::<Vec<_>>())
    }
}
