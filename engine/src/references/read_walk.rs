//! R41, R84: walking a typed address through the document, formula results
//! and spills, and reading the value it reaches.

use crate::address::{Address, Root, Step};
use crate::array::Array;
use crate::document::Document;
use crate::error::EngineError;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::list::List;
use crate::names::Named;
use crate::object::Object;
use crate::read::{Context, Here, holds, miss};
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::value::Value;

impl Document {
    /// Walks a typed address through the document, formula results and
    /// spills. Misses answer R41's kinds.
    pub(crate) fn walk(&self, address: &Address) -> Result<Here<'_>, EngineError> {
        let (base, range) = self.base(address.root)?;
        if range.is_some() {
            // A range isn't one slot (R41).
            return Err(EngineError::InvalidReference);
        }
        let mut at = Address {
            root: base.root,
            path: Vec::with_capacity(base.path.len() + address.path.len()),
        };
        let mut here = match base.root {
            Root::Block(id) => Here::Object(self.blocks[&id].object()),
            Root::Name(id) => match &self.names[&id].content {
                Named::Value(slot) => self.enter(slot, &at)?,
                Named::Reference(_) => return Err(EngineError::InvalidReference),
            },
        };
        for &step in base.path.iter().chain(&address.path) {
            here = self.step_into(here, step, &at)?;
            at.path.push(step);
        }
        Ok(here)
    }

    /// A slot as the walk sees it: its value, or its formula's result.
    pub(crate) fn enter<'a>(&'a self, slot: &'a Slot, at: &Address) -> Result<Here<'a>, EngineError> {
        match &slot.input {
            Input::Value(value) => Ok(Here::Value(value)),
            Input::Text(_) => Ok(Here::Blank),
            Input::Formula(_) => match self.calc.results.get(at) {
                Some(Ok(value)) => Ok(Here::Value(value)),
                Some(Err(error)) => Err(*error),
                None => Ok(Here::Blank),
            },
        }
    }

    fn step_into<'a>(&'a self, here: Here<'a>, step: Step, at: &Address) -> Result<Here<'a>, EngineError> {
        let inner = at.clone().then(step);
        let slot = match (step, here) {
            (Step::Key(id), Here::Object(object)) => self.key_slot(object, id)?,
            (Step::Key(id), Here::Value(Value::Object(object))) => self.key_slot(object, id)?,
            (Step::Item(index), Here::Value(Value::List(list))) => {
                list.get(index as usize).ok_or(EngineError::OutOfRange)?
            }
            (Step::Element(row, column), Here::Value(Value::Array(array))) => array
                .get(row as usize, column as usize)
                .ok_or(EngineError::OutOfRange)?,
            (Step::Cell(row, column), Here::Value(Value::Grid(grid))) => {
                if row >= GRID_ROWS || column >= GRID_COLUMNS {
                    return Err(EngineError::OutOfRange);
                }
                match grid.get(row, column) {
                    // A cell with only a style or validation holds nothing, so
                    // a spill can be drawn over it (R85).
                    Some(slot) if !holds(slot) => return self.spilled(at, row, column),
                    Some(slot) => slot,
                    None => return self.spilled(at, row, column),
                }
            }
            (Step::Field(field, row), Here::Value(Value::Table(table))) => {
                if !table.fields().iter().any(|f| f.id == field) {
                    return Err(EngineError::MissingField);
                }
                table.get(row as usize, field).ok_or(EngineError::OutOfRange)?
            }
            _ => return Err(EngineError::InvalidReference),
        };
        self.enter(slot, &inner)
    }

    fn key_slot<'a>(&self, object: &'a Object, id: crate::address::KeyId) -> Result<&'a Slot, EngineError> {
        let key = self.keys.key(id).ok_or(EngineError::InvalidReference)?;
        object.get(key).ok_or(EngineError::MissingProperty)
    }

    /// What a blank Grid cell shows: a spilled value laid over it, or nothing
    /// (R84).
    pub(crate) fn spilled(&self, grid: &Address, row: u32, column: u32) -> Result<Here<'_>, EngineError> {
        let Some((anchor, _)) = self.calc.spill_over(grid, row, column) else {
            return Ok(Here::Blank);
        };
        let anchor_at = grid.clone().then(Step::Cell(anchor.0, anchor.1));
        let (down, across) = ((row - anchor.0) as usize, (column - anchor.1) as usize);
        match self.calc.results.get(&anchor_at) {
            Some(Ok(Value::Array(array))) => match array.get(down, across) {
                Some(slot) => self.enter(slot, &anchor_at),
                None => Ok(Here::Blank),
            },
            Some(Ok(Value::List(list))) => match list.get(down) {
                Some(slot) => self.enter(slot, &anchor_at),
                None => Ok(Here::Blank),
            },
            _ => Ok(Here::Blank),
        }
    }

    /// The value at an address, read for a formula: misses read as `#REF!`
    /// (R57) or `#CYCLE!` (R50).
    pub(crate) fn read_value(&self, address: &Address, ctx: Context<'_>) -> Result<Value, EngineError> {
        match self.walk(address) {
            Ok(here) => self.owned(here, address),
            Err(error) => miss(error, ctx.at),
        }
    }

    /// What a walk stands on, as a value whose formulas are their results.
    pub(crate) fn owned(&self, here: Here<'_>, at: &Address) -> Result<Value, EngineError> {
        match here {
            Here::Blank => Ok(Value::Empty),
            Here::Value(value) => Ok(self.resolved(value, at)?.unwrap_or_else(|| value.clone())),
            Here::Object(object) => Ok(Value::Object(Shared::new(
                self.resolved_object(object, at)?.unwrap_or_else(|| object.clone()),
            ))),
        }
    }

    /// The value of a slot inside a container at `at`.
    pub(crate) fn slot_value(&self, slot: &Slot, at: &Address) -> Result<Value, EngineError> {
        let here = self.enter(slot, at)?;
        self.owned(here, at)
    }

    /// A container with each formula inside replaced by its result (R45), or
    /// `None` when it holds no formula.
    fn resolved(&self, value: &Value, at: &Address) -> Result<Option<Value>, EngineError> {
        let swap = |slot: &Slot, value: Value| Slot {
            input: Input::Value(value),
            style: slot.style,
            validation: slot.validation,
        };
        Ok(match value {
            Value::Object(object) => self.resolved_object(object, at)?.map(Value::from),
            Value::List(list) => {
                let mut copy: Option<List> = None;
                for (index, slot) in list.iter().enumerate() {
                    // R26: an Empty item is allowed.
                    if let Some(new) = self.inner(slot, at, Step::Item(index as u32))? {
                        copy.get_or_insert_with(|| (**list).clone())
                            .set(index, swap(slot, new))?;
                    }
                }
                copy.map(Value::from)
            }
            Value::Array(array) => {
                let mut copy: Option<Array> = None;
                for ((row, column), slot) in array.filled_cells() {
                    if let Some(new) = self.inner(slot, at, Step::Element(row as u32, column as u32))? {
                        copy.get_or_insert_with(|| (**array).clone())
                            .set(row, column, swap(slot, new))?;
                    }
                }
                copy.map(Value::from)
            }
            Value::Table(table) => {
                // A result has no formulas, a field's own included (R239).
                let mut copy = table.field_formulas().next().map(|_| (**table).clone().uncalculated());
                for row in 0..table.row_count() {
                    for field in table.fields() {
                        let Some(slot) = table.get(row, field.id) else { continue };
                        if let Some(new) = self.inner(slot, at, Step::Field(field.id, row as u32))? {
                            let copy: &mut crate::table::Table = copy.get_or_insert_with(|| (**table).clone());
                            copy.set(row, field.id, swap(slot, new))?;
                        }
                    }
                }
                copy.map(Value::from)
            }
            Value::Grid(grid) => {
                let mut copy = None;
                for ((row, column), slot) in grid.cells() {
                    if let Some(new) = self.inner(slot, at, Step::Cell(row, column))? {
                        let copy: &mut crate::grid::Grid = copy.get_or_insert_with(|| (**grid).clone());
                        copy.set(row, column, swap(slot, new))?;
                    }
                }
                copy.map(Value::from)
            }
            Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => None,
        })
    }

    fn resolved_object(&self, object: &Object, at: &Address) -> Result<Option<Object>, EngineError> {
        let mut copy: Option<Object> = None;
        for (key, slot) in object.entries() {
            let Some(id) = self.keys.id(key) else { continue };
            if let Some(new) = self.inner(slot, at, Step::Key(id))? {
                let slot = Slot {
                    input: Input::Value(new),
                    style: slot.style,
                    validation: slot.validation,
                };
                copy.get_or_insert_with(|| object.clone()).insert(key, slot)?;
            }
        }
        Ok(copy)
    }

    /// One slot inside a container: its result if it is a formula, or its
    /// value with the formulas inside resolved. `None` when nothing changes.
    fn inner(&self, slot: &Slot, at: &Address, step: Step) -> Result<Option<Value>, EngineError> {
        let at = at.clone().then(step);
        match &slot.input {
            Input::Formula(_) => Ok(Some(match self.calc.results.get(&at) {
                Some(Ok(value)) => value.clone(),
                Some(Err(error)) => return Err(*error),
                None => Value::Empty,
            })),
            Input::Value(value) => self.resolved(value, &at),
            Input::Text(_) => Ok(Some(Value::Empty)),
        }
    }
}
