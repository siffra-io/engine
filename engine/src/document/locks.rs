//! R221, R222: locks. A lock is a guard against slips, not security:
//! it stops changes and never reading. A block is locked while its
//! `_locked` property holds TRUE, and takes values only: in its cells and
//! in the Properties its `_inputs` lists (R243), over their defaults too
//! (R244). A sheet holds its own lock. Who is asking is a setting of the
//! session (`Access`), as the time budget is.

use std::collections::BTreeMap;

use crate::address::{Address, Root, Step};
use crate::copy::{Copied, DataKind};
use crate::document::{BlockId, DATA, DEFAULTS, Document, INPUTS, LOCKED, SheetId};
use crate::error::EngineError;
use crate::field_formulas::FieldFormulaEntry;
use crate::record::{Entry, Record};
use crate::slot::{Input, Slot};
use crate::table_rows::RowsEntry;
use crate::transaction::Operation;
use crate::value::{Literal, Value};

/// R221: who is asking. Locks bind everyone but an owner who is editing
/// locked parts, and only an owner locks and unlocks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// Someone who isn't the workbook's owner.
    Other,
    /// The owner: locks bind, and can be set and lifted. What a new
    /// document starts with, since whoever holds a file owns it.
    #[default]
    Owner,
    /// The owner with "Edit locked parts" on: no lock binds.
    Editing,
}

impl Access {
    /// The byte `set_access` carries (R221).
    pub const fn byte(self) -> u8 {
        match self {
            Access::Other => 0,
            Access::Owner => 1,
            Access::Editing => 2,
        }
    }

    /// The access a `set_access` byte stands for.
    pub const fn from_byte(byte: u8) -> Option<Access> {
        match byte {
            0 => Some(Access::Other),
            1 => Some(Access::Owner),
            2 => Some(Access::Editing),
            _ => None,
        }
    }
}

fn is_formula(slot: &Slot) -> bool {
    !matches!(slot.input, Input::Value(_))
}

impl Document {
    /// R221: says who is asking from now on.
    pub fn set_access(&mut self, access: Access) {
        self.access = access;
    }

    /// Who is asking (R221).
    pub fn access(&self) -> Access {
        self.access
    }

    /// R221: whether the block's `_locked` holds TRUE.
    pub fn block_locked(&self, block: BlockId) -> bool {
        self.block(block)
            .and_then(|block| block.get(LOCKED))
            .is_some_and(|slot| matches!(slot.value(), Some(Value::Literal(Literal::Boolean(true)))))
    }

    /// Whether the block's lock binds whoever is asking.
    pub(crate) fn bound(&self, block: BlockId) -> bool {
        self.access != Access::Editing && self.block_locked(block)
    }

    fn owner(&self) -> Result<(), EngineError> {
        if self.access == Access::Other {
            return Err(EngineError::OwnerOnly);
        }
        Ok(())
    }

    fn open(&self, block: BlockId) -> Result<(), EngineError> {
        if self.bound(block) {
            return Err(EngineError::BlockLocked);
        }
        Ok(())
    }

    /// Whether `at` is a block's `_locked` or inside it.
    fn lock_key(&self, at: &Address) -> bool {
        matches!(at.root, Root::Block(_))
            && matches!(at.path.first(), Some(Step::Key(key)) if Some(*key) == self.keys.id(LOCKED))
    }

    /// Whether `at` is a block's `data` or inside it.
    fn in_data(&self, at: &Address) -> bool {
        matches!(at.path.first(), Some(Step::Key(key)) if Some(*key) == self.keys.id(DATA))
    }

    /// A change at `at` that a locked block never takes: anything but its
    /// own lock, which only the owner changes.
    fn closed(&self, at: &Address) -> Result<(), EngineError> {
        let Root::Block(block) = at.root else {
            return Ok(());
        };
        if self.lock_key(at) {
            return self.owner();
        }
        self.open(block)
    }

    /// R221: a value typed at `at`. A locked block takes it only in a cell
    /// of its `data`, or an input field (R243), that holds no formula now, or
    /// in an input field that holds its default (R244).
    fn value_cell(&self, at: &Address) -> Result<(), EngineError> {
        let Root::Block(block) = at.root else {
            return Ok(());
        };
        if self.lock_key(at) {
            return self.owner();
        }
        if !self.bound(block) {
            return Ok(());
        }
        if self.is_input(block, at) {
            return match self.peek(at) {
                Some(slot) if !is_formula(&slot) || self.is_default(block, at, &slot.input) => Ok(()),
                _ => Err(EngineError::BlockLocked),
            };
        }
        if !self.in_data(at) || at.path.len() < 2 || self.holds_settings(block) {
            return Err(EngineError::BlockLocked);
        }
        for depth in 2..=at.path.len() {
            let part = Address {
                root: at.root,
                path: at.path[..depth].to_vec(),
            };
            if self.peek(&part).is_some_and(|slot| is_formula(&slot)) {
                return Err(EngineError::BlockLocked);
            }
        }
        Ok(())
    }

