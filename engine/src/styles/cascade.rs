//! R63: the style a slot shows.

use crate::address::{Address, Root, Step};
use crate::document::Document;
use crate::error::EngineError;
use crate::names::Named;
use crate::reach::{At, Reached};
use crate::slot::StyleId;
use crate::value::Value;

impl Document {
    /// R63: the style a slot shows. Its own style, else for a Grid cell or an
    /// Array element its row's style, then its column's; for a Table cell its
    /// row's style, then its field's. Every other slot has only its own style.
    /// A blank Grid cell has no style of its own, so it shows its row's or
    /// column's. A whole block isn't a slot and answers `invalid_reference`.
    /// An address that reaches nothing answers what
    /// `reach` answers.
    pub fn shown_style(&self, address: &Address) -> Result<Option<StyleId>, EngineError> {
        crate::new_ids::outside(address)?;
        let address = self.through_names(address)?;
        let Some((&last, path)) = address.path.split_last() else {
            return match self.reach(&address)? {
                Reached::Slot(slot) => Ok(slot.style),
                Reached::Block(_) | Reached::Blank => Err(EngineError::InvalidReference),
            };
        };
        let container = self.reach(&Address {
            root: address.root,
            path: path.to_vec(),
        })?;
        let own = match self.step(container, last)? {
            Reached::Slot(slot) => slot.style,
            Reached::Block(_) | Reached::Blank => None,
        };
        if own.is_some() {
            return Ok(own);
        }
        Ok(match (last, container.at()?) {
            (Step::Cell(row, column), At::Value(Value::Grid(grid))) => {
                grid.row_style(row).or_else(|| grid.column_style(column))
            }
            (Step::Element(row, column), At::Value(Value::Array(array))) => array
                .row_style(row as usize)
                .or_else(|| array.column_style(column as usize)),
            (Step::Field(field, row), At::Value(Value::Table(table))) => {
                table.row_style(row as usize).or_else(|| table.field_style(field))
            }
            _ => None,
        })
    }

    /// The same address with every named reference in front replaced by its
    /// target (R50), so the last step lands in the value that holds the slot.
    /// A deleted reference answers `deleted_reference` (R42), a loop `cycle`.
    fn through_names(&self, address: &Address) -> Result<Address, EngineError> {
        let mut root = address.root;
        let mut path = address.path.clone();
        let mut followed = 0;
        while let Root::Name(id) = root {
            match &self.names.get(&id).ok_or(EngineError::MissingBlock)?.content {
                Named::Value(_) => break,
                Named::Reference(reference) => {
                    if reference.deleted {
                        return Err(EngineError::DeletedReference);
                    }
                    if followed >= self.names.len() {
                        return Err(EngineError::Cycle);
                    }
                    followed += 1;
                    let mut full = reference.target.path.clone();
                    full.extend(path);
                    path = full;
                    root = reference.target.root;
                }
            }
        }
        Ok(Address { root, path })
    }
}
