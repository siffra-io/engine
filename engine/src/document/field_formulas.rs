//! R239: calculated fields. A Table field may hold a formula, and every
//! cell under it then has that formula. It is stored once, on the field;
//! the cells hold working copies that only `table.rs` makes.
//!
//! A formula is rewritten in many places (a line inserted, a cell moved, a
//! name bound). Each goes through `replace_formula`, which rewrites a
//! calculated field once, whichever of its cells is asked for. A Table with
//! no rows has no cell to ask for, so those places also go through
//! `rowless_fields`.

use crate::address::{Address, Root, Step};
use crate::document::Document;
use crate::error::EngineError;
use crate::formula::Formula;
use crate::functions::Functions;
use crate::names::Named;
use crate::reach::Reached;
use crate::record::Entry;
use crate::same::{same_input, same_option};
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::table::{FieldId, HeldCells, Table, blanked};
use crate::table_rows::holding;
use crate::transaction::Operation;
use crate::value::Value;

/// A calculated field's formula set, changed, rewritten or removed (R239).
/// `None` is a plain field.
#[derive(Clone, Debug)]
pub(crate) struct FieldFormulaEntry {
    /// The slot that holds the Table.
    pub(crate) at: Address,
    pub(crate) field: FieldId,
    /// How many rows the Table has.
    pub(crate) count: usize,
    pub(crate) before: Option<Input>,
    pub(crate) after: Option<Input>,
    /// What the cells held, when the field was plain before.
    pub(crate) held: HeldCells,
}

impl Document {
    /// `set_field_formula`: sets, changes or (with no text) removes a
    /// field's formula.
    pub(crate) fn set_field_formula(
        &mut self,
        table: &Address,
        field: FieldId,
        text: Option<&str>,
        functions: &Functions,
    ) -> Result<(), EngineError> {
        let (slot, mut changed) = self.table_at(table)?;
        if changed.fields().iter().all(|known| known.id != field) {
            return Err(EngineError::MissingField);
        }
        // Read as in the field's first cell: what a cell's formula means
        // never depends on its row, but for `[@Field]`, which says so.
        let first = table.clone().then(Step::Field(field, 0));
        let after = match text {
            Some(text) => Some(Input::Formula(self.compile(text, &first, functions)?)),
            None => None,
        };
        let (before, held) = changed.set_field_formula(field, after.clone())?;
        if same_option(before.as_ref(), after.as_ref(), same_input) {
            return Ok(());
        }
        let count = changed.row_count();
        self.set_slot(table, holding(slot, changed))?;
        self.journal_push(Entry::FieldFormula(FieldFormulaEntry {
            at: table.clone(),
            field,
            count,
            before,
            after,
            held,
        }));
        Ok(())
    }

    /// Refuses a change to what a calculated cell holds, before it runs: at
    /// the cell or inside it, Empty and the formula it has included.
    pub(crate) fn check_calculated(&self, operation: &Operation) -> Result<(), EngineError> {
        let at = match operation {
            Operation::SetValue { at, .. }
            | Operation::SetFormula { at, .. }
            | Operation::SetProperty { at, .. }
            | Operation::RemoveProperty { at }
            | Operation::RenameProperty { at, .. } => at,
            _ => return Ok(()),
        };
        for (index, step) in at.path.iter().enumerate() {
            if let Step::Field(field, _) = step
                && self
                    .table_in(at.root, &at.path[..index])
                    .is_some_and(|table| table.field_formula(*field).is_some())
            {
                return Err(EngineError::CalculatedField);
            }
        }
        Ok(())
    }

