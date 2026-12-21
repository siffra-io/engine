//! R40–R46: walking an address through the document. The display text built
//! from an address lives in `text.rs`.

use crate::address::{Address, KeyId, Root, Step};
use crate::document::{Block, Document};
use crate::error::{EngineError, Question};
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::names::Named;
use crate::object::Object;
use crate::slot::Slot;
use crate::value::Value;

/// What an address reaches.
#[derive(Clone, Copy, Debug)]
pub enum Reached<'a> {
    /// A whole block: an address with no steps from a block.
    Block(&'a Block),
    /// A slot (R30).
    Slot(&'a Slot),
    /// A Grid cell inside the limits that holds nothing, so it isn't stored
    /// (R20).
    Blank,
}

/// The value a walk stands on between steps.
#[derive(Clone, Copy)]
pub(crate) enum At<'a> {
    Object(&'a Object),
    Value(&'a Value),
    Blank,
}

impl<'a> Reached<'a> {
    pub(crate) fn at(self) -> Result<At<'a>, EngineError> {
        match self {
            Reached::Block(block) => Ok(At::Object(block.object())),
            Reached::Slot(slot) => match slot.value() {
                Some(value) => Ok(At::Value(value)),
                None => Err(EngineError::Unspecified(Question::IntoFormulaResult)),
            },
            Reached::Blank => Ok(At::Blank),
        }
    }
}

impl Document {
    /// Walks an address to what it points at (R40). A block that doesn't exist
    /// answers `missing_block`, a field `missing_field`, a position outside its
    /// value `out_of_range`. A named item holding a reference is followed
    /// (R50).
    pub fn reach(&self, address: &Address) -> Result<Reached<'_>, EngineError> {
        crate::new_ids::outside(address)?;
        let mut reached = self.reach_root(address.root)?;
        for &step in &address.path {
            reached = self.step(reached, step)?;
        }
        Ok(reached)
    }

    /// A named item's reference is followed (R50). A reference is stored as it
    /// is, so named items can point at each other in a loop; following one
    /// answers `cycle` (R50). A reference into deleted Grid rows or
    /// columns answers `deleted_reference` (R42).
    pub(crate) fn reach_root(&self, root: Root) -> Result<Reached<'_>, EngineError> {
        let mut root = root;
        // The paths of the references followed, outermost first.
        let mut paths: Vec<&[Step]> = Vec::new();
        let mut reached = loop {
            match root {
                Root::Block(id) => {
                    break self
                        .blocks
                        .get(&id)
                        .map(Reached::Block)
                        .ok_or(EngineError::MissingBlock)?;
                }
                Root::Name(id) => match &self.names.get(&id).ok_or(EngineError::MissingBlock)?.content {
                    Named::Value(slot) => break Reached::Slot(slot),
                    Named::Reference(reference) => {
                        if reference.deleted {
                            return Err(EngineError::DeletedReference);
                        }
                        // A range isn't one slot (R41): its values are read
                        // with `Document::result` (R50).
                        if reference.range.is_some() {
                            return Err(EngineError::InvalidReference);
                        }
                        if paths.len() >= self.names.len() {
                            return Err(EngineError::Cycle);
                        }
                        let target = &reference.target;
                        paths.push(&target.path);
                        root = target.root;
                    }
                },
            }
        };
        for path in paths.into_iter().rev() {
            for &step in path {
                reached = self.step(reached, step)?;
            }
        }
        Ok(reached)
    }

    pub(crate) fn step<'a>(&'a self, from: Reached<'a>, step: Step) -> Result<Reached<'a>, EngineError> {
        let at = from.at()?;
        let slot = match (step, at) {
            (Step::Key(id), At::Object(object)) => self.property(object, id)?,
            (Step::Key(id), At::Value(Value::Object(object))) => self.property(object, id)?,
            (Step::Item(index), At::Value(Value::List(list))) => {
                list.get(index as usize).ok_or(EngineError::OutOfRange)?
            }
            (Step::Element(row, column), At::Value(Value::Array(array))) => array
                .get(row as usize, column as usize)
                .ok_or(EngineError::OutOfRange)?,
            (Step::Cell(row, column), At::Value(Value::Grid(grid))) => {
                if row >= GRID_ROWS || column >= GRID_COLUMNS {
                    return Err(EngineError::OutOfRange);
                }
                return Ok(grid.get(row, column).map_or(Reached::Blank, Reached::Slot));
            }
            (Step::Field(field, row), At::Value(Value::Table(table))) => {
                if !table.fields().iter().any(|f| f.id == field) {
                    return Err(EngineError::MissingField);
                }
                table.get(row as usize, field).ok_or(EngineError::OutOfRange)?
            }
            _ => return Err(EngineError::InvalidReference),
        };
        Ok(Reached::Slot(slot))
    }

    fn property<'a>(&self, object: &'a Object, id: KeyId) -> Result<&'a Slot, EngineError> {
        let key = self.keys.key(id).ok_or(EngineError::InvalidReference)?;
        match object.get(key) {
            Some(slot) => Ok(slot),
            None => Err(EngineError::MissingProperty),
        }
    }
}
