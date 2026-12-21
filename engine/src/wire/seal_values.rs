//! R102: a sealed record's slots, Objects and values.

use crate::kinds::ErrorKind;
use crate::object::Object;
use crate::slot::{Input, Slot};
use crate::value::{Literal, Value};
use crate::wire::seal::Sealer;

impl Sealer {
    pub(super) fn slot(&mut self, slot: &Slot) {
        match &slot.input {
            Input::Value(value) => {
                self.u8(0);
                self.value(value);
            }
            Input::Formula(formula) => {
                self.u8(1);
                self.node(formula.tree());
            }
            // Never stored, so never in a record: sealed as Empty.
            Input::Text(_) => {
                self.u8(0);
                self.value(&Value::Empty);
            }
        }
        self.option_u32(slot.style.map(|id| id.0));
        self.option_u32(slot.validation.map(|id| id.0));
    }

    pub(super) fn object(&mut self, object: &Object) {
        self.count(object.len());
        for (key, slot) in object.entries() {
            self.text(key);
            self.slot(slot);
        }
    }

    fn lines(&mut self, lines: impl Iterator<Item = (u32, u32)>) {
        let lines: Vec<(u32, u32)> = lines.collect();
        self.count(lines.len());
        for (line, value) in lines {
            self.u32(line);
            self.u32(value);
        }
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Empty => self.u8(0),
            // R182: a function value never reaches a slot; sealed as the
            // `#CALC!` it reads as.
            Value::Function(_) => self.value(&Value::error(crate::kinds::ErrorKind::Calc)),
            Value::Literal(literal) => {
                let (tag, n) = match literal {
                    Literal::Text(text) => {
                        self.u8(1);
                        self.text(text);
                        return;
                    }
                    Literal::Boolean(b) => {
                        self.u8(2);
                        self.bool(*b);
                        return;
                    }
                    Literal::Number(n) => (3, n),
                    Literal::Date(n) => (4, n),
                    Literal::Time(n) => (5, n),
                    Literal::DateTime(n) => (6, n),
                    Literal::Duration(n) => (7, n),
                };
                self.u8(tag);
                self.f64(*n);
            }
            Value::Error(error) => {
                self.u8(8);
                self.error_kind(error.kind);
                self.option(error.origin.as_ref(), Sealer::address);
                self.count(error.addresses.len());
                for address in error.addresses.iter() {
                    self.address(address);
                }
            }
            Value::Object(object) => {
                self.u8(9);
                self.object(object);
            }
            Value::List(list) => {
                self.u8(10);
                self.count(list.len());
                for slot in list.iter() {
                    self.slot(slot);
                }
            }
            Value::Array(array) => {
                self.u8(11);
                self.count(array.rows());
                self.count(array.columns());
                self.count(array.filled());
                for ((row, column), slot) in array.filled_cells() {
                    self.count(row);
                    self.count(column);
                    self.slot(slot);
                }
                self.lines(array.row_styles().map(|(line, id)| (line as u32, id.0)));
                self.lines(array.column_styles().map(|(line, id)| (line as u32, id.0)));
            }
            Value::Table(table) => {
                self.u8(12);
                self.count(table.fields().len());
                for field in table.fields() {
                    self.u32(field.id.0);
                    self.text(&field.name);
                }
                self.u32(table.next_field());
                self.count(table.row_count());
                for row in 0..table.row_count() {
                    for field in table.fields() {
                        match table.get(row, field.id) {
                            Some(slot) => self.slot(slot),
                            None => self.slot(&Slot::empty()),
                        }
                    }
                    self.option_u32(table.row_style(row).map(|id| id.0));
                    self.option_u32(table.row_height(row));
                }
                let (styles, widths) = table.field_looks();
                self.lines(styles.iter().map(|(field, id)| (field.0, id.0)));
                self.lines(widths.iter().map(|(field, units)| (field.0, *units)));
                self.lines(table.field_validations().map(|(field, id)| (field.0, id.0)));
                self.count(table.filters().len());
                for filter in table.filters() {
                    self.u32(filter.field.0);
                    self.u8(filter.op.byte());
                    self.value(&filter.value);
                }
            }
            Value::Grid(grid) => {
                self.u8(13);
                self.count(grid.len());
                for ((row, column), slot) in grid.cells_current() {
                    self.u32(row);
                    self.u32(column);
                    self.slot(&slot);
                }
                self.lines(grid.row_styles().map(|(line, id)| (line, id.0)));
                self.lines(grid.column_styles().map(|(line, id)| (line, id.0)));
                self.lines(grid.row_sizes());
                self.lines(grid.column_sizes());
                self.lines(grid.row_validations().map(|(line, id)| (line, id.0)));
                self.lines(grid.column_validations().map(|(line, id)| (line, id.0)));
            }
        }
    }

    pub(super) fn error_kind(&mut self, kind: ErrorKind) {
        self.u8(crate::wire::codes::error_byte(kind));
    }
}
