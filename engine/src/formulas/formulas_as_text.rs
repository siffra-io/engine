//! A formula inside a value travels as its text.
//! A message carries it as `Input::Text`; `apply` compiles it before the
//! value is stored, so a text that doesn't compile refuses the transaction,
//! and an answer prints each stored formula back as text.
//!
//! A formula in a validation object or a look is checked against a cell
//! its text is written as if that cell were
//! A1, and a bare `B3` means the checked cell's own block. Any other value
//! can't hold a Grid on the wire, so a formula inside one never sits in a
//! cell: its relative parts count from the first cell, as a named item's
//! do. A bare `B3` there means the block the value is stored in; a named
//! value or a comment is stored in no block, so its cells name their block
//! (`Revenue!B3`).

use crate::address::{Address, Root};
use crate::document::Document;
use crate::error::EngineError;
use crate::formula_printer::Printer;
use crate::functions::Functions;
use crate::names::{NameId, Named};
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::transaction::Operation;
use crate::value::Value;

/// One change to one slot, or a refusal.
type SlotChange<'a> = dyn FnMut(&mut Slot) -> Result<(), EngineError> + 'a;

impl Document {
    /// Compiles every formula text an operation carries. Each compiles
    /// for the block its value is stored in, when there is one.
    pub(crate) fn compile_texts(
        &mut self,
        operation: &mut Operation,
        functions: &Functions,
    ) -> Result<(), EngineError> {
        // Which of the block's properties the value goes in: a formula in
        // any but `data` is on no row of its Table (R153).
        let property = match &*operation {
            Operation::SetValue { at, .. }
            | Operation::SetProperty { at, .. }
            | Operation::InsertItems { list: at, .. }
            | Operation::InsertRows { table: at, .. } => at.path.first().copied(),
            _ => None,
        };
        let Carried {
            root,
            checked,
            slots,
            values,
            objects,
        } = carried(operation);
        let any = slots.iter().any(|slot| slot_has(slot, &is_text))
            || values.iter().any(|value| value_has(value, &is_text))
            || objects.iter().any(|object| object_has(object, &is_text));
        if !any {
            return Ok(());
        }
        // A named item's own root: no block, nothing at a cell.
        let at = Address {
            root: root.unwrap_or(Root::Name(NameId(0))),
            path: property.filter(|_| root.is_some()).into_iter().collect(),
        };
        let mut compile = |slot: &mut Slot| {
            if let Input::Text(text) = &slot.input {
                let formula = if checked {
                    self.compile_for_check(text, functions, false)?
                } else {
                    self.compile(text, &at, functions)?
                };
                slot.input = Input::Formula(formula);
            }
            Ok(())
        };
        for slot in slots {
            in_slot(slot, &is_text, &mut compile)?;
        }
        for value in values {
            in_value(value, &is_text, &mut compile)?;
        }
        for object in objects {
            in_object(object, &is_text, &mut compile)?;
        }
        Ok(())
    }

    /// R199: compiles every formula text inside a slot a file holds, as
    /// `apply` compiles one a message carries: for `root`'s block, or
    /// against a checked cell for a look or a validation object.
    pub(crate) fn compile_slot_texts(
        &mut self,
        slot: &mut Slot,
        root: Option<Root>,
        checked: bool,
        functions: &Functions,
    ) -> Result<(), EngineError> {
        let at = Address {
            root: root.unwrap_or(Root::Name(NameId(0))),
            path: Vec::new(),
        };
        in_slot(slot, &is_text, &mut |slot: &mut Slot| {
            if let Input::Text(text) = &slot.input {
                let formula = if checked {
                    self.compile_for_check(text, functions, true)?
                } else {
                    self.compile_saved(text, &at, functions)?
                };
                slot.input = Input::Formula(formula);
            }
            Ok(())
        })
    }

    /// `compile_slot_texts` for an Object's entries.
    pub(crate) fn compile_object_texts(
        &mut self,
        object: &mut Object,
        root: Option<Root>,
        checked: bool,
        functions: &Functions,
    ) -> Result<(), EngineError> {
        let keys: Vec<String> = object.keys().map(str::to_string).collect();
        for key in keys {
            let Some(mut slot) = object.get(&key).cloned() else {
                continue;
            };
            self.compile_slot_texts(&mut slot, root, checked, functions)?;
            object.insert(&key, slot)?;
        }
        Ok(())
    }

