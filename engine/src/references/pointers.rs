//! R60, R65: every style id and validation id the document holds points at
//! something. A dangling id answers `missing_style` or `missing_validation`.
//! Id 0 is never given, so it answers them too.
//!
//! Values are built on their own and then put into the document, so the check
//! runs where they go in: a block's property, a named item, a comment message,
//! a style part, a validation object. It walks every slot inside, and every
//! row, column and field style.

use crate::document::Document;
use crate::error::EngineError;
use crate::object::Object;
use crate::slot::{Slot, StyleId, ValidationId};
use crate::value::Value;

impl Document {
    /// R60, R65: the slot and everything inside it point only at styles and
    /// validations the document has.
    pub(crate) fn check_pointers(&self, slot: &Slot) -> Result<(), EngineError> {
        self.check_style(slot.style)?;
        self.check_validation_id(slot.validation)?;
        match slot.value() {
            Some(value) => self.check_value_pointers(value),
            None => Ok(()),
        }
    }

    pub(crate) fn check_object_pointers(&self, object: &Object) -> Result<(), EngineError> {
        object.entries().try_for_each(|(_, slot)| self.check_pointers(slot))
    }

    fn check_value_pointers(&self, value: &Value) -> Result<(), EngineError> {
        match value {
            Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => Ok(()),
            Value::Object(object) => self.check_object_pointers(object),
            Value::List(list) => list.iter().try_for_each(|slot| self.check_pointers(slot)),
            Value::Array(array) => {
                array
                    .filled_cells()
                    .try_for_each(|(_, slot)| self.check_pointers(slot))?;
                array
                    .row_styles()
                    .chain(array.column_styles())
                    .try_for_each(|(_, style)| self.check_style(Some(style)))
            }
            Value::Table(table) => {
                for field in table.fields() {
                    self.check_style(table.field_style(field.id))?;
                }
                for (_, id) in table.field_validations() {
                    self.check_validation_id(Some(id))?;
                }
                for row in 0..table.row_count() {
                    self.check_style(table.row_style(row))?;
                    for field in table.fields() {
                        if let Some(slot) = table.get(row, field.id) {
                            self.check_pointers(slot)?;
                        }
                    }
                }
                Ok(())
            }
            Value::Grid(grid) => {
                grid.cells().try_for_each(|(_, slot)| self.check_pointers(slot))?;
                grid.row_validations()
                    .chain(grid.column_validations())
                    .try_for_each(|(_, id)| self.check_validation_id(Some(id)))?;
                grid.row_styles()
                    .chain(grid.column_styles())
                    .try_for_each(|(_, style)| self.check_style(Some(style)))
            }
        }
    }

    /// A style id has to be in the dictionary (R60): `missing_style`.
    pub(crate) fn check_style_id(&self, style: Option<StyleId>) -> Result<(), EngineError> {
        self.check_style(style)
    }

    /// A validation id has to be in the table (R65): `missing_validation`.
    pub(crate) fn check_validation_id(&self, validation: Option<ValidationId>) -> Result<(), EngineError> {
        match validation {
            Some(validation) if !self.validations.contains(validation) => Err(EngineError::MissingValidation),
            _ => Ok(()),
        }
    }

    fn check_style(&self, style: Option<StyleId>) -> Result<(), EngineError> {
        match style {
            Some(style) if !self.styles.contains(style) => Err(EngineError::MissingStyle),
            _ => Ok(()),
        }
    }
}
