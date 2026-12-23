//! R138: `copy_block`, a block duplicated under a new name.

use crate::document::{BlockId, Document, LAYOUT, LOCKED, NAME};
use crate::error::EngineError;
use crate::formula::{Formula, FormulaRef, Target};
use crate::names::check_block_name;
use crate::object::{Object, same_key};
use crate::shared::Shared;
use crate::slot::{Input, Slot, check_nested};
use crate::value::Value;

impl Document {
    /// R138: adds a copy of `from` named `name`, at `layout`, and answers its
    /// id. Every property comes along, records whole (R31). References inside
    /// the copy that name `from` point at the copy; `this` and plain cells
    /// already read the block that holds them (R137, R55). Comments stay
    /// with `from`. Results and spills are calculated, not copied.
    pub(crate) fn copy_block(&mut self, from: BlockId, name: &str, layout: Value) -> Result<BlockId, EngineError> {
        if !self.blocks.contains_key(&from) {
            return Err(EngineError::MissingBlock);
        }
        check_block_name(name)?;
        if self.namespace.owner(name).is_some() {
            return Err(EngineError::NameTaken);
        }
        let layout = Slot::new(layout);
        self.check_pointers(&layout)?;
        check_nested(&layout)?;
        // The Grid's formulas as they read now, with no line shift waiting
        // (`grid_lag.rs`): the copy starts its own shifts from nothing.
        self.settle_grid(from);
        let mut object = self.blocks[&from].object().clone();
        // The copy's id is the next one; nothing else takes an id in between.
        let to = self.add_block_holding(Object::new());
        self.relink_object(&mut object, &[(from, to)]);
        let named =
            rename(&mut object, name, layout).and_then(|()| self.namespace.claim(name, crate::names::Owner::Block(to)));
        if let Err(error) = named {
            // Nothing is journaled yet: the block goes as it came.
            self.blocks.remove(&to);
            return Err(error);
        }
        *self.block_object_mut(to)? = object;
        // R80: the copy's formulas are filed. Formulas waiting for its name
        // bind after (`operate.rs`), each a change of its own in the record,
        // the copy's own included.
        self.edited(&crate::address::Address::block(to));
        Ok(to)
    }
}

/// Gives the copy its own `_name` and `_layout`, under the spellings the
/// block already has (R27), and no lock (R221).
pub(crate) fn rename(object: &mut Object, name: &str, layout: Slot) -> Result<(), EngineError> {
    let spelled = |object: &Object, key: &str| {
        object
            .keys()
            .find(|spelling| same_key(spelling, key))
            .unwrap_or(key)
            .to_string()
    };
    let key = spelled(object, NAME);
    object.insert(&key, Slot::new(Value::text(name)))?;
    let key = spelled(object, LAYOUT);
    object.insert(&key, layout)?;
    // R221: a copy of a locked block isn't locked.
    object.remove(LOCKED);
    Ok(())
}

impl Document {
    /// Points every reference to a copied block in the formulas inside
    /// `object` at its copy: `links` pairs each block with its copy (R138,
    /// R203). A slot with none is left as it is, shared.
    pub(crate) fn relink_object(&mut self, object: &mut Object, links: &[(BlockId, BlockId)]) {
        let keys: Vec<String> = object.keys().map(String::from).collect();
        for key in keys {
            let Some(slot) = object.get(&key) else { continue };
            if let Some(slot) = self.relink_slot(slot, links) {
                let _ = object.insert(&key, slot);
            }
        }
    }

    /// The slot with its references to copied blocks pointing at the
    /// copies, or `None` when it has none.
    fn relink_slot(&mut self, slot: &Slot, links: &[(BlockId, BlockId)]) -> Option<Slot> {
        let input = match &slot.input {
            Input::Formula(formula) => Input::Formula(self.relink_formula(formula, links)?),
            Input::Value(value) => Input::Value(self.relink_value(value, links)?),
            Input::Text(_) => return None,
        };
        Some(Slot { input, ..slot.clone() })
    }

    fn relink_formula(&mut self, formula: &Formula, links: &[(BlockId, BlockId)]) -> Option<Formula> {
        let mut change = |reference: &FormulaRef| -> Result<Option<FormulaRef>, ()> {
            let Target::Block(target) = reference.target else {
                return Ok(None);
            };
            let copy = links.iter().find(|(from, _)| *from == target);
            Ok(copy.map(|&(_, to)| FormulaRef {
                target: Target::Block(to),
                ..reference.clone()
            }))
        };
        let node = formula.tree().map_references(&mut change).ok()??;
        Some(self.intern(node))
    }

    /// A value with its formulas relinked, or `None` when none changed.
    fn relink_value(&mut self, value: &Value, links: &[(BlockId, BlockId)]) -> Option<Value> {
        let mut changed = false;
        let mut value = value.clone();
        match &mut value {
            Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
            Value::Object(object) => {
                let mut copy = (**object).clone();
                let keys: Vec<String> = copy.keys().map(String::from).collect();
                for key in keys {
                    let Some(slot) = copy.get(&key) else { continue };
                    if let Some(slot) = self.relink_slot(slot, links) {
                        let _ = copy.insert(&key, slot);
                        changed = true;
                    }
                }
                *object = Shared::new(copy);
            }
            Value::List(list) => {
                let slots: Vec<Slot> = list.iter().cloned().collect();
                for (index, slot) in slots.iter().enumerate() {
                    if let Some(slot) = self.relink_slot(slot, links) {
                        let _ = Shared::make_mut(list).set(index, slot);
                        changed = true;
                    }
                }
            }
            Value::Array(array) => {
                let cells: Vec<_> = array.filled_cells().map(|(at, slot)| (at, slot.clone())).collect();
                for ((row, column), slot) in cells {
                    if let Some(slot) = self.relink_slot(&slot, links) {
                        let _ = Shared::make_mut(array).set(row, column, slot);
                        changed = true;
                    }
                }
            }
            Value::Table(table) => {
                // R239: a calculated field's formula once, for all its cells.
                let formulas: Vec<_> = table
                    .field_formulas()
                    .map(|(field, input)| (field, input.clone()))
                    .collect();
                for (field, input) in formulas {
                    if let Input::Formula(formula) = &input
                        && let Some(formula) = self.relink_formula(formula, links)
                    {
                        let _ = Shared::make_mut(table).set_field_formula(field, Some(Input::Formula(formula)));
                        changed = true;
                    }
                }
                let plain = |field: &crate::table::FieldId| table.field_formula(*field).is_none();
                let fields: Vec<_> = table.fields().iter().map(|field| field.id).filter(plain).collect();
                for row in 0..table.row_count() {
                    for &field in &fields {
                        let Some(slot) = table.get(row, field).cloned() else {
                            continue;
                        };
                        if let Some(slot) = self.relink_slot(&slot, links) {
                            let _ = Shared::make_mut(table).set(row, field, slot);
                            changed = true;
                        }
                    }
                }
            }
            Value::Grid(grid) => {
                let cells: Vec<_> = grid.cells_current().map(|(at, slot)| (at, slot.into_owned())).collect();
                for ((row, column), slot) in cells {
                    if let Some(slot) = self.relink_slot(&slot, links) {
                        let _ = Shared::make_mut(grid).set(row, column, slot);
                        changed = true;
                    }
                }
            }
        }
        changed.then_some(value)
    }
}
