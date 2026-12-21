//! One shared filtering path for eight typed conditional aggregates.
//! Ranges are read where they are; a criteria range met again in a run is
//! read through an index of each value's positions (R171), with the same
//! results.

use super::aggregate::invalid;
use super::conditional_data::{Ranged, open};
use super::criteria::Criterion;
use super::numeric::finish;
use super::statistics::mean;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};

pub(crate) fn conditional_aggregate(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let counted = call.name().starts_with("COUNT");
    let single = matches!(call.name(), "COUNTIF" | "SUMIF" | "AVERAGEIF");
    let offset = usize::from(!counted && !single);
    if !single && !(call.len() - offset).is_multiple_of(2) {
        return Ok(call.fail(ErrorKind::Value, "incomplete_criteria_pair").into());
    }
    let pairs: Vec<_> = if single {
        vec![(0, 1)]
    } else {
        (offset..call.len()).step_by(2).map(|i| (i, i + 1)).collect()
    };
    let value_index = if single && call.len() == 3 { 2 } else { 0 };
    let values = match open(call, value_index)? {
        Ok(value) => value,
        Err(error) => return Ok(error),
    };
    let dimensions = values.shape();
    let mut criteria = Vec::new();
    for (range_index, criterion_index) in pairs {
        let range = match open(call, range_index)? {
            Ok(value) => value,
            Err(error) => return Ok(error),
        };
        if range.shape() != dimensions {
            // A failed read has no usable dimensions; preserve its source error.
            let mut inputs = [(value_index, &values), (range_index, &range)];
            inputs.sort_by_key(|(index, _)| *index);
            if let Some(error) = inputs.into_iter().find_map(|(_, data)| data.error()) {
                return Ok(error.clone());
            }
            return Ok(call
                .fail(ErrorKind::Value, "range_shape_mismatch")
                .argument((range_index + 1) as u32)
                .into());
        }
        let value = call.value(criterion_index)?;
        let criterion = match Criterion::read(call, value, criterion_index) {
            Ok(criterion) => criterion,
            Err(error) => return Ok(error),
        };
        criteria.push((range_index, range, criterion));
    }
    let mut tally = Tally::new(call, counted);
    if let Some((candidates, other)) = indexed(&criteria) {
        // An exact criterion matches no Empty, so only its value's positions
        // can match, visited in the same order. The first error or nested
        // value in a criteria range gives an error where it is met.
        for &position in candidates
            .iter()
            .take_while(|&&at| other.is_none_or(|other| at < other))
        {
            if let Some(error) = tally.take(call, &values, value_index, &criteria, position as usize)? {
                return Ok(error);
            }
        }
        if let Some(other) = other
            && let Some(error) = tally.take(call, &values, value_index, &criteria, other as usize)?
        {
            return Ok(error);
        }
        return Ok(tally.result(call));
    }
    let mut filled = Vec::new();
    values.filled(&mut filled)?;
    let mut default_match = true;
    for (index, range, criterion) in &criteria {
        range.filled(&mut filled)?;
        match criterion.matches(call, &Value::Empty, *index) {
            Ok(matched) => default_match &= matched,
            Err(error) => return Ok(error),
        }
    }
    filled.sort_unstable();
    filled.dedup();
    if counted && default_match {
        tally.count = dimensions.0 as f64 * dimensions.1 as f64;
    }
    for position in filled {
        if counted && default_match {
            tally.count -= 1.0;
        }
        if let Some(error) = tally.take(call, &values, value_index, &criteria, position)? {
            return Ok(error);
        }
    }
    Ok(tally.result(call))
}

/// The positions to visit, when every criteria range has an index and one
/// criterion is exact: that criterion's value's positions, the fewest of
/// any exact criterion; and the first position where a criteria range
/// holds an error or a nested value.
fn indexed<'r>(criteria: &'r [(usize, Ranged<'_>, Criterion)]) -> Option<(&'r [u32], Option<u32>)> {
    // Asks for every range's index, so each one is built for the next call.
    let indexes: Vec<_> = criteria.iter().map(|(_, range, _)| range.every()).collect();
    let mut fewest: Option<&[u32]> = None;
    let mut other: Option<u32> = None;
    for (index, (_, _, criterion)) in indexes.into_iter().zip(criteria) {
        let index = index?;
        if let Some(at) = index.first_other() {
            other = Some(other.map_or(at, |other| other.min(at)));
        }
        if let Some(literal) = criterion.exact() {
            let positions = index.all(literal);
            if fewest.is_none_or(|fewest| positions.len() < fewest.len()) {
                fewest = Some(positions);
            }
        }
    }
    Some((fewest?, other))
}

/// What a conditional aggregate adds up as it visits positions in order.
struct Tally {
    counted: bool,
    average: bool,
    count: f64,
    sum: f64,
    min: f64,
    max: f64,
    selected: Vec<f64>,
}

impl Tally {
    fn new(call: &Call<'_, '_>, counted: bool) -> Tally {
        Tally {
            counted,
            average: call.name().starts_with("AVERAGE"),
            count: 0.0,
            sum: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            selected: Vec::new(),
        }
    }

    /// Visits one position: whether every criterion matches it, and its
    /// value if so. Some holds the error the function gives.
    fn take(
        &mut self,
        call: &Call<'_, '_>,
        values: &Ranged<'_>,
        value_index: usize,
        criteria: &[(usize, Ranged<'_>, Criterion)],
        position: usize,
    ) -> Result<Option<Value>, EngineError> {
        let mut matched = true;
        for (index, range, criterion) in criteria {
            match criterion.matches(call, &range.item(position)?, *index) {
                Ok(yes) => matched &= yes,
                Err(error) => return Ok(Some(error)),
            }
        }
        if !matched {
            return Ok(None);
        }
        if self.counted {
            self.count += 1.0;
            return Ok(None);
        }
        match values.item(position)? {
            Value::Empty => {}
            Value::Literal(Literal::Number(number)) => {
                self.count += 1.0;
                self.sum += number;
                self.min = self.min.min(number);
                self.max = self.max.max(number);
                if self.average {
                    self.selected.push(number);
                }
            }
            other => return Ok(Some(invalid(call, other, value_index))),
        }
        Ok(None)
    }

    fn result(&self, call: &Call<'_, '_>) -> Value {
        let result = if self.counted {
            self.count
        } else if self.average {
            if self.count == 0.0 {
                return call.fail(ErrorKind::Div0, "no_selected_numbers").into();
            }
            mean(&self.selected)
        } else if call.name() == "MINIFS" {
            if self.count == 0.0 { 0.0 } else { self.min }
        } else if call.name() == "MAXIFS" {
            if self.count == 0.0 { 0.0 } else { self.max }
        } else {
            self.sum
        };
        finish(call, result)
    }
}
