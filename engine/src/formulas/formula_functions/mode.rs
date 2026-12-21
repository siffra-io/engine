//! First-appearance modes, with a contained List for MODE.MULT.
use super::statistics::collect;
use crate::list::List;
use crate::{Call, EngineError, ErrorKind, Slot, Value};
use std::collections::HashMap;

pub(crate) fn mode(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match collect(call, call.len())? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let mut counts = HashMap::<u64, usize>::new();
    for &n in &data {
        *counts.entry(if n == 0.0 { 0 } else { n.to_bits() }).or_default() += 1;
    }
    let most = counts.values().copied().max().unwrap_or(0);
    if most < 2 {
        return Ok(call.fail(ErrorKind::NotAvailable, "no_repeated_value").into());
    }
    let mut modes = List::new();
    for n in data {
        let key = if n == 0.0 { 0 } else { n.to_bits() };
        if counts.get(&key) == Some(&most) {
            if matches!(call.name(), "MODE.SNGL" | "MODE") {
                return Ok(Value::number(if n == 0.0 { 0.0 } else { n }));
            }
            modes.push(Slot::new(Value::number(if n == 0.0 { 0.0 } else { n })))?;
            counts.remove(&key);
        }
    }
    Ok(modes.into())
}