    /// An Object with each stored formula inside it printed as its text, for
    /// an answer. `own` is the block it is stored in, if any.
    pub(crate) fn printed_object(
        &self,
        object: &Object,
        own: Option<Root>,
        functions: &Functions,
    ) -> Result<Object, EngineError> {
        let mut object = object.clone();
        if object_has(&object, &is_formula) {
            in_object(&mut object, &is_formula, &mut self.print(own, functions))?;
        }
        Ok(object)
    }

    /// A value with each stored formula inside it printed as its text, for
    /// an answer.
    pub(crate) fn printed(
        &self,
        mut value: Value,
        own: Option<Root>,
        functions: &Functions,
    ) -> Result<Value, EngineError> {
        in_value(&mut value, &is_formula, &mut self.print(own, functions))?;
        Ok(value)
    }

    /// Prints one formula slot as its text, counted from the first cell.
    fn print<'a>(
        &'a self,
        own: Option<Root>,
        functions: &'a Functions,
    ) -> impl FnMut(&mut Slot) -> Result<(), EngineError> + 'a {
        let printer = Printer {
            doc: self,
            functions,
            origin: (0, 0),
            own,
            spans: None,
            unnamed_broken: false,
        };
        move |slot: &mut Slot| {
            if let Input::Formula(formula) = &slot.input {
                let mut text = String::from("=");
                printer.node(formula.tree(), &mut text)?;
                slot.input = Input::Text(text);
            }
            Ok(())
        }
    }
}

/// What an operation carries: the block its values are stored in, if any,
/// and its slots, values and Objects.
#[derive(Default)]
struct Carried<'a> {
    root: Option<Root>,
    /// A validation object or a look: checked against a cell.
    checked: bool,
    slots: Vec<&'a mut Slot>,
    values: Vec<&'a mut Value>,
    objects: Vec<&'a mut Object>,
}

fn carried(operation: &mut Operation) -> Carried<'_> {
    let block = |root: Root| matches!(root, Root::Block(_)).then_some(root);
    match operation {
        Operation::SetValue { at, value } => Carried {
            root: block(at.root),
            values: vec![value],
            ..Carried::default()
        },
        Operation::SetProperty { at, slot } => Carried {
            root: block(at.root),
            slots: vec![slot],
            ..Carried::default()
        },
        Operation::MoveBlock { block: id, layout } | Operation::CopyBlock { block: id, layout, .. } => Carried {
            root: Some(Root::Block(*id)),
            values: vec![layout],
            ..Carried::default()
        },
        // A copy's layout holds no formula a block is needed for: each
        // compiles as a named value's does.
        Operation::CopyBlocks { copies } => Carried {
            values: copies.iter_mut().map(|copy| &mut copy.layout).collect(),
            ..Carried::default()
        },
        Operation::AddName {
            content: Named::Value(slot),
            ..
        }
        | Operation::ChangeName {
            content: Named::Value(slot),
            ..
        } => Carried {
            slots: vec![slot],
            ..Carried::default()
        },
        Operation::InsertRows { table, rows, .. } => Carried {
            root: block(table.root),
            slots: rows.iter_mut().flatten().collect(),
            ..Carried::default()
        },
        Operation::InsertItems { list, items, .. } => Carried {
            root: block(list.root),
            slots: items.iter_mut().collect(),
            ..Carried::default()
        },
        Operation::AddComment { message, .. }
        | Operation::AddMessage { message, .. }
        | Operation::SetComment { object: message, .. } => Carried {
            objects: vec![message],
            ..Carried::default()
        },
        Operation::AddStyle { look } => Carried {
            checked: true,
            objects: [
                &mut look.font,
                &mut look.fill,
                &mut look.border,
                &mut look.alignment,
                &mut look.protection,
            ]
            .into_iter()
            .flatten()
            .collect(),
            ..Carried::default()
        },
        Operation::AddValidation { object } => Carried {
            checked: true,
            objects: vec![object],
            ..Carried::default()
        },
        _ => Carried::default(),
    }
}

fn object_has(object: &Object, wanted: &dyn Fn(&Slot) -> bool) -> bool {
    object.entries().any(|(_, slot)| slot_has(slot, wanted))
}

/// Whether a slot holds a formula text anywhere inside it.
pub(crate) fn has_texts(slot: &Slot) -> bool {
    slot_has(slot, &is_text)
}

/// R199: a slot a file holds with each formula text inside it emptied: what
/// a block holds while the formulas that read it are compiled.
pub(crate) fn texts_emptied(slot: &Slot) -> Slot {
    let mut slot = slot.clone();
    let _ = in_slot(&mut slot, &is_text, &mut |slot: &mut Slot| {
        slot.input = Input::Value(Value::Empty);
        Ok(())
    });
    slot
}

