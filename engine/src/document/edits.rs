//! Writing one slot anywhere by its address, crate-only: the outside world
//! goes through `Document::apply` (step 8). Each write tells the calculation
//! what changed (R80).

use crate::address::{Address, Root, Step};
use crate::document::Document;
use crate::error::EngineError;
use crate::limits::MAX_DEPTH;
use crate::names::Named;
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::value::Value;

impl Document {
    /// Sets the slot at `at` and hands back the old record (R31). A key that
    /// isn't there yet is added at the end of its Object; every other step
    /// must reach a slot that exists, or a Grid cell inside the limits. The
    /// containers on the way check their own rules (R20–R26), and the whole
    /// path stays within the depth limit (R90).
    pub(crate) fn set_slot(&mut self, at: &Address, slot: Slot) -> Result<Option<Slot>, EngineError> {
        // R186: an edit cancels a paused run first.
        self.cancel_run();
        if at.path.len() + slot.depth() > MAX_DEPTH {
            return Err(EngineError::TooDeep);
        }
        self.check_pointers(&slot)?;
        let keys = self.keys.clone();
        let old = match at.root {
            Root::Block(id) => {
                let Some((Step::Key(first), rest)) = at.path.split_first() else {
                    return Err(EngineError::InvalidReference);
                };
                let key = keys.spelling(*first).ok_or(EngineError::InvalidReference)?.to_string();
                if rest.is_empty() {
                    return self.set_property(id, &key, slot);
                }
                self.block_object_mut(id)?
                    .update(&key, |inner| write(inner, rest, &keys, slot))
                    .ok_or(EngineError::MissingProperty)??
            }
            Root::Name(id) => match self.names.get_mut(&id).map(|item| &mut item.content) {
                Some(Named::Value(inner)) if at.path.is_empty() => {
                    if slot.holds_grid() {
                        return Err(EngineError::GridNotAllowed);
                    }
                    Some(std::mem::replace(inner, slot))
                }
                Some(Named::Value(inner)) => write(inner, &at.path, &keys, slot)?,
                Some(Named::Reference(_)) => return Err(EngineError::InvalidReference),
                None => return Err(EngineError::MissingBlock),
            },
        };
        self.edited(at);
        Ok(old)
    }

    /// Sets a slot, for the benchmark only (`benches/recalc.rs`).
    #[cfg(feature = "bench")]
    pub fn set_slot_for_bench(&mut self, at: &Address, slot: Slot) -> Result<Option<Slot>, EngineError> {
        self.set_slot(at, slot)
    }

    /// A key's id, given one now if it has none, for the benchmark only.
    #[cfg(feature = "bench")]
    pub fn key_for_bench(&mut self, key: &str) -> crate::address::KeyId {
        self.keys.intern(key)
    }

    /// Adds a block, for the benchmark only.
    #[cfg(feature = "bench")]
    pub fn add_block_for_bench(&mut self) -> crate::document::BlockId {
        self.add_block()
    }

    /// Compiles a formula, for the benchmark only.
    #[cfg(feature = "bench")]
    pub fn compile_for_bench(
        &mut self,
        text: &str,
        at: &Address,
        functions: &crate::functions::Functions,
    ) -> Result<crate::formula::Formula, EngineError> {
        self.compile(text, at, functions)
    }

    /// Recalculates, for the benchmark only.
    #[cfg(feature = "bench")]
    pub fn recalc_for_bench(&mut self, functions: &crate::functions::Functions) -> crate::calc::Recalculated {
        self.recalc(functions)
    }

    /// Sets the slice length and the clock (R186), for the benchmark only.
    #[cfg(feature = "bench")]
    pub fn slices_for_bench(&mut self, millis: Option<f64>, clock: fn() -> f64) {
        self.calc.budget = millis.map(|millis| crate::calc::Budget { millis, clock });
        self.calc.clock = Some(clock);
    }

    /// One more slice of a paused run (R186), for the benchmark only.
    #[cfg(feature = "bench")]
    pub fn continue_for_bench(&mut self, functions: &crate::functions::Functions) -> crate::calc::Recalculated {
        self.continue_run(functions)
    }
}

/// Writes `slot` at the end of `path`, inside `inner`.
fn write(
    inner: &mut Slot,
    path: &[Step],
    keys: &crate::address::Keys,
    slot: Slot,
) -> Result<Option<Slot>, EngineError> {
    let Some((&step, rest)) = path.split_first() else {
        return Ok(Some(std::mem::replace(inner, slot)));
    };
    let Input::Value(value) = &mut inner.input else {
        // A formula's result can't be written into (R33).
        return Err(EngineError::InvalidReference);
    };
    let last = rest.is_empty();
    match (step, value) {
        (Step::Key(id), Value::Object(object)) => {
            let key = keys.spelling(id).ok_or(EngineError::InvalidReference)?.to_string();
            let object = Shared::make_mut(object);
            if last {
                return object.set(&key, slot);
            }
            object
                .update(&key, |inner| write(inner, rest, keys, slot))
                .ok_or(EngineError::MissingProperty)?
        }
        (Step::Item(index), Value::List(list)) => {
            let list = Shared::make_mut(list);
            let mut item = list.get(index as usize).ok_or(EngineError::OutOfRange)?.clone();
            if last {
                return list.set(index as usize, slot).map(Some);
            }
            let old = write(&mut item, rest, keys, slot)?;
            list.set(index as usize, item)?;
            Ok(old)
        }
        (Step::Element(row, column), Value::Array(array)) => {
            let array = Shared::make_mut(array);
            let (row, column) = (row as usize, column as usize);
            let mut element = array.get(row, column).ok_or(EngineError::OutOfRange)?.clone();
            if last {
                return array.set(row, column, slot).map(Some);
            }
            let old = write(&mut element, rest, keys, slot)?;
            array.set(row, column, element)?;
            Ok(old)
        }
        (Step::Field(field, row), Value::Table(table)) => {
            let table = Shared::make_mut(table);
            let mut cell = table.get(row as usize, field).ok_or(EngineError::OutOfRange)?.clone();
            if last {
                return table.set(row as usize, field, slot).map(Some);
            }
            let old = write(&mut cell, rest, keys, slot)?;
            table.set(row as usize, field, cell)?;
            Ok(old)
        }
        (Step::Cell(row, column), Value::Grid(grid)) => {
            let grid = Shared::make_mut(grid);
            if last {
                return grid.set(row, column, slot);
            }
            let mut cell = grid.get(row, column).ok_or(EngineError::OutOfRange)?.clone();
            let old = write(&mut cell, rest, keys, slot)?;
            grid.set(row, column, cell)?;
            Ok(old)
        }
        _ => Err(EngineError::InvalidReference),
    }
}
