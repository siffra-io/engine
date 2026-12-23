//! R242: a Table's opening row. The block's hidden property `_opening` holds
//! an Object with one entry per field, `f` and the field's id. `PREVIOUS`
//! (R241) reads it as the place above the first row; nothing else does.

use crate::address::{Address, KeyId, Root, Step};
use crate::document::{BlockId, DATA, Document};
use crate::formula::RefStep;
use crate::table::FieldId;
use crate::value::Value;

/// The property that holds the opening row (R242).
pub(crate) const OPENING: &str = "_opening";

fn entry(field: FieldId) -> String {
    format!("f{}", field.0)
}

impl Document {
    /// Gives the field's opening entry its keys, so a formula that reads it
    /// is filed there before the entry comes.
    pub(crate) fn intern_opening(&mut self, field: FieldId) {
        self.keys.intern(OPENING);
        self.keys.intern(&entry(field));
    }

    /// Where the field's opening entry stands, there or not: only the Table
    /// that is a block's `data` has an opening row.
    pub(crate) fn opening(&self, table: &Address, field: FieldId) -> Option<Address> {
        let (Root::Block(block), [Step::Key(data)]) = (table.root, &table.path[..]) else {
            return None;
        };
        if self.keys.id(DATA) != Some(*data) {
            return None;
        }
        let (row, field) = (self.keys.id(OPENING)?, self.keys.id(&entry(field))?);
        Some(Address::block(block).then(Step::Key(row)).then(Step::Key(field)))
    }

    /// The keys of each entry the block's opening row has, by field.
    pub(crate) fn openings(&self, block: BlockId) -> Vec<(FieldId, [KeyId; 2])> {
        let Some(data) = self.keys.id(DATA) else {
            return Vec::new();
        };
        let table = Address::block(block).then(Step::Key(data));
        self.field_ids(block)
            .into_iter()
            .filter_map(|field| {
                let at = self.opening(&table, field)?;
                self.reach(&at).ok()?;
                match at.path[..] {
                    [Step::Key(row), Step::Key(entry)] => Some((field, [row, entry])),
                    _ => None,
                }
            })
            .collect()
    }

    /// Gives every entry of a block's opening row its key, when `at` is that
    /// property: a look's `PREVIOUS` finds it however it got there.
    pub(crate) fn intern_opening_at(&mut self, at: &Address) {
        let Some(Step::Key(key)) = at.path.first() else { return };
        if self.keys.id(OPENING) != Some(*key) {
            return;
        }
        let row = Address {
            root: at.root,
            path: vec![at.path[0]],
        };
        let Some(Value::Object(entries)) = self.peek(&row).and_then(|slot| slot.value().cloned()) else {
            return;
        };
        for name in entries.keys() {
            self.keys.intern(name);
        }
    }

    /// The same for a rule that checks the cell at `at`: it keeps its fields
    /// by name, so which entry it reads is known only here.
    pub(crate) fn intern_openings_checked(&mut self, at: &Address) {
        let Some((Step::Field(..), table)) = at.path.split_last() else {
            return;
        };
        let mut fields = Vec::new();
        for formula in self.validation_formulas(at) {
            for reference in formula.tree().references() {
                for step in &reference.path {
                    if let RefStep::NeighbourName(name, _) = step {
                        fields.push(name.clone());
                    }
                }
            }
        }
        if fields.is_empty() {
            return;
        }
        let table = Address {
            root: at.root,
            path: table.to_vec(),
        };
        let Some(Value::Table(table)) = self.peek(&table).and_then(|slot| slot.value().cloned()) else {
            return;
        };
        for name in fields {
            if let Some(field) = table.field_id(&name) {
                self.intern_opening(field);
            }
        }
    }
}