fn is_text(slot: &Slot) -> bool {
    matches!(slot.input, Input::Text(_))
}

fn is_formula(slot: &Slot) -> bool {
    matches!(slot.input, Input::Formula(_))
}

fn slot_has(slot: &Slot, wanted: &dyn Fn(&Slot) -> bool) -> bool {
    wanted(slot)
        || match &slot.input {
            Input::Value(value) => value_has(value, wanted),
            Input::Formula(_) | Input::Text(_) => false,
        }
}

fn value_has(value: &Value, wanted: &dyn Fn(&Slot) -> bool) -> bool {
    match value {
        Value::Object(object) => object_has(object, wanted),
        Value::List(list) => list.iter().any(|slot| slot_has(slot, wanted)),
        Value::Array(array) => array.filled_cells().any(|(_, slot)| slot_has(slot, wanted)),
        Value::Table(table) => {
            // R239: a calculated field's formula, with rows or without.
            table.field_formulas().any(|(_, input)| {
                wanted(&Slot {
                    input: input.clone(),
                    ..Slot::empty()
                })
            }) || (0..table.row_count()).any(|row| {
                table
                    .fields()
                    .iter()
                    .any(|field| table.get(row, field.id).is_some_and(|slot| slot_has(slot, wanted)))
            })
        }
        // A Grid never travels inside a value (R111).
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Grid(_) | Value::Function(_) => false,
    }
}

fn in_slot(slot: &mut Slot, wanted: &dyn Fn(&Slot) -> bool, change: &mut SlotChange<'_>) -> Result<(), EngineError> {
    if wanted(slot) {
        return change(slot);
    }
    match &mut slot.input {
        Input::Value(value) => in_value(value, wanted, change),
        Input::Formula(_) | Input::Text(_) => Ok(()),
    }
}

/// Changes the wanted slots inside a value. A container with none is left
/// as it is, shared.
fn in_value(value: &mut Value, wanted: &dyn Fn(&Slot) -> bool, change: &mut SlotChange<'_>) -> Result<(), EngineError> {
    if !value_has(value, wanted) {
        return Ok(());
    }
    match value {
        Value::Object(object) => in_object(Shared::make_mut(object), wanted, change),
        Value::List(list) => {
            let list = Shared::make_mut(list);
            for index in 0..list.len() {
                let Some(mut slot) = list.get(index).cloned() else {
                    continue;
                };
                in_slot(&mut slot, wanted, change)?;
                list.set(index, slot)?;
            }
            Ok(())
        }
        Value::Array(array) => {
            let array = Shared::make_mut(array);
            let cells: Vec<_> = array.filled_cells().map(|(at, slot)| (at, slot.clone())).collect();
            for ((row, column), mut slot) in cells {
                in_slot(&mut slot, wanted, change)?;
                array.set(row, column, slot)?;
            }
            Ok(())
        }
        Value::Table(table) => {
            let table = Shared::make_mut(table);
            // R239: a calculated field's formula once, for all its cells.
            let formulas: Vec<_> = table
                .field_formulas()
                .map(|(field, input)| (field, input.clone()))
                .collect();
            for (field, input) in formulas {
                let mut slot = Slot { input, ..Slot::empty() };
                in_slot(&mut slot, wanted, change)?;
                let formula = Some(slot.input).filter(|input| !matches!(input, Input::Value(_)));
                table.set_field_formula(field, formula)?;
            }
            let plain = |field: &crate::table::FieldId| table.field_formula(*field).is_none();
            let fields: Vec<_> = table.fields().iter().map(|field| field.id).filter(plain).collect();
            for row in 0..table.row_count() {
                for &field in &fields {
                    let Some(mut slot) = table.get(row, field).cloned() else {
                        continue;
                    };
                    in_slot(&mut slot, wanted, change)?;
                    table.set(row, field, slot)?;
                }
            }
            Ok(())
        }
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Grid(_) | Value::Function(_) => Ok(()),
    }
}

fn in_object(
    object: &mut Object,
    wanted: &dyn Fn(&Slot) -> bool,
    change: &mut SlotChange<'_>,
) -> Result<(), EngineError> {
    let keys: Vec<String> = object.entries().map(|(key, _)| key.to_string()).collect();
    for key in keys {
        object
            .update(&key, |slot| in_slot(slot, wanted, change))
            .unwrap_or(Ok(()))?;
    }
    Ok(())
}
