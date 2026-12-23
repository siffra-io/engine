//! R210: filter and nested-total checks precede every source value read.
use super::aggregate::invalid;
use super::total_metadata::TotalTrees;
use super::total_sources::{locations, read_slot, read_source};
use crate::address::{Address, Step};
use crate::formula::RangePart;
use crate::reach::Reached;
use crate::read::{Here, Place};
use crate::reference_view::ReferenceView;
use crate::slot::Input;
use crate::{Call, EngineError, ErrorKind, Grid, Slot, Value};

pub(super) struct TotalData {
    pub(super) values: Vec<Value>,
    nested: bool,
    errors: bool,
    trees: TotalTrees,
}

impl TotalData {
    pub(super) fn new(nested: bool, errors: bool) -> Self {
        Self {
            values: Vec::new(),
            nested,
            errors,
            trees: TotalTrees::default(),
        }
    }

    fn append(&mut self, call: &Call<'_, '_>, value: Value, index: usize) -> Option<Value> {
        match value {
            Value::Empty => None,
            Value::Error(_) if self.errors => None,
            Value::Literal(_) | Value::Error(_) => {
                self.values.push(value);
                None
            }
            other => Some(invalid(call, other, index)),
        }
    }

    pub(super) fn argument(&mut self, call: &mut Call<'_, '_>, index: usize) -> Result<Option<Value>, EngineError> {
        let Some(place) = call.reference(index)? else {
            let mut values = Vec::new();
            call.each(index, &mut |value| values.push(value.clone()))?;
            for value in values {
                if let Some(error) = self.append(call, value, index) {
                    return Ok(Some(error));
                }
            }
            return Ok(None);
        };
        if let Place::Range(at, RangePart::Rows(_, None) | RangePart::Fields(_, _, None) | RangePart::List(_, None), _) =
            &place
            && matches!(call.eval.doc.walk(at), Ok(Here::Value(Value::Table(table))) if table.row_count() == 0)
        {
            call.eval.track_metadata(&Place::Slot(at.clone()));
            return Ok(None);
        }
        // R241: no cell there reads as an empty one does.
        if let Place::Vacant { gone: false, .. } = place {
            return Ok(None);
        }
        // A single stored container is data, not a nested item. Expand its
        // source slots without resolving formulas inside it first.
        if let Place::Slot(at) = &place {
            call.eval.track_metadata(&place);
            if self.nested && self.is_total(call, at) {
                return Ok(None);
            }
            if !shown(call, at)? {
                return Ok(None);
            }
            if call.eval.doc.formula_at(at).is_some() {
                call.eval.track(&place);
                if call.eval.blocked(&place) {
                    return Ok(Some(Value::error_at(ErrorKind::Calc, call.eval.ctx.at)));
                }
            }
            if let Ok(Here::Value(value)) = call.eval.doc.walk(at) {
                let (part, rows, columns) = match value {
                    Value::List(list) => (Some(RangePart::Items(0, 0)), list.len(), 1),
                    Value::Array(array) => (
                        Some(RangePart::Elements(
                            crate::formula::Bracket::One(0),
                            crate::formula::Bracket::One(0),
                        )),
                        array.rows(),
                        array.columns(),
                    ),
                    _ => (None, 0, 0),
                };
                if let Some(part) = part {
                    if rows == 0 || columns == 0 {
                        return Ok(None);
                    }
                    let view = ReferenceView {
                        container: at.clone(),
                        part: Some(part),
                        area: crate::graph::Rect {
                            rows: (0, rows as u32 - 1),
                            columns: (0, columns as u32 - 1),
                        },
                        fields: Vec::new(),
                    };
                    return self.view(call, view, index);
                }
            }
        }
        let view = match call.reference_view(place) {
            Ok(view) => view,
            Err(error) => return Ok(Some(error)),
        };
        self.view(call, view, index)
    }

