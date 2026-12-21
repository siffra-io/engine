//! First occurrences and exactly-once records, using typed lookup keys.
use super::reshape_data::{boolean, project, read};
use crate::lookup_index::Hashed;
use crate::{Call, EngineError, ErrorKind, Value};
use std::collections::HashMap;

#[derive(PartialEq, Eq, Hash)]
enum UniquePart {
    Empty,
    Literal(Hashed),
    // R170: errors and containers never match a lookup key. Preserve them whole.
    Distinct(usize, usize),
}

pub(crate) fn unique(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let by_column = match boolean(call, 1, false)? {
        Ok(b) => b,
        Err(e) => return Ok(e),
    };
    let once = match boolean(call, 2, false)? {
        Ok(b) => b,
        Err(e) => return Ok(e),
    };
    let (count, width) = if by_column {
        (data.columns(), data.rows())
    } else {
        (data.rows(), data.columns())
    };
    let mut groups = HashMap::new();
    for at in 0..count {
        let mut key = Vec::with_capacity(width);
        for across in 0..width {
            let value = if by_column {
                data.get(across, at)?
            } else {
                data.get(at, across)?
            };
            key.push(match value {
                Value::Empty => UniquePart::Empty,
                Value::Literal(literal) => UniquePart::Literal(Hashed::of(&literal)),
                _ => UniquePart::Distinct(at, across),
            });
        }
        let entry = groups.entry(key).or_insert((at, 0usize));
        entry.1 += 1;
    }
    let mut keep: Vec<_> = groups
        .into_values()
        .filter(|(_, n)| !once || *n == 1)
        .map(|(at, _)| at)
        .collect();
    keep.sort_unstable();
    if keep.is_empty() && count != 0 {
        return Ok(call.fail(ErrorKind::Calc, "no_unique_positions").into());
    }
    if by_column {
        project(&data, &(0..data.rows()).collect::<Vec<_>>(), &keep)
    } else {
        project(&data, &keep, &(0..data.columns()).collect::<Vec<_>>())
    }
}