    /// The Table stored at a path, without copying it.
    fn table_in(&self, root: Root, path: &[Step]) -> Option<&Table> {
        let mut reached = match root {
            Root::Block(id) => Reached::Block(self.blocks.get(&id)?),
            Root::Name(id) => match &self.names.get(&id)?.content {
                Named::Value(slot) => Reached::Slot(slot),
                Named::Reference(_) => return None,
            },
        };
        for &step in path {
            reached = self.step(reached, step).ok()?;
        }
        match reached {
            Reached::Slot(slot) => match slot.value() {
                Some(Value::Table(table)) => Some(table),
                _ => None,
            },
            _ => None,
        }
    }

    /// The formula of the calculated field the address `at` is a cell of,
    /// whether or not the row is there.
    pub(crate) fn field_formula_over(&self, at: &Address) -> Option<&Input> {
        let (Step::Field(field, _), table) = at.path.split_last()? else {
            return None;
        };
        self.table_in(at.root, table)?.field_formula(*field)
    }

    /// The slot at `at` as a change record keeps it: a calculated cell's
    /// style and validation, without its working copy.
    pub(crate) fn recorded(&self, at: &Address) -> Option<Slot> {
        let slot = self.peek(at)?;
        Some(match self.field_formula_over(at) {
            Some(_) => blanked(&slot),
            None => slot,
        })
    }

    /// Rewrites the formula of the calculated field `at` is a cell of, and
    /// its cells with it. A field whose formula is that one already stays as
    /// it is: another of its cells was asked for first.
    pub(crate) fn replace_field_formula(&mut self, at: &Address, formula: Formula) -> Result<(), EngineError> {
        let Some((&Step::Field(field, _), path)) = at.path.split_last() else {
            return Err(EngineError::InvalidReference);
        };
        let table_at = Address {
            root: at.root,
            path: path.to_vec(),
        };
        let after = Input::Formula(formula);
        if self
            .field_formula_over(at)
            .is_some_and(|before| same_input(before, &after))
        {
            return Ok(());
        }
        let new = after.clone();
        let (before, count) = self.change_table_in_place(&table_at, |table| {
            let (before, _) = table.set_field_formula(field, Some(new))?;
            Ok((before, table.row_count()))
        })?;
        // A follow-on change: it goes into the change record (R101).
        self.journal_push(Entry::FieldFormula(FieldFormulaEntry {
            at: table_at.clone(),
            field,
            count,
            before,
            after: Some(after),
            held: Vec::new(),
        }));
        for row in 0..count as u32 {
            self.edited(&table_at.clone().then(Step::Field(field, row)));
        }
        Ok(())
    }

    /// Applies a change to a calculated field forwards or backwards. With
    /// `check`, first makes sure it fits (R104), and changes nothing
    /// otherwise.
    pub(crate) fn play_field_formula(
        &mut self,
        entry: &FieldFormulaEntry,
        forward: bool,
        check: bool,
    ) -> Result<(), EngineError> {
        let mismatch = EngineError::RecordMismatch;
        let (slot, mut table) = self.table_at(&entry.at).map_err(|_| mismatch)?;
        let (from, to) = if forward {
            (&entry.before, &entry.after)
        } else {
            (&entry.after, &entry.before)
        };
        let field = entry.field;
        // The rows count where the cells hold something else on one side:
        // what they held goes back by position.
        let rows_fit = (from.is_some() && to.is_some()) || table.row_count() == entry.count;
        if check && !(rows_fit && same_option(table.field_formula(field), from.as_ref(), same_input)) {
            return Err(mismatch);
        }
        match to {
            Some(_) => {
                let (_, held) = table.set_field_formula(field, to.clone()).map_err(|_| mismatch)?;
                // What the formula replaces is what the record says it did:
                // nothing, when it is a removal being undone.
                if check && from.is_none() && !same_held(&held, if forward { &entry.held } else { &[] }) {
                    return Err(mismatch);
                }
            }
            None => {
                let held = if forward { &Vec::new() } else { &entry.held };
                table.unset_field_formula(field, held).map_err(|_| mismatch)?;
            }
        }
        self.put(&entry.at, Some(&holding(slot, table)), None)
    }

