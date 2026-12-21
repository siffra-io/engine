//! Assign to the first qualifying bin, then restore the supplied order.
use super::statistics::visit_numbers;
use crate::list::List;
use crate::{Call, EngineError, Slot, Value};

pub(crate) fn frequency(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut bins = Vec::new();
    if let Some(error) = visit_numbers(call, 1, &mut |run| bins.extend_from_slice(run))? {
        return Ok(error);
    }
    let mut order: Vec<_> = bins.into_iter().enumerate().collect();
    // Stable ties put a repeated boundary's count in its first occurrence.
    order.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    let overflow = order.len();
    let mut counts = vec![0usize; overflow + 1];
    if let Some(error) = visit_numbers(call, 0, &mut |run| {
        for &number in run {
            let bin = order.partition_point(|&(_, bound)| bound < number);
            let at = order.get(bin).map_or(overflow, |&(at, _)| at);
            counts[at] += 1;
        }
    })? {
        return Ok(error);
    }
    Ok(List::from_slots(counts.into_iter().map(|count| Slot::new(Value::number(count as f64))))?.into())
}