    /// R243: whether `at` is a Property the block's `_inputs` lists. `data`
    /// and a hidden property count for nothing there.
    fn is_input(&self, block: BlockId, at: &Address) -> bool {
        let [Step::Key(key)] = at.path[..] else {
            return false;
        };
        let Some(name) = self.keys.key(key) else {
            return false;
        };
        if name.starts_with('_') || crate::case::same(name, DATA) {
            return false;
        }
        let inputs = self.block(block).and_then(|block| block.get(INPUTS));
        let Some(Value::List(list)) = inputs.and_then(Slot::value) else {
            return false;
        };
        (0..list.len())
            .filter_map(|at| list.get(at)?.value())
            .any(|listed| matches!(listed, Value::Literal(Literal::Text(listed)) if crate::case::same(listed, name)))
    }

    /// The formula the block's `_defaults` holds for the Property at `at`
    /// (R244).
    fn default_of(&self, block: BlockId, at: &Address) -> Option<&Input> {
        let [Step::Key(key)] = at.path[..] else {
            return None;
        };
        let defaults = self.block(block)?.get(DEFAULTS)?;
        let Some(Value::Object(defaults)) = defaults.value() else {
            return None;
        };
        let slot = defaults.get(self.keys.key(key)?)?;
        is_formula(slot).then_some(&slot.input)
    }

    /// R244: whether `input` is the formula `_defaults` holds for the
    /// Property at `at`.
    fn is_default(&self, block: BlockId, at: &Address, input: &Input) -> bool {
        self.default_of(block, at)
            .is_some_and(|default| crate::same::same_input(default, input))
    }

    /// R244: a formula set at `at`, once it is compiled. A locked block
    /// takes only an input field's default.
    pub(crate) fn formula_fits(&self, at: &Address, input: &Input) -> Result<(), EngineError> {
        match at.root {
            Root::Block(block) if !self.lock_key(at) && self.bound(block) && !self.is_default(block, at, input) => {
                Err(EngineError::BlockLocked)
            }
            _ => Ok(()),
        }
    }

    /// Whether `at` could take a formula, before the text is read: in a
    /// locked block, only an input field that has a default (R244).
    fn formula_cell(&self, at: &Address) -> Result<(), EngineError> {
        match at.root {
            Root::Block(block)
                if self.is_input(block, at) && self.peek(at).is_some() && self.default_of(block, at).is_some() =>
            {
                Ok(())
            }
            _ => self.closed(at),
        }
    }

    /// R243: whether the block's `data` is an Object. It holds settings, a
    /// Form's or a Chart's, and no cells, so a lock closes all of it.
    fn holds_settings(&self, block: BlockId) -> bool {
        let data = self.block(block).and_then(|block| block.get(DATA));
        matches!(data.and_then(Slot::value), Some(Value::Object(_)))
    }

    /// Rows of a Table or items of a List stay open in a locked block's
    /// `data`; anywhere else in it, and in an Object there (R243), they are
    /// closed.
    fn lines_open(&self, at: &Address) -> Result<(), EngineError> {
        match at.root {
            Root::Block(block) if self.bound(block) && (!self.in_data(at) || self.holds_settings(block)) => {
                Err(EngineError::BlockLocked)
            }
            _ => Ok(()),
        }
    }

    fn sheet_open(&self, sheet: SheetId) -> Result<(), EngineError> {
        let locked = self.sheets.iter().any(|s| s.id == sheet && s.locked);
        if locked && self.access != Access::Editing {
            return Err(EngineError::SheetLocked);
        }
        Ok(())
    }

