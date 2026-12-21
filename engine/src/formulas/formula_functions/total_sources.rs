//! R210: sparse source locations, without reading the values they contain.
use crate::address::{Address, Step};
use crate::formula::RangePart;
use crate::read::{Here, Place};
use crate::reference_view::ReferenceView;
use crate::{Call, EngineError, ErrorKind, Value};
use std::collections::BTreeSet;

/// A selected slot's kind/value, without resolving unsupported nested values.
pub(super) fn read_slot(call: &Call<'_, '_>, at: &Address) -> Result<Value, EngineError> {
    let place = Place::Slot(at.clone());
    call.eval.track(&place);
    if call.eval.doc.formula_at(at).is_some() && call.eval.blocked(&place) {
        return Ok(Value::error_at(ErrorKind::Calc, call.eval.ctx.at));
    }
    match call.eval.doc.walk(at) {
        Ok(Here::Value(value)) => Ok(value.clone()),
        Ok(Here::Blank) => Ok(Value::Empty),
        _ => call.eval.place_value(place),
    }
}

pub(super) fn read_source(call: &Call<'_, '_>, view: &ReferenceView, at: &Address) -> Result<Value, EngineError> {
    if matches!(view.part, Some(RangePart::Cells { .. }))
        && let Some(Step::Cell(row, column)) = at.path.last()
        && let Some((anchor, _)) = call.eval.doc.calc.spill_over(&view.container, *row, *column)
    {
        call.eval.track(&Place::Slot(at.clone()));
        let anchor = Place::Slot(view.container.clone().then(Step::Cell(anchor.0, anchor.1)));
        call.eval.track(&anchor);
        if call.eval.blocked(&anchor) {
            return Ok(Value::error_at(ErrorKind::Calc, call.eval.ctx.at));
        }
        return Ok(match call.eval.doc.spilled(&view.container, *row, *column)? {
            Here::Value(value) => value.clone(),
            _ => Value::Empty,
        });
    }
    read_slot(call, at)
}

pub(super) fn locations(call: &Call<'_, '_>, view: &ReferenceView) -> Result<Vec<Address>, EngineError> {
    let doc = call.eval.doc;
    let mut positions = BTreeSet::new();
    match (&view.part, doc.walk(&view.container)) {
        (Some(RangePart::Cells { .. }), Ok(Here::Value(Value::Grid(grid)))) => {
            for ((row, column), _) in grid.range(
                view.area.rows.0..view.area.rows.1 + 1,
                view.area.columns.0..view.area.columns.1 + 1,
            ) {
                positions.insert((row, column));
            }
            for (_, spill) in doc.calc.spills_meeting(&view.container, &view.area) {
                for row in spill.rows.0.max(view.area.rows.0)..=spill.rows.1.min(view.area.rows.1) {
                    for column in spill.columns.0.max(view.area.columns.0)..=spill.columns.1.min(view.area.columns.1) {
                        positions.insert((row, column));
                    }
                }
            }
        }
        (Some(RangePart::Items(..)), Ok(Here::Value(Value::List(_)))) => {
            for row in view.area.rows.0..=view.area.rows.1 {
                positions.insert((row, 0));
            }
        }
        (Some(RangePart::Items(..) | RangePart::Elements(..)), Ok(Here::Value(Value::Array(array)))) => {
            for ((row, column), _) in array.filled_cells() {
                let (row, column) = (row as u32, column as u32);
                if view.area.contains(row, column) {
                    positions.insert((row, column));
                }
            }
        }
        (Some(RangePart::Rows(field, _)), Ok(Here::Value(Value::Table(_)))) => {
            for row in view.area.rows.0..=view.area.rows.1 {
                positions.insert((row, field.0));
            }
        }
        (Some(RangePart::Fields(..) | RangePart::List(..)), Ok(Here::Value(Value::Table(_)))) => {
            for row in view.area.rows.0..=view.area.rows.1 {
                for field in &view.fields {
                    positions.insert((row, field.0));
                }
            }
        }
        (None, _) => return Ok(vec![view.container.clone()]),
        _ => return Err(EngineError::InvalidReference),
    }
    Ok(positions
        .into_iter()
        .map(|(row, column)| {
            let step = match view.part {
                Some(RangePart::Cells { .. }) => Step::Cell(row, column),
                Some(RangePart::Items(..)) => Step::Item(row),
                Some(RangePart::Elements(..)) => Step::Element(row, column),
                Some(RangePart::Rows(field, _)) => Step::Field(field, row),
                Some(RangePart::Fields(..) | RangePart::List(..)) => Step::Field(crate::table::FieldId(column), row),
                _ => unreachable!(),
            };
            view.container.clone().then(step)
        })
        .collect())
}
