//! Formulas that arrive inside a value read it once it is stored.
//!
//! A formula inside a value is compiled before the value is stored,
//! so a step into that same value (`Months[2]` inside Months' List) can't
//! be typed yet and is kept as written. Kept that way, it is
//! filed as a read of the whole value, its own slot included, and shows a
//! cycle that isn't there. Once the value is stored, each such reference is
//! read again, exactly as if it had been typed into the stored value.

use crate::address::{Address, Keys, Step};
use crate::document::Document;
use crate::field_formulas::rowless;
use crate::formula::{FormulaRef, RefStep, Target};
use crate::reach::Reached;
use crate::slot::{Input, Slot};
use crate::value::Value;

/// A reference with steps kept as written, waiting for a value to type them.
fn untyped(reference: &FormulaRef) -> bool {
    !matches!(reference.target, Target::Unresolved(_))
        && reference
            .path
            .iter()
            .any(|step| matches!(step, RefStep::Position(_) | RefStep::FieldName(_)))
}

impl Document {
    /// After a value was stored at `at`: every formula inside it with steps
    /// kept as written reads them again against the document now. A step
    /// that still doesn't fit stays as it was.
    pub(crate) fn type_inside(&mut self, at: &Address) {
        let mut found = Vec::new();
        let mut keys = self.keys.clone();
        if let Ok(Reached::Slot(slot)) = self.reach(at) {
            waiting(slot, at.clone(), &mut keys, &mut found);
            // R239: a calculated field with no rows has a formula too.
            rowless(slot, &mut keys, &mut found, &mut |_| at.clone());
        }
        self.keys = keys;
        for at in found {
            let Some(formula) = self.formula_to_rewrite(&at) else {
                continue;
            };
            let mut again = |reference: &FormulaRef| -> Result<Option<FormulaRef>, ()> {
                Ok(if untyped(reference) {
                    self.read_again(reference, &at).filter(|read| !untyped(read))
                } else {
                    None
                })
            };
            if let Ok(Some(node)) = formula.tree().map_references(&mut again) {
                let formula = self.intern(node);
                let _ = self.replace_formula(&at, formula);
            }
        }
    }
}

/// The formula slots under `slot` with a reference waiting to be typed. A
/// Grid is passed over: positions into a Grid are cells, typed when written.
fn waiting(slot: &Slot, at: Address, keys: &mut Keys, found: &mut Vec<Address>) {
    let value = match &slot.input {
        Input::Formula(formula) => {
            if formula.tree().references().into_iter().any(untyped) {
                found.push(at);
            }
            return;
        }
        Input::Value(value) => value,
        Input::Text(_) => return,
    };
    match value {
        Value::Object(object) => {
            for (key, slot) in object.entries() {
                waiting(slot, at.clone().then(Step::Key(keys.intern(key))), keys, found);
            }
        }
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                waiting(slot, at.clone().then(Step::Item(index as u32)), keys, found);
            }
        }
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                waiting(
                    slot,
                    at.clone().then(Step::Element(row as u32, column as u32)),
                    keys,
                    found,
                );
            }
        }
        Value::Table(table) => {
            for row in 0..table.row_count() {
                for field in table.fields() {
                    if let Some(slot) = table.get(row, field.id) {
                        waiting(slot, at.clone().then(Step::Field(field.id, row as u32)), keys, found);
                    }
                }
            }
        }
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Grid(_) | Value::Function(_) => {}
    }
}
