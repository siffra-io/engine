//! R199, closing open question 27: on save, looks and validation objects
//! nothing points at are left out. What a kept look or validation object
//! points at is kept too. Kept ones keep their ids.

use std::collections::BTreeSet;

use crate::document::Document;
use crate::names::Named;
use crate::object::Object;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::styles::PartKind;
use crate::value::Value;

/// The style ids and validation ids something points at.
#[derive(Default)]
pub(crate) struct Used {
    pub(crate) styles: BTreeSet<u32>,
    pub(crate) validations: BTreeSet<u32>,
}

impl Used {
    fn style(&mut self, id: Option<StyleId>) {
        if let Some(id) = id {
            self.styles.insert(id.0);
        }
    }

    fn validation(&mut self, id: Option<ValidationId>) {
        if let Some(id) = id {
            self.validations.insert(id.0);
        }
    }

    fn object(&mut self, object: &Object) {
        for (_, slot) in object.entries() {
            self.slot(slot);
        }
    }

    fn slot(&mut self, slot: &Slot) {
        self.style(slot.style);
        self.validation(slot.validation);
        if let Input::Value(value) = &slot.input {
            self.value(value);
        }
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Object(object) => self.object(object),
            Value::List(list) => list.iter().for_each(|slot| self.slot(slot)),
            Value::Array(array) => {
                array.filled_cells().for_each(|(_, slot)| self.slot(slot));
                array
                    .row_styles()
                    .chain(array.column_styles())
                    .for_each(|(_, id)| self.style(Some(id)));
            }
            Value::Table(table) => {
                for field in table.fields() {
                    self.style(table.field_style(field.id));
                    self.validation(table.field_validation(field.id));
                }
                for row in 0..table.row_count() {
                    self.style(table.row_style(row));
                    for field in table.fields() {
                        if let Some(slot) = table.get(row, field.id) {
                            self.slot(slot);
                        }
                    }
                }
            }
            Value::Grid(grid) => {
                grid.cells().for_each(|(_, slot)| self.slot(slot));
                grid.row_styles()
                    .chain(grid.column_styles())
                    .for_each(|(_, id)| self.style(Some(id)));
                grid.row_validations()
                    .chain(grid.column_validations())
                    .for_each(|(_, id)| self.validation(Some(id)));
            }
            Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
        }
    }
}

/// Every look and validation object the document points at, through the
/// ones kept as well.
pub(crate) fn used(doc: &Document) -> Used {
    let mut used = Used::default();
    for (_, block) in doc.blocks() {
        used.object(block.object());
    }
    for item in doc.names.values() {
        if let Named::Value(slot) = &item.content {
            used.slot(slot);
        }
    }
    for (_, comment) in doc.comments() {
        used.object(comment.object());
    }
    used.object(doc.settings());
    // R227: a named style's look is kept, used or not.
    for (_, style) in doc.named_styles() {
        used.style(Some(style.look));
    }
    // A kept look or validation object can point at more (R60, R65).
    let mut seen_styles = BTreeSet::new();
    let mut seen_rules = BTreeSet::new();
    loop {
        let styles: Vec<u32> = used.styles.difference(&seen_styles).copied().collect();
        let rules: Vec<u32> = used.validations.difference(&seen_rules).copied().collect();
        if styles.is_empty() && rules.is_empty() {
            break;
        }
        for id in styles {
            seen_styles.insert(id);
            if let Some(look) = doc.styles().look(StyleId(id)) {
                let parts = [look.font, look.fill, look.border, look.alignment, look.protection];
                for (kind, part) in PartKind::ALL.into_iter().zip(parts) {
                    if let Some(object) = part.and_then(|part| doc.styles().part(kind, part)) {
                        used.object(object);
                    }
                }
            }
        }
        for id in rules {
            seen_rules.insert(id);
            if let Some(object) = doc.validations().get(ValidationId(id)) {
                used.object(object);
            }
        }
    }
    used
}
