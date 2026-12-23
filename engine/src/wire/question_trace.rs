//! R141: the trace cell info sends with an error: the slots from the one
//! asked about back to where the error started. It is found when cell info
//! is asked, never while calculating, by following the error through the
//! formulas' references.

use crate::address::{Address, Root, Step};
use crate::document::Document;
use crate::formula::{Extent, FormulaRef, RangePart, Target};
use crate::graph::Rect;
use crate::read::{Context, Here, Place, rect};
use crate::shared::Shared;
use crate::slot::Slot;
use crate::value::{ErrorValue, Value};

/// R141: the most steps a trace holds, the clicked slot and the start
/// included.
pub(crate) const TRACE_STEPS: usize = 32;

/// How deep the trace looks inside a container for the error.
const DEPTH: usize = 8;

impl Document {
    /// R141: the slots from `at` back to where `error` started, `at` first,
    /// and whether steps were left out before the start: the path was longer
    /// than `TRACE_STEPS`, or couldn't be followed all the way.
    pub(crate) fn trace(&self, at: &Address, error: &Shared<ErrorValue>) -> (Vec<Address>, bool) {
        let mut steps = vec![at.clone()];
        let start = error.origin.as_ref();
        // Past the cap the walk stops; one more step says it went on.
        while steps.len() <= TRACE_STEPS {
            let here = steps.last().unwrap_or(at);
            if Some(here) == start {
                break;
            }
            let found = self.step_back(here, error);
            // A step already taken would loop: stop there.
            if found.is_empty() || found.iter().any(|next| steps.contains(next)) {
                break;
            }
            steps.extend(found);
        }
        let reached = start.is_none_or(|start| steps.last() == Some(start));
        match start {
            _ if reached && steps.len() <= TRACE_STEPS => (steps, false),
            Some(start) => {
                steps.truncate(TRACE_STEPS - 1);
                steps.push(start.clone());
                (steps, true)
            }
            None => {
                steps.truncate(TRACE_STEPS);
                (steps, true)
            }
        }
    }

    /// The next slots towards the start: the anchor of the spill the slot is
    /// in, or the first slot a reference of its formula reads that holds the
    /// error, in reading order. A Name read through comes first, then where
    /// it points.
    fn step_back(&self, here: &Address, error: &Shared<ErrorValue>) -> Vec<Address> {
        if let Some(anchor) = self.spilled_from(here) {
            return vec![anchor];
        }
        let Some(formula) = self.formula_at(here) else {
            return Vec::new();
        };
        let ctx = Context::of(here);
        for reference in formula.tree().references() {
            let place = self.place(reference, ctx);
            if let Some(found) = self.found_in(place, error) {
                return match through_name(reference, &found) {
                    Some(name) => vec![name, found],
                    None => vec![found],
                };
            }
        }
        Vec::new()
    }

    /// The anchor of the drawn spill a Grid cell shows, when the cell isn't
    /// the anchor itself (R84).
    fn spilled_from(&self, at: &Address) -> Option<Address> {
        let (&Step::Cell(row, column), grid) = at.path.split_last()? else {
            return None;
        };
        let grid = Address {
            root: at.root,
            path: grid.to_vec(),
        };
        let spills = self.calc.spills.get(&grid)?;
        spills.iter().find_map(|(&anchor, spill)| {
            let inside = spill.placed
                && (spill.area.rows.0..=spill.area.rows.1).contains(&row)
                && (spill.area.columns.0..=spill.area.columns.1).contains(&column);
            (inside && anchor != (row, column)).then(|| grid.clone().then(Step::Cell(anchor.0, anchor.1)))
        })
    }

    /// The first slot a place covers that holds the error.
    fn found_in(&self, place: Place, error: &Shared<ErrorValue>) -> Option<Address> {
        match place {
            Place::Slot(address) => self.holding(&address, error, DEPTH),
            // `B3#` reads the anchor's whole spill: step there when it holds
            // the error.
            Place::Spilled(anchor) => match self.calc.results.get(&anchor) {
                Some(Ok(value)) if holds(value, error, DEPTH) => Some(anchor),
                _ => None,
            },
            Place::Range(container, part, area) => self.in_range(&container, &part, area, error),
            Place::Untyped(address, steps, range) => {
                let place = self.retype(address, &steps, range);
                self.found_in(place, error)
            }
            Place::Gone(_) | Place::Vacant { .. } => None,
        }
    }