    /// R221, R222: refuses an operation a lock stops, before it runs.
    pub(crate) fn check_locks(&self, operation: &Operation) -> Result<(), EngineError> {
        match operation {
            Operation::SetValue { at, .. } => self.value_cell(at),
            Operation::SetFormula { at, .. } => self.formula_cell(at),
            Operation::SetProperty { at, .. }
            | Operation::RemoveProperty { at }
            | Operation::RenameProperty { at, .. }
            | Operation::SetStyle { at, .. }
            | Operation::SetValidation { at, .. }
            | Operation::SetLineStyle { at, .. }
            | Operation::SetLineSize { at, .. }
            | Operation::SetLineValidation { at, .. } => self.closed(at),
            Operation::SortRows { table, .. }
            | Operation::ReorderRows { table, .. }
            | Operation::SetFilters { table, .. }
            | Operation::SetFieldFormula { table, .. }
            | Operation::InsertField { table, .. }
            | Operation::DeleteFields { table, .. }
            | Operation::RenameField { table, .. }
            | Operation::MoveField { table, .. } => self.closed(table),
            Operation::InsertRows { table: at, .. }
            | Operation::DeleteRows { table: at, .. }
            | Operation::InsertItems { list: at, .. }
            | Operation::DeleteItems { list: at, .. } => self.lines_open(at),
            Operation::RenameBlock { block, .. }
            | Operation::MoveBlock { block, .. }
            | Operation::RemoveBlock { block }
            | Operation::InsertLines { block, .. }
            | Operation::DeleteLines { block, .. } => self.open(*block),
            // A move re-points formulas at both ends.
            Operation::MoveCells { from, to, .. } => self.open(*from).and_then(|()| self.open(*to)),
            Operation::SetSheetLocked { .. } => self.owner(),
            Operation::RenameSheet { sheet, .. }
            | Operation::RemoveSheet { sheet }
            | Operation::SetSheetHidden { sheet, .. }
            | Operation::SetSheetColor { sheet, .. }
            | Operation::MoveSheet { sheet, .. } => self.sheet_open(*sheet),
            // `copy_cells` and `fill` land values only (`values_only`);
            // copies of a block aren't locked (`copy_block.rs`).
            Operation::CopyCells { .. }
            | Operation::Fill { .. }
            | Operation::CopyBlock { .. }
            | Operation::CopyBlocks { .. }
            | Operation::AddBlock
            | Operation::AddName { .. }
            | Operation::ChangeName { .. }
            | Operation::RenameName { .. }
            | Operation::RemoveName { .. }
            | Operation::AddSheet { .. }
            | Operation::AddComment { .. }
            | Operation::AddMessage { .. }
            | Operation::RemoveComment { .. }
            | Operation::SetComment { .. }
            | Operation::SetSettings { .. }
            | Operation::AddNamedStyle { .. }
            | Operation::SetNamedStyle { .. }
            | Operation::RemoveNamedStyle { .. }
            | Operation::AddStyle { .. }
            | Operation::AddValidation { .. } => Ok(()),
        }
    }

    /// R221: undo and redo put a record back as it is; only one that
    /// changes a lock needs the owner.
    pub(crate) fn check_record(&self, record: &Record) -> Result<(), EngineError> {
        if self.access != Access::Other {
            return Ok(());
        }
        let locks = record.entries.iter().any(|entry| match entry {
            Entry::Slot { at, .. }
            | Entry::Rows(RowsEntry { at, .. })
            | Entry::FieldFormula(FieldFormulaEntry { at, .. }) => self.lock_key(at),
            Entry::Sheet {
                before: Some(before),
                after: Some(after),
                ..
            } => before.locked != after.locked,
            _ => false,
        });
        if locks {
            return Err(EngineError::OwnerOnly);
        }
        Ok(())
    }

    /// R221: what a paste or a fill writes into a locked block: the values
    /// alone, each cell keeping its own look and validation. Refused whole
    /// when a cell it brings or a cell it writes holds a formula, or when a
    /// Table would gain a field. A calculated cell is passed over, whatever
    /// lands on it (R239).
    pub(crate) fn values_only(&self, to: BlockId, at: (u32, u32), copied: &Copied) -> Result<Copied, EngineError> {
        let kind = self.body(to)?;
        let data = self.block(to).and_then(|block| block.get(DATA)).and_then(Slot::value);
        if let Some(Value::Table(table)) = data
            && (at.1 as usize).saturating_add(copied.width as usize) > table.fields().len()
        {
            return Err(EngineError::BlockLocked);
        }
        let there = |row: u32, column: u32| -> Option<&Slot> {
            match (kind, data?) {
                (DataKind::Grid, Value::Grid(grid)) => grid.get(row, column),
                (DataKind::Table, Value::Table(table)) => {
                    let field = table.fields().get(column as usize)?;
                    table.get(row as usize, field.id)
                }
                (DataKind::List, Value::List(list)) if column == 0 => list.get(row as usize),
                (DataKind::Array, Value::Array(array)) => array.get(row as usize, column as usize),
                _ => None,
            }
        };
        let calculated = match data {
            Some(Value::Table(table)) => table.calculated_positions(),
            _ => Vec::new(),
        };
        let brought: BTreeMap<(u32, u32), &Slot> = copied.cells.iter().map(|(offset, slot)| (*offset, slot)).collect();
        let mut cells = Vec::new();
        for row in 0..copied.height {
            for column in 0..copied.width {
                if calculated.contains(&(at.1.saturating_add(column) as usize)) {
                    continue;
                }
                let source = brought.get(&(row, column));
                if source.is_some_and(|slot| is_formula(slot)) {
                    return Err(EngineError::BlockLocked);
                }
                let target = there(at.0.saturating_add(row), at.1.saturating_add(column));
                if target.is_some_and(is_formula) {
                    return Err(EngineError::BlockLocked);
                }
                let slot = Slot {
                    input: source.map_or(Input::Value(Value::Empty), |slot| slot.input.clone()),
                    style: target.and_then(|slot| slot.style),
                    validation: target.and_then(|slot| slot.validation),
                };
                if !slot.is_blank() {
                    cells.push(((row, column), slot));
                }
            }
        }
        Ok(Copied {
            cells,
            height: copied.height,
            width: copied.width,
            names: copied.names.clone(),
        })
    }
}
