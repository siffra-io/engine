//! Reading and writing one slot raw, with no checks and no follow-on
//! changes: what a change record's entries are replayed with (R104).

use crate::address::{Address, Keys, Root, Step};
use crate::document::{BlockId, DATA, Document, NAME};
use crate::error::EngineError;
use crate::grid::{Grid, Removed};
use crate::lines::{Axis, LineShift};
use crate::names::{Named, Owner};
use crate::object::{Object, same_key};
use crate::reach::Reached;
use crate::record::Entry;
use crate::shared::{Shared, Text};
use crate::slot::{Input, Slot};
use crate::value::Value;

/// Reading and writing one slot raw, for entries.
impl Document {
    /// The record at a block or named item address, or `None` when nothing
    /// is there. A named item's reference isn't followed: its slot is the
    /// named item itself.
    pub(crate) fn peek(&self, at: &Address) -> Option<Slot> {
        let mut reached = match at.root {
            Root::Block(id) => Reached::Block(self.blocks.get(&id)?),
            Root::Name(id) => match &self.names.get(&id)?.content {
                Named::Value(slot) => Reached::Slot(slot),
                Named::Reference(_) => return None,
            },
        };
        for &step in &at.path {
            reached = self.step(reached, step).ok()?;
        }
        match reached {
            // What a record keeps is as it reads now (`grid_lag.rs`).
            Reached::Slot(Slot {
                input: Input::Formula(formula),
                style,
                validation,
            }) => Some(Slot {
                input: Input::Formula(self.current(at, formula).detached()),
                style: *style,
                validation: *validation,
            }),
            Reached::Slot(slot) => Some(slot.clone()),
            _ => None,
        }
    }

    /// Where the key at the end of `at` sits in its Object, and how it is
    /// spelled there (R27).
    pub(crate) fn key_place(&self, at: &Address) -> Option<(usize, Text)> {
        let (Step::Key(id), parent) = at.path.split_last()? else {
            return None;
        };
        let key = self.keys.key(*id)?;
        let parent = Address {
            root: at.root,
            path: parent.to_vec(),
        };
        if let (Root::Block(block), true) = (at.root, parent.path.is_empty()) {
            return self.blocks.get(&block)?.object().place(key);
        }
        match self.peek(&parent)?.value()? {
            Value::Object(object) => object.place(key),
            _ => None,
        }
    }

    /// Puts `to` at `at`, or takes the slot out when `to` is `None`, with no
    /// checks and no follow-on changes. A block's `_name` moves its claim in
    /// the namespace (R12).
    pub(crate) fn put(
        &mut self,
        at: &Address,
        to: Option<&Slot>,
        place: Option<&(usize, Text)>,
    ) -> Result<(), EngineError> {
        self.settle_under(at);
        let keys = self.keys.clone();
        match at.root {
            Root::Block(id) => {
                let Some((Step::Key(first), rest)) = at.path.split_first() else {
                    return Err(EngineError::InvalidReference);
                };
                let key = keys.key(*first).ok_or(EngineError::InvalidReference)?.to_string();
                let naming = rest.is_empty() && same_key(&key, NAME);
                let old_name = if naming {
                    self.block_name(id).map(String::from)
                } else {
                    None
                };
                if rest.is_empty() {
                    // A Grid put back may have line shifts waiting.
                    self.lagging = true;
                }
                let object = self.block_object_mut(id)?;
                if rest.is_empty() {
                    put_key(object, &key, to, place)?;
                } else {
                    object
                        .update(&key, |slot| put_in(slot, rest, &keys, to, place))
                        .ok_or(EngineError::MissingProperty)??;
                }
                if naming {
                    if let Some(old) = old_name {
                        self.namespace.release(&old);
                    }
                    if let Some(new) = self.block_name(id).map(String::from) {
                        self.namespace.claim(&new, Owner::Block(id))?;
                    }
                }
            }
            Root::Name(id) => {
                let item = self.names.get_mut(&id).ok_or(EngineError::MissingBlock)?;
                let Named::Value(slot) = &mut item.content else {
                    return Err(EngineError::InvalidReference);
                };
                if at.path.is_empty() {
                    *slot = to.cloned().ok_or(EngineError::InvalidReference)?;
                } else {
                    put_in(slot, &at.path, &keys, to, place)?;
                }
            }
        }
        self.edited(at);
        Ok(())
    }

