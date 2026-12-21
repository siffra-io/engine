//! R224: the workbook's settings Object. The engine stores it and reads it
//! nowhere: no formula reaches it and nothing in it is calculated.

use crate::document::Document;
use crate::error::EngineError;
use crate::object::Object;
use crate::record::Entry;
use crate::same::same_object;
use crate::slot::{Input, Slot};
use crate::value::Value;

impl Document {
    /// The workbook's settings (R224). Empty until the app sets them.
    pub fn settings(&self) -> &Object {
        &self.settings
    }

    /// R224: puts this Object in place of the settings, with its record
    /// entry. Constants only: a formula, a Grid, a Table, an Array, or a
    /// style or validation id anywhere inside answers `invalid_shape`.
    pub(crate) fn set_settings(&mut self, object: Object) -> Result<(), EngineError> {
        check_settings(&object)?;
        let before = std::mem::replace(&mut self.settings, object);
        if !same_object(&before, &self.settings) {
            let after = self.settings.clone();
            self.journal_push(Entry::Settings { before, after });
        }
        Ok(())
    }

    /// R224: the settings a file holds, with the same checks.
    pub(crate) fn put_settings(&mut self, object: Object) -> Result<(), EngineError> {
        check_settings(&object)?;
        self.settings = object;
        Ok(())
    }
}

/// R224: constants only, within the nesting limit (R90).
fn check_settings(object: &Object) -> Result<(), EngineError> {
    if object.depth() > crate::limits::MAX_DEPTH {
        return Err(EngineError::TooDeep);
    }
    object.entries().try_for_each(|(_, slot)| plain(slot))
}

fn plain(slot: &Slot) -> Result<(), EngineError> {
    if slot.style.is_some() || slot.validation.is_some() {
        return Err(EngineError::InvalidShape);
    }
    match &slot.input {
        Input::Value(Value::Empty | Value::Literal(_)) => Ok(()),
        Input::Value(Value::Object(object)) => object.entries().try_for_each(|(_, slot)| plain(slot)),
        Input::Value(Value::List(list)) => list.iter().try_for_each(plain),
        Input::Value(Value::Error(_) | Value::Function(_) | Value::Array(_) | Value::Table(_) | Value::Grid(_))
        | Input::Formula(_)
        | Input::Text(_) => Err(EngineError::InvalidShape),
    }
}
