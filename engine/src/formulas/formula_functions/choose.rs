//! R173: CHOOSE is lazy IF with numeric branch selection.
use super::alignment::{dimensions, item};
use super::conditional::whole_result;
use super::numeric::number;
use super::selection::assemble;
use crate::{Call, EngineError, ErrorKind, Value};

fn index(call: &Call<'_, '_>, value: &Value) -> Result<usize, Value> {
    let n = number(call, value, 0)?;
    if n < 1.0 || n.trunc() >= call.len() as f64 {
        return Err(call
            .fail(ErrorKind::Value, "index_outside")
            .argument(1)
            .with(value.clone())
            .into());
    }
    Ok(n as usize - 1)
}

pub(crate) fn choose(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    let Some((rows, columns)) = dimensions(&input) else {
        return match index(call, &input) {
            Ok(index) => whole_result(call.value(index + 1)?),
            Err(error) => Ok(error),
        };
    };
    let mut needed = vec![false; call.len() - 1];
    for row in 0..rows {
        for column in 0..columns {
            if let Some(value) = item(&input, row, column)
                && let Ok(index) = index(call, value)
            {
                needed[index] = true;
            }
        }
    }
    let mut branches = vec![None; needed.len()];
    for (index, needed) in needed.into_iter().enumerate() {
        if needed {
            branches[index] = Some(call.value(index + 1)?);
        }
    }
    assemble(call, &input, &branches, |value| Ok(index(call, value)))
}