    /// Removes the property at `at` (R31). A block's `_name` frees its name
    /// (R12).
    pub(crate) fn remove_slot(&mut self, at: &Address) -> Result<(), EngineError> {
        self.put(at, None, None)
    }

    /// Runs `change` on the block's Grid.
    pub(crate) fn with_grid<R>(
        &mut self,
        block: BlockId,
        change: impl FnOnce(&mut Grid) -> Result<R, EngineError>,
    ) -> Result<R, EngineError> {
        self.block_object_mut(block)?
            .update(DATA, |slot| match &mut slot.input {
                Input::Value(Value::Grid(grid)) => change(Shared::make_mut(grid)),
                _ => Err(EngineError::InvalidReference),
            })
            .ok_or(EngineError::MissingProperty)?
    }

    /// Writes down a line shift of the block's Grid (R42).
    pub(crate) fn journal_lines(&mut self, block: BlockId, axis: Axis, shift: LineShift, removed: &Removed) {
        if self.journal.is_some() {
            self.journal_push(Entry::Lines {
                block,
                axis,
                shift,
                removed: removed.clone(),
            });
        }
    }
}

/// Puts or takes out one key of an Object. A key put back goes to its old
/// place with its old spelling (R27).
fn put_key(
    object: &mut Object,
    key: &str,
    to: Option<&Slot>,
    place: Option<&(usize, Text)>,
) -> Result<(), EngineError> {
    match to {
        Some(slot) if object.get(key).is_some() => {
            object.update(key, |old| *old = slot.clone());
        }
        Some(slot) => {
            let (at, spelling) = place.ok_or(EngineError::InvalidReference)?;
            object.insert_at(*at, spelling, slot.clone());
        }
        None => {
            object.remove(key);
        }
    }
    Ok(())
}

/// Puts `to` at the end of `path`, inside `slot`.
fn put_in(
    slot: &mut Slot,
    path: &[Step],
    keys: &Keys,
    to: Option<&Slot>,
    place: Option<&(usize, Text)>,
) -> Result<(), EngineError> {
    let Some((&step, rest)) = path.split_first() else {
        *slot = to.cloned().ok_or(EngineError::InvalidReference)?;
        return Ok(());
    };
    let Input::Value(value) = &mut slot.input else {
        return Err(EngineError::InvalidReference);
    };
    let last = rest.is_empty();
    let whole = |to: Option<&Slot>| to.cloned().ok_or(EngineError::InvalidReference);
    match (step, value) {
        (Step::Key(id), Value::Object(object)) => {
            let key = keys.key(id).ok_or(EngineError::InvalidReference)?.to_string();
            let object = Shared::make_mut(object);
            if last {
                return put_key(object, &key, to, place);
            }
            object
                .update(&key, |inner| put_in(inner, rest, keys, to, place))
                .ok_or(EngineError::MissingProperty)?
        }
        (Step::Item(index), Value::List(list)) => {
            let list = Shared::make_mut(list);
            let mut inner = list.get(index as usize).ok_or(EngineError::OutOfRange)?.clone();
            if last {
                inner = whole(to)?;
            } else {
                put_in(&mut inner, rest, keys, to, place)?;
            }
            list.set(index as usize, inner).map(|_| ())
        }
        (Step::Element(row, column), Value::Array(array)) => {
            let array = Shared::make_mut(array);
            let (row, column) = (row as usize, column as usize);
            let mut inner = array.get(row, column).ok_or(EngineError::OutOfRange)?.clone();
            if last {
                inner = whole(to)?;
            } else {
                put_in(&mut inner, rest, keys, to, place)?;
            }
            array.set(row, column, inner).map(|_| ())
        }
        (Step::Field(field, row), Value::Table(table)) => {
            let table = Shared::make_mut(table);
            let mut inner = table.get(row as usize, field).ok_or(EngineError::OutOfRange)?.clone();
            if last {
                inner = whole(to)?;
            } else {
                put_in(&mut inner, rest, keys, to, place)?;
            }
            table.set(row as usize, field, inner).map(|_| ())
        }
        (Step::Cell(row, column), Value::Grid(grid)) => {
            let grid = Shared::make_mut(grid);
            if last {
                return grid
                    .set(row, column, to.cloned().unwrap_or_else(Slot::empty))
                    .map(|_| ());
            }
            let mut inner = grid.get(row, column).ok_or(EngineError::OutOfRange)?.clone();
            put_in(&mut inner, rest, keys, to, place)?;
            grid.set(row, column, inner).map(|_| ())
        }
        _ => Err(EngineError::InvalidReference),
    }
}