    /// Every calculated field of a Table with no rows, as the address its
    /// first cell would have. `formula_to_rewrite` and `replace_formula` take
    /// it.
    pub(crate) fn rowless_fields(&mut self) -> Vec<Address> {
        let mut keys = self.keys.clone();
        let mut found = Vec::new();
        for (&id, block) in &self.blocks {
            for (key, slot) in block.object().entries() {
                rowless(slot, &mut keys, &mut found, &mut |keys| {
                    Address::block(id).then(Step::Key(keys.intern(key)))
                });
            }
        }
        for (&id, item) in &self.names {
            if let Named::Value(slot) = &item.content {
                rowless(slot, &mut keys, &mut found, &mut |_| Address::name(id));
            }
        }
        self.keys = keys;
        found
    }
}

/// Takes the formula texts of a whole Table an operation stores out of it:
/// each names the Table's own fields, which stand only once it is stored.
pub(crate) fn field_formula_texts(operation: &mut Operation) -> Vec<(Address, FieldId, String)> {
    let (at, value) = match operation {
        Operation::SetValue { at, value } => (&*at, value),
        Operation::SetProperty {
            at,
            slot: Slot {
                input: Input::Value(value),
                ..
            },
        } => (&*at, value),
        _ => return Vec::new(),
    };
    let Value::Table(table) = value else {
        return Vec::new();
    };
    let texts: Vec<_> = table
        .field_formulas()
        .filter_map(|(field, input)| match input {
            Input::Text(text) => Some((at.clone(), field, text.clone())),
            _ => None,
        })
        .collect();
    if !texts.is_empty() {
        let table = Shared::make_mut(table);
        for (_, field, _) in &texts {
            // The cells are Empty while the formula waits, and stay so.
            let _ = table.set_field_formula(*field, None);
        }
    }
    texts
}

fn same_held(a: &[(u32, Input)], b: &[(u32, Input)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|((x, s), (y, t))| x == y && same_input(s, t))
}

/// Finds the calculated fields of Tables with no rows inside one slot. Only
/// a container with containers inside is gone through, so a Grid of plain
/// cells costs nothing.
pub(crate) fn rowless(
    slot: &Slot,
    keys: &mut crate::address::Keys,
    found: &mut Vec<Address>,
    at: &mut dyn FnMut(&mut crate::address::Keys) -> Address,
) {
    let Some(value) = slot.value() else { return };
    if let Value::Table(table) = value
        && table.row_count() == 0
    {
        let fields: Vec<FieldId> = table.field_formulas().map(|(field, _)| field).collect();
        if !fields.is_empty() {
            let at = at(keys);
            found.extend(fields.into_iter().map(|field| at.clone().then(Step::Field(field, 0))));
        }
        return;
    }
    if value.depth() < 2 {
        return;
    }
    let mut inside = |slot: &Slot, step: &mut dyn FnMut(&mut crate::address::Keys) -> Step| {
        if slot.depth() > 0 {
            rowless(slot, keys, found, &mut |keys| {
                let step = step(keys);
                at(keys).then(step)
            });
        }
    };
    match value {
        Value::Object(object) => {
            for (key, slot) in object.entries() {
                inside(slot, &mut |keys| Step::Key(keys.intern(key)));
            }
        }
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                inside(slot, &mut |_| Step::Item(index as u32));
            }
        }
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                inside(slot, &mut |_| Step::Element(row as u32, column as u32));
            }
        }
        Value::Table(table) => {
            for row in 0..table.row_count() {
                for field in table.fields() {
                    if let Some(slot) = table.get(row, field.id) {
                        inside(slot, &mut |_| Step::Field(field.id, row as u32));
                    }
                }
            }
        }
        Value::Grid(grid) => {
            for ((row, column), slot) in grid.cells() {
                inside(slot, &mut |_| Step::Cell(row, column));
            }
        }
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
    }
}