    /// `at` when it holds the error, or the first slot inside it that does.
    fn holding(&self, at: &Address, error: &Shared<ErrorValue>, depth: usize) -> Option<Address> {
        match self.walk(at) {
            Ok(Here::Value(value)) => self.inside_value(value, at, error, depth),
            Ok(Here::Object(object)) if depth > 0 => object.entries().find_map(|(key, _)| {
                let id = self.keys.id(key)?;
                self.holding(&at.clone().then(Step::Key(id)), error, depth - 1)
            }),
            _ => None,
        }
    }

    fn inside_value(&self, value: &Value, at: &Address, error: &Shared<ErrorValue>, depth: usize) -> Option<Address> {
        if depth == 0 {
            return None;
        }
        // A formula's result is followed through the formula, not inside it.
        if !matches!(value, Value::Error(_)) && self.formula_at(at).is_some() {
            return holds(value, error, depth).then(|| at.clone());
        }
        let deeper = |step: Step| self.holding(&at.clone().then(step), error, depth - 1);
        match value {
            Value::Error(found) => same(found, error).then(|| at.clone()),
            Value::List(list) => (0..list.len() as u32).find_map(|item| deeper(Step::Item(item))),
            Value::Array(array) => array
                .filled_cells()
                .find_map(|((row, column), _)| deeper(Step::Element(row as u32, column as u32))),
            Value::Table(table) => (0..table.row_count() as u32).find_map(|row| {
                table
                    .fields()
                    .iter()
                    .find_map(|field| deeper(Step::Field(field.id, row)))
            }),
            Value::Grid(_) => {
                let whole = RangePart::Cells {
                    rows: Extent::Whole,
                    columns: Extent::Whole,
                };
                let area = rect(&whole, (0, 0))?;
                self.in_range(at, &whole, area, error)
            }
            Value::Object(object) => object
                .entries()
                .find_map(|(key, _)| deeper(Step::Key(self.keys.id(key)?))),
            _ => None,
        }
    }

    /// The first slot of a range, in reading order, that holds the error.
    fn in_range(
        &self,
        container: &Address,
        part: &RangePart,
        area: Rect,
        error: &Shared<ErrorValue>,
    ) -> Option<Address> {
        let mut first: Option<(u32, u32)> = None;
        let found = self.range_cells(container, part, area, &mut |row, column, value| {
            if first.is_none_or(|best| (row, column) < best) && holds(value, error, DEPTH) {
                first = Some((row, column));
            }
            Ok(())
        });
        if !matches!(found, Ok(Ok(_))) {
            return None;
        }
        let (row, column) = first?;
        let step = match part {
            RangePart::Cells { .. } => Step::Cell(row + area.rows.0, column + area.columns.0),
            RangePart::Items(a, _) => match self.walk(container) {
                Ok(Here::Value(Value::List(_))) => Step::Item(row + a),
                _ => Step::Element(row + area.rows.0, column),
            },
            RangePart::Elements(..) => Step::Element(row + area.rows.0, column + area.columns.0),
            RangePart::Rows(field, rows) => Step::Field(*field, row + rows.map_or(0, |(a, _)| a)),
            RangePart::Fields(_, _, rows) | RangePart::List(_, rows) => {
                let field = *self.fields_covered(container, part)?.get(column as usize)?;
                Step::Field(field, row + rows.map_or(0, |(a, _)| a))
            }
            RangePart::Spill => return None,
        };
        let at = container.clone().then(step);
        // Inside a value read whole, go down to the item that holds it.
        self.holding(&at, error, DEPTH).or(Some(at))
    }
}

/// Whether a value is the error, or holds it inside.
fn holds(value: &Value, error: &Shared<ErrorValue>, depth: usize) -> bool {
    let inner = |slot: &Slot| depth > 0 && slot.value().is_some_and(|v| holds(v, error, depth - 1));
    match value {
        Value::Error(found) => same(found, error),
        Value::List(list) => list.iter().any(inner),
        Value::Array(array) => array.filled_cells().any(|(_, slot)| inner(slot)),
        Value::Table(table) => (0..table.row_count()).any(|row| {
            table
                .fields()
                .iter()
                .any(|field| table.get(row, field.id).is_some_and(inner))
        }),
        Value::Object(object) => object.entries().any(|(_, slot)| inner(slot)),
        _ => false,
    }
}

/// The same error: the same shared value, as forwarding keeps it, or one
/// equal to it (copied when lines shifted, say).
fn same(found: &Shared<ErrorValue>, error: &Shared<ErrorValue>) -> bool {
    Shared::ptr_eq(found, error) || **found == **error
}

/// The Name a reference reads through, when it points somewhere else (R50).
fn through_name(reference: &FormulaRef, found: &Address) -> Option<Address> {
    let Target::Name(id) = reference.target else {
        return None;
    };
    (found.root != Root::Name(id)).then(|| Address::name(id))
}
