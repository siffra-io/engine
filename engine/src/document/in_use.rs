//! R104 (gate 8): withdrawing a look or a validation object that something
//! still points at would leave a dangling id (R60, R65), so a record that
//! would do it doesn't fit. Out of order only: in stack order, whatever
//! pointed at it was undone first.

use crate::document::Document;
use crate::object::Object;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::value::Value;

impl Document {
    /// True when a slot, a row or a column has this style id.
    pub(crate) fn style_in_use(&self, id: StyleId) -> bool {
        self.named_styles.values().any(|style| style.look == id)
            || self.any_slot(&|slot| slot.style == Some(id), &|line| line == Line::Style(id))
    }

    /// R227: how many slots, and how many rows, columns and fields, have a
    /// style id that is `wanted`.
    pub(crate) fn count_styles(&self, wanted: &dyn Fn(StyleId) -> bool) -> (u64, u64) {
        let slots = std::cell::Cell::new(0u64);
        let lines = std::cell::Cell::new(0u64);
        self.any_slot(
            &|slot| {
                if slot.style.is_some_and(wanted) {
                    slots.set(slots.get() + 1);
                }
                false
            },
            &|line| {
                if matches!(line, Line::Style(id) if wanted(id)) {
                    lines.set(lines.get() + 1);
                }
                false
            },
        );
        (slots.get(), lines.get())
    }

    /// True when a slot, a row, a column or a field has this validation id
    /// (R146).
    pub(crate) fn validation_in_use(&self, id: ValidationId) -> bool {
        self.any_slot(&|slot| slot.validation == Some(id), &|line| {
            line == Line::Validation(id)
        })
    }

    fn any_slot(&self, slot: &dyn Fn(&Slot) -> bool, line: &dyn Fn(Line) -> bool) -> bool {
        self.blocks.values().any(|block| in_object(block.object(), slot, line))
            || self.names.values().any(|item| match &item.content {
                crate::names::Named::Value(value) => in_slot(value, slot, line),
                crate::names::Named::Reference(_) => false,
            })
            || self
                .comments
                .values()
                .any(|comment| in_object(comment.object(), slot, line))
    }
}

/// A row's, column's or field's style or validation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Style(StyleId),
    Validation(ValidationId),
}

fn in_object(object: &Object, slot: &dyn Fn(&Slot) -> bool, line: &dyn Fn(Line) -> bool) -> bool {
    object.entries().any(|(_, s)| in_slot(s, slot, line))
}

fn in_slot(s: &Slot, slot: &dyn Fn(&Slot) -> bool, line: &dyn Fn(Line) -> bool) -> bool {
    slot(s)
        || match &s.input {
            Input::Value(value) => in_value(value, slot, line),
            Input::Formula(_) | Input::Text(_) => false,
        }
}

fn in_value(value: &Value, slot: &dyn Fn(&Slot) -> bool, line: &dyn Fn(Line) -> bool) -> bool {
    let style = |style: StyleId| line(Line::Style(style));
    let validation = |id: ValidationId| line(Line::Validation(id));
    match value {
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => false,
        Value::Object(object) => in_object(object, slot, line),
        Value::List(list) => list.iter().any(|s| in_slot(s, slot, line)),
        Value::Array(array) => {
            array.filled_cells().any(|(_, s)| in_slot(s, slot, line))
                || array.row_styles().chain(array.column_styles()).any(|(_, id)| style(id))
        }
        Value::Table(table) => {
            (0..table.row_count()).any(|row| {
                table.row_style(row).is_some_and(style)
                    || table
                        .fields()
                        .iter()
                        .any(|field| table.get(row, field.id).is_some_and(|s| in_slot(s, slot, line)))
            }) || table
                .fields()
                .iter()
                .any(|field| table.field_style(field.id).is_some_and(style))
                || table.field_validations().any(|(_, id)| validation(id))
        }
        Value::Grid(grid) => {
            grid.cells().any(|(_, s)| in_slot(s, slot, line))
                || grid.row_styles().chain(grid.column_styles()).any(|(_, id)| style(id))
                || grid
                    .row_validations()
                    .chain(grid.column_validations())
                    .any(|(_, id)| validation(id))
        }
    }
}