    fn view(&mut self, call: &Call<'_, '_>, view: ReferenceView, index: usize) -> Result<Option<Value>, EngineError> {
        call.eval.track_metadata(&view.whole());
        let doc = call.eval.doc;
        // Without reference reads to record, a Grid range with no drawn spill
        // reads its stored cells in place: no address for a plain value.
        if call.eval.reads.is_none()
            && matches!(view.part, Some(RangePart::Cells { .. }))
            && let Ok(Here::Value(Value::Grid(grid))) = doc.walk(&view.container)
            && doc.calc.spills_meeting(&view.container, &view.area).next().is_none()
        {
            return self.grid_cells(call, &view, grid, index);
        }
        for at in locations(call, &view)? {
            if self.nested && self.is_total(call, &at) {
                continue;
            }
            if !shown(call, &at)? {
                continue;
            }
            let value = read_source(call, &view, &at)?;
            if let Some(error) = self.append(call, value, index) {
                return Ok(Some(error));
            }
        }
        Ok(None)
    }
}

impl TotalData {
    /// The cells of a Grid range in row order, as `locations` gives them.
    fn grid_cells(
        &mut self,
        call: &Call<'_, '_>,
        view: &ReferenceView,
        grid: &Grid,
        index: usize,
    ) -> Result<Option<Value>, EngineError> {
        let area = view.area;
        let cells = grid.range(area.rows.0..area.rows.1 + 1, area.columns.0..area.columns.1 + 1);
        if area.columns.0 == area.columns.1 {
            for ((row, column), slot) in cells {
                if let Some(error) = self.cell(call, view, row, column, slot, index)? {
                    return Ok(Some(error));
                }
            }
        } else {
            // A Grid range is stored column by column: sort it into rows.
            let mut cells: Vec<_> = cells.collect();
            cells.sort_unstable_by_key(|(at, _)| *at);
            for ((row, column), slot) in cells {
                if let Some(error) = self.cell(call, view, row, column, slot, index)? {
                    return Ok(Some(error));
                }
            }
        }
        Ok(None)
    }

    fn cell(
        &mut self,
        call: &Call<'_, '_>,
        view: &ReferenceView,
        row: u32,
        column: u32,
        slot: &Slot,
        index: usize,
    ) -> Result<Option<Value>, EngineError> {
        match &slot.input {
            Input::Value(Value::Empty) | Input::Text(_) => Ok(None),
            Input::Value(value) => Ok(self.append(call, value.clone(), index)),
            Input::Formula(formula) => {
                if self.nested && self.trees.contains_total(formula, call.eval.functions) {
                    return Ok(None);
                }
                let value = read_source(call, view, &view.container.clone().then(Step::Cell(row, column)))?;
                Ok(self.append(call, value, index))
            }
        }
    }

    /// Classifies the stored tree: a Grid line shift changes its
    /// references, never its calls.
    fn is_total(&mut self, call: &Call<'_, '_>, at: &Address) -> bool {
        let Ok(Reached::Slot(slot)) = call.eval.doc.reach(at) else {
            return false;
        };
        slot.compiled()
            .is_some_and(|formula| self.trees.contains_total(formula, call.eval.functions))
    }
}

fn shown(call: &Call<'_, '_>, at: &Address) -> Result<bool, EngineError> {
    let Some((Step::Field(_, row), path)) = at.path.split_last() else {
        return Ok(true);
    };
    let table_at = Address {
        root: at.root,
        path: path.to_vec(),
    };
    let Ok(Here::Value(Value::Table(table))) = call.eval.doc.walk(&table_at) else {
        return Ok(true);
    };
    call.eval.track_metadata(&Place::Slot(table_at.clone()));
    for filter in table.filters() {
        let value = read_slot(call, &table_at.clone().then(Step::Field(filter.field, *row)))?;
        if !filter.passes(&value) {
            return Ok(false);
        }
    }
    Ok(true)
}
