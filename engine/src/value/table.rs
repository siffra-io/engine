//! R20, R25, R43, R62, R64, R73: Table, rows under named fields with stable
//! field ids, kept in place behind a row order list.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::error::EngineError;
use crate::filters::RowFilter;
use crate::names::check_name;
use crate::same::same_input;
use crate::shared::Text;
use crate::slot::{Input, Slot, StyleId, ValidationId, check_nested};
use crate::value::Value;

/// A field's stable id (R20, R43). Renaming or moving the field keeps it. Ids
/// are counted per table and never reused (R11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldId(pub u32);

#[derive(Clone, Debug)]
pub struct Field {
    pub id: FieldId,
    pub name: Text,
}

/// One stored row: its cells in field order, and its style (R62) and height in
/// 4 px units (R64), which move with the row.
#[derive(Clone, Debug)]
pub(crate) struct TableRow {
    pub(crate) cells: Vec<Slot>,
    pub(crate) style: Option<StyleId>,
    pub(crate) height: Option<u32>,
}

impl TableRow {
    /// A row with neither style nor height.
    pub(crate) fn new(cells: Vec<Slot>) -> TableRow {
        TableRow {
            cells,
            style: None,
            height: None,
        }
    }

    fn holds_nested(&self) -> bool {
        self.cells.iter().any(|slot| slot.depth() > 0)
    }
}

/// Rows under named fields (R20). Field names are unique, compared without
/// case, and can't be empty (R25).
///
/// Rows stay where they were stored (R73). `order` lists the stored rows by
/// position, so inserting, deleting and sorting change only that list. A
/// deleted row's seat is reused by a later insert. Positions count from 0 and
/// are the positions references use (R43).
///
/// Column styles (R62), widths in 4 px units (R64) and validations (R146)
/// are kept by field id.
///
/// R239: so is a calculated field's formula. Each cell under it holds a
/// working copy, which only this file makes: `put_rows`, `set` and
/// `set_field_formula`. The copies are never saved (`kept`).
#[derive(Clone, Debug)]
pub struct Table {
    fields: Vec<Field>,
    rows: Vec<Option<TableRow>>,
    order: Vec<u32>,
    free: Vec<u32>,
    next_field: u32,
    depth: usize,
    field_styles: BTreeMap<FieldId, StyleId>,
    field_widths: BTreeMap<FieldId, u32>,
    field_validations: BTreeMap<FieldId, ValidationId>,
    /// R239: each calculated field's formula. One still waiting to be
    /// compiled is a text, and its cells are Empty until then.
    field_formulas: BTreeMap<FieldId, Input>,
    /// R155: the filters, in the order they were set.
    filters: Vec<RowFilter>,
}

impl Table {
    pub fn new(field_names: &[&str]) -> Result<Table, EngineError> {
        let mut table = Table {
            fields: Vec::new(),
            rows: Vec::new(),
            order: Vec::new(),
            free: Vec::new(),
            next_field: 0,
            depth: 1,
            field_styles: BTreeMap::new(),
            field_widths: BTreeMap::new(),
            field_validations: BTreeMap::new(),
            field_formulas: BTreeMap::new(),
            filters: Vec::new(),
        };
        for name in field_names {
            table.add_field(name)?;
        }
        Ok(table)
    }

    /// Finds a field by name, ignoring case (R87).
    pub fn field_id(&self, name: &str) -> Option<FieldId> {
        self.fields
            .iter()
            .find(|field| crate::case::same(&field.name, name))
            .map(|field| field.id)
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// R235: the fields that stand from one field to another now, leftmost
    /// first, whichever end was named first. `None` when either is gone.
    pub fn between(&self, a: FieldId, b: FieldId) -> Option<&[Field]> {
        let position = |id: FieldId| self.fields.iter().position(|field| field.id == id);
        let (a, b) = (position(a)?, position(b)?);
        Some(&self.fields[a.min(b)..=a.max(b)])
    }

    /// R236: the fields a list of pieces covers now, in the written order; a
    /// range piece gives its fields leftmost first. `None` when a named
    /// field is gone.
    pub fn listed(&self, pieces: &[(FieldId, FieldId)]) -> Option<Vec<FieldId>> {
        let mut fields = Vec::new();
        for (a, b) in pieces {
            fields.extend(self.between(*a, *b)?.iter().map(|field| field.id));
        }
        Some(fields)
    }

    /// R235, R236: the fields a range part of several fields covers now.
    pub fn covered(&self, part: &crate::formula::RangePart) -> Option<Vec<FieldId>> {
        match part {
            crate::formula::RangePart::Fields(a, b, _) => self.listed(&[(*a, *b)]),
            crate::formula::RangePart::List(pieces, _) => self.listed(pieces),
            _ => None,
        }
    }

    /// The cell at a row's current position (R43).
    pub fn get(&self, row: usize, field: FieldId) -> Option<&Slot> {
        let position = self.position(field)?;
        self.row(row).map(|stored| &stored.cells[position])
    }

    pub fn row_count(&self) -> usize {
        self.order.len()
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    /// A row's style (R62), by current position.
    pub fn row_style(&self, row: usize) -> Option<StyleId> {
        self.row(row)?.style
    }

    /// A row's height in 8 px steps (R219), by current position.
    pub fn row_height(&self, row: usize) -> Option<u32> {
        self.row(row)?.height
    }

    /// A field's column style (R62).
    pub fn field_style(&self, field: FieldId) -> Option<StyleId> {
        self.field_styles.get(&field).copied()
    }

    /// A field's validation (R146): every cell under the field is checked
    /// against it, unless the cell has its own.
    pub fn field_validation(&self, field: FieldId) -> Option<ValidationId> {
        self.field_validations.get(&field).copied()
    }

    /// The fields that have a validation (R146), by field id.
    pub fn field_validations(&self) -> impl Iterator<Item = (FieldId, ValidationId)> + '_ {
        self.field_validations.iter().map(|(&field, &id)| (field, id))
    }

    /// R239: a calculated field's formula, or `None` for a plain field.
    pub fn field_formula(&self, field: FieldId) -> Option<&Input> {
        self.field_formulas.get(&field)
    }

    /// The calculated fields and their formulas (R239), by field id.
    pub fn field_formulas(&self) -> impl Iterator<Item = (FieldId, &Input)> + '_ {
        self.field_formulas.iter().map(|(&field, input)| (field, input))
    }

    /// Where the calculated fields stand among the fields (R239).
    pub(crate) fn calculated_positions(&self) -> Vec<usize> {
        self.field_formulas
            .keys()
            .filter_map(|&field| self.position(field))
            .collect()
    }

    /// The cell as it is saved: in a file, a change record or a message. A
    /// calculated one is Empty, with its style and validation (R239).
    pub(crate) fn kept(&self, row: usize, field: FieldId) -> Option<Cow<'_, Slot>> {
        let slot = self.get(row, field)?;
        Some(if self.field_formulas.contains_key(&field) {
            Cow::Owned(blanked(slot))
        } else {
            Cow::Borrowed(slot)
        })
    }

    /// R155: the filters, in the order they were set.
    pub fn filters(&self) -> &[RowFilter] {
        &self.filters
    }

    /// A field's column width in 4 px units (R64).
    pub fn field_width(&self, field: FieldId) -> Option<u32> {
        self.field_widths.get(&field).copied()
    }

    fn row(&self, row: usize) -> Option<&TableRow> {
        let &stored = self.order.get(row)?;
        self.rows[stored as usize].as_ref()
    }

    /// Every row, by position.
    pub(crate) fn stored_rows(&self) -> impl Iterator<Item = &TableRow> {
        self.order
            .iter()
            .filter_map(|&stored| self.rows[stored as usize].as_ref())
    }

    fn row_mut(&mut self, row: usize) -> Result<&mut TableRow, EngineError> {
        let &stored = self.order.get(row).ok_or(EngineError::OutOfRange)?;
        self.rows[stored as usize].as_mut().ok_or(EngineError::OutOfRange)
    }

    fn live_rows(&mut self) -> impl Iterator<Item = &mut TableRow> {
        self.rows.iter_mut().flatten()
    }

    fn position(&self, id: FieldId) -> Option<usize> {
        self.fields.iter().position(|field| field.id == id)
    }

    /// R25: unique without case (`name_taken`), not empty and no space at the
    /// start or end (`invalid_name`).
    fn check_field_name(&self, name: &str, except: Option<FieldId>) -> Result<(), EngineError> {
        check_name(name)?;
        match self.field_id(name) {
            Some(id) if Some(id) != except => Err(EngineError::NameTaken),
            _ => Ok(()),
        }
    }

    fn recount_depth(&mut self) {
        let deepest = self
            .rows
            .iter()
            .flatten()
            .flat_map(|row| &row.cells)
            .map(Slot::depth)
            .max();
        self.depth = 1 + deepest.unwrap_or(0);
    }
}

/// Building a Table from its parts, for the engine's language (step 7): a
/// Table value read from a message, and one put back from a sealed record.
impl Table {
    /// The id the next field will get (R11: ids are never reused).
    pub(crate) fn next_field(&self) -> u32 {
        self.next_field
    }

    /// A Table from its fields and its rows in order: each row's cells in
    /// field order, its style and its height. Field ids must be unique and
    /// below `next_field`; names follow R25 and rows R25's length.
    pub(crate) fn from_parts(
        fields: Vec<Field>,
        next_field: u32,
        rows: Vec<(Vec<Slot>, Option<StyleId>, Option<u32>)>,
        field_styles: BTreeMap<FieldId, StyleId>,
        field_widths: BTreeMap<FieldId, u32>,
    ) -> Result<Table, EngineError> {
        let mut table = Table::new(&[])?;
        for field in fields {
            if field.id.0 >= next_field || table.position(field.id).is_some() {
                return Err(EngineError::InvalidShape);
            }
            table.check_field_name(&field.name, None)?;
            table.fields.push(field);
        }
        table.next_field = next_field;
        let known = |id: &FieldId| table.fields.iter().any(|field| field.id == *id);
        if !field_styles.keys().all(known) || !field_widths.keys().all(known) {
            return Err(EngineError::MissingField);
        }
        for (cells, style, height) in rows {
            let at = table.order.len();
            table.insert_row(at, cells)?;
            let row = table.row_mut(at)?;
            row.style = style;
            row.height = height;
        }
        table.field_styles = field_styles;
        table.field_widths = field_widths;
        Ok(table)
    }

    /// The field styles and widths, by field id.
    pub(crate) fn field_looks(&self) -> (&BTreeMap<FieldId, StyleId>, &BTreeMap<FieldId, u32>) {
        (&self.field_styles, &self.field_widths)
    }
}

/// Calculated fields (R239).
impl Table {
    /// Sets, changes or removes a field's formula. Every cell under it gets
    /// the formula, or is left Empty when it is removed, and keeps its style
    /// and validation. Answers the formula before, and when the field was
    /// plain, what each cell that wasn't Empty held, by position.
    pub(crate) fn set_field_formula(
        &mut self,
        field: FieldId,
        formula: Option<Input>,
    ) -> Result<(Option<Input>, HeldCells), EngineError> {
        let position = self.position(field).ok_or(EngineError::MissingField)?;
        let before = self.field_formulas.get(&field).cloned();
        if before.is_none() && formula.is_none() {
            return Ok((None, Vec::new()));
        }
        let input = formula.as_ref().map_or(Input::Value(Value::Empty), working_copy);
        let (mut held, mut nested) = (Vec::new(), false);
        for (row, &stored) in self.order.iter().enumerate() {
            let Some(stored) = self.rows[stored as usize].as_mut() else {
                continue;
            };
            let slot = &mut stored.cells[position];
            nested |= slot.depth() > 0;
            let old = std::mem::replace(&mut slot.input, input.clone());
            if before.is_none() && !is_empty(&old) {
                held.push((row as u32, old));
            }
        }
        match formula {
            Some(formula) => self.field_formulas.insert(field, formula),
            None => self.field_formulas.remove(&field),
        };
        if nested {
            self.recount_depth();
        }
        Ok((before, held))
    }

    /// Takes a field's formula away and puts back what its cells held
    /// before it was set.
    pub(crate) fn unset_field_formula(&mut self, field: FieldId, held: &HeldCells) -> Result<(), EngineError> {
        self.set_field_formula(field, None)?;
        for (row, input) in held {
            let row = *row as usize;
            let slot = self.get(row, field).ok_or(EngineError::OutOfRange)?;
            let slot = Slot {
                input: input.clone(),
                ..slot.clone()
            };
            self.set(row, field, slot)?;
        }
        Ok(())
    }

    /// Sets the formulas of a Table put together from its parts. Each names
    /// a field once, and every cell under one has to be Empty.
    pub(crate) fn with_field_formulas(mut self, formulas: Vec<(FieldId, Input)>) -> Result<Table, EngineError> {
        for (field, formula) in formulas {
            let (before, held) = self.set_field_formula(field, Some(formula))?;
            if before.is_some() || !held.is_empty() {
                return Err(EngineError::InvalidShape);
            }
        }
        Ok(self)
    }

    /// The Table with plain fields whose cells hold what they hold now:
    /// where a Table's formulas give way to their results.
    pub(crate) fn uncalculated(mut self) -> Table {
        self.field_formulas.clear();
        self
    }
}

/// What cells held: each row's position and its input, Empty ones left out.
pub(crate) type HeldCells = Vec<(u32, Input)>;

fn is_empty(input: &Input) -> bool {
    matches!(input, Input::Value(Value::Empty))
}

/// What a calculated cell holds: its field's formula, once it is compiled.
fn working_copy(formula: &Input) -> Input {
    match formula {
        Input::Formula(formula) => Input::Formula(formula.clone()),
        _ => Input::Value(Value::Empty),
    }
}

/// A slot's style and validation, holding nothing.
pub(crate) fn blanked(slot: &Slot) -> Slot {
    Slot {
        input: Input::Value(Value::Empty),
        style: slot.style,
        validation: slot.validation,
    }
}

/// Changes, crate-only: the outside world goes through `Document::apply` (step 8).
impl Table {
    /// Adds a field at the end. Existing rows get an Empty slot under it.
    pub(crate) fn add_field(&mut self, name: &str) -> Result<FieldId, EngineError> {
        self.check_field_name(name, None)?;
        let id = FieldId(self.next_field);
        self.next_field += 1;
        self.fields.push(Field {
            id,
            name: Text::from(name),
        });
        for row in self.live_rows() {
            row.cells.push(Slot::empty());
        }
        Ok(id)
    }

    /// R140: inserts an empty field named `name` before the field at
    /// position `at` (0 to the field count). Its id is the next unused one
    /// (R11); every row gets an Empty slot under it.
    pub(crate) fn insert_field(&mut self, at: usize, name: &str) -> Result<FieldId, EngineError> {
        if at > self.fields.len() {
            return Err(EngineError::OutOfRange);
        }
        self.check_field_name(name, None)?;
        let id = FieldId(self.next_field);
        self.next_field += 1;
        self.fields.insert(
            at,
            Field {
                id,
                name: Text::from(name),
            },
        );
        for row in self.live_rows() {
            row.cells.insert(at, Slot::empty());
        }
        Ok(id)
    }

    /// R140: removes the fields with these ids, each with its cells, column
    /// style and width. A Table keeps at least one field (`invalid_shape`).
    pub(crate) fn delete_fields(&mut self, ids: &[FieldId]) -> Result<(), EngineError> {
        let mut positions = Vec::with_capacity(ids.len());
        for &id in ids {
            let position = self.position(id).ok_or(EngineError::MissingField)?;
            if !positions.contains(&position) {
                positions.push(position);
            }
        }
        if positions.len() >= self.fields.len() {
            return Err(EngineError::InvalidShape);
        }
        // From the last, so the positions still to go stay where they are.
        positions.sort_unstable_by(|a, b| b.cmp(a));
        for position in positions {
            let id = self.fields.remove(position).id;
            self.field_styles.remove(&id);
            self.field_widths.remove(&id);
            self.field_validations.remove(&id);
            self.field_formulas.remove(&id);
            self.filters.retain(|filter| filter.field != id);
            for row in self.live_rows() {
                row.cells.remove(position);
            }
        }
        self.recount_depth();
        Ok(())
    }

    /// R140: renames a field. Its id stays, so no reference changes (R43).
    pub(crate) fn rename_field(&mut self, id: FieldId, name: &str) -> Result<(), EngineError> {
        let position = self.position(id).ok_or(EngineError::MissingField)?;
        self.check_field_name(name, Some(id))?;
        self.fields[position].name = Text::from(name);
        Ok(())
    }

    /// R140: moves a field to position `to` among the fields, with its cells;
    /// its style and width are kept by id (R62), so they come along.
    pub(crate) fn move_field(&mut self, id: FieldId, to: usize) -> Result<(), EngineError> {
        let from = self.position(id).ok_or(EngineError::MissingField)?;
        if to >= self.fields.len() {
            return Err(EngineError::OutOfRange);
        }
        let field = self.fields.remove(from);
        self.fields.insert(to, field);
        for row in self.live_rows() {
            let slot = row.cells.remove(from);
            row.cells.insert(to, slot);
        }
        Ok(())
    }

    /// Inserts a row before the row at `at` (R73): the row is stored once and
    /// only the row order list changes. A row with the wrong number of cells
    /// answers `invalid_shape` (R25).
    pub(crate) fn insert_row(&mut self, at: usize, slots: Vec<Slot>) -> Result<(), EngineError> {
        self.put_rows(at, vec![TableRow::new(slots)])
    }

    /// Inserts rows, each with its style and height, before the row at `at`
    /// (R73, R240), or none of them when one doesn't fit. The cells of a
    /// calculated field come Empty, else `calculated_field`, and get its
    /// formula (R239).
    pub(crate) fn put_rows(&mut self, at: usize, mut rows: Vec<TableRow>) -> Result<(), EngineError> {
        if rows.is_empty() {
            return Ok(());
        }
        if at > self.order.len() {
            return Err(EngineError::OutOfRange);
        }
        for row in &rows {
            if row.cells.len() != self.fields.len() {
                return Err(EngineError::InvalidShape);
            }
            row.cells.iter().try_for_each(check_nested)?;
        }
        for (&field, formula) in &self.field_formulas {
            let Some(position) = self.position(field) else { continue };
            let mut cells = rows.iter().map(|row| &row.cells[position].input);
            if !cells.all(is_empty) {
                return Err(EngineError::CalculatedField);
            }
            let input = working_copy(formula);
            for row in &mut rows {
                row.cells[position].input = input.clone();
            }
        }
        let mut seats = Vec::with_capacity(rows.len());
        for row in rows {
            self.depth = self.depth.max(1 + row.cells.iter().map(Slot::depth).max().unwrap_or(0));
            seats.push(match self.free.pop() {
                Some(seat) => {
                    self.rows[seat as usize] = Some(row);
                    seat
                }
                None => {
                    self.rows.push(Some(row));
                    (self.rows.len() - 1) as u32
                }
            });
        }
        self.order.splice(at..at, seats);
        Ok(())
    }

    /// Replaces one cell and hands back the old record (R31). A calculated
    /// cell takes a style and a validation, and keeps its formula: anything
    /// but Empty or that formula answers `calculated_field` (R239).
    pub(crate) fn set(&mut self, row: usize, field: FieldId, mut slot: Slot) -> Result<Slot, EngineError> {
        check_nested(&slot)?;
        let Some(position) = self.position(field) else {
            return Err(EngineError::MissingField);
        };
        if let Some(formula) = self.field_formulas.get(&field) {
            if !is_empty(&slot.input) && !same_input(&slot.input, formula) {
                return Err(EngineError::CalculatedField);
            }
            slot.input = working_copy(formula);
        }
        let depth = slot.depth();
        let old = std::mem::replace(&mut self.row_mut(row)?.cells[position], slot);
        if old.depth() > 0 {
            self.recount_depth();
        } else {
            self.depth = self.depth.max(1 + depth);
        }
        Ok(old)
    }

    /// Removes `count` rows from a position and hands them back, each with its
    /// records (R31), style and height, the calculated cells Empty (R239). Only the row order list changes; the
    /// rows' seats are reused later (R73).
    pub(crate) fn take_rows(&mut self, at: usize, count: usize) -> Result<Vec<TableRow>, EngineError> {
        let end = at.checked_add(count).filter(|&end| end <= self.order.len());
        let end = end.ok_or(EngineError::OutOfRange)?;
        let seats: Vec<u32> = self.order.drain(at..end).collect();
        let mut taken: Vec<TableRow> = seats
            .iter()
            .filter_map(|&seat| self.rows[seat as usize].take())
            .collect();
        self.free.extend(seats);
        if taken.iter().any(TableRow::holds_nested) {
            self.recount_depth();
        }
        for position in self.calculated_positions() {
            for row in &mut taken {
                row.cells[position].input = Input::Value(Value::Empty);
            }
        }
        Ok(taken)
    }

    /// Puts the rows in a new order (R73): `order[i]` is the current position
    /// of the row that goes to position `i`. Anything but each current
    /// position exactly once answers `invalid_shape`.
    pub(crate) fn reorder_rows(&mut self, order: &[usize]) -> Result<(), EngineError> {
        let mut seen = vec![false; self.order.len()];
        for &at in order {
            match seen.get_mut(at) {
                Some(seen) if !*seen => *seen = true,
                _ => return Err(EngineError::InvalidShape),
            }
        }
        if order.len() != self.order.len() {
            return Err(EngineError::InvalidShape);
        }
        self.order = order.iter().map(|&at| self.order[at]).collect();
        Ok(())
    }

    /// Sorts the rows by one field (R73): stable, Empty last in both
    /// directions. Only the row order list changes, so each row keeps its
    /// cells, style and height. References keep pointing at positions
    /// (R43).
    /// R150: a formula sorts by its result, `results[row]` by the row's
    /// position before the sort (Empty when it has none), and moves with
    /// its row. Answers the order, as `reorder_rows` takes it.
    pub(crate) fn sort_rows(
        &mut self,
        field: FieldId,
        descending: bool,
        results: &[Value],
    ) -> Result<Vec<usize>, EngineError> {
        let Some(position) = self.position(field) else {
            return Err(EngineError::MissingField);
        };
        let mut keyed = Vec::with_capacity(self.order.len());
        for (row, &stored) in self.order.iter().enumerate() {
            let cell = self.rows[stored as usize].as_ref().map(|row| &row.cells[position]);
            let value = match cell.and_then(Slot::value) {
                Some(value) => value,
                None => results.get(row).unwrap_or(&Value::Empty),
            };
            keyed.push((crate::sort::SortKey::of(value), row));
        }
        keyed.sort_by(|(a, _), (b, _)| crate::sort::compare(a, b, descending));
        let order: Vec<usize> = keyed.into_iter().map(|(_, row)| row).collect();
        self.reorder_rows(&order)?;
        Ok(order)
    }

    /// Sets or clears a row's style (R62) and hands back the old one.
    pub(crate) fn set_row_style(&mut self, row: usize, style: Option<StyleId>) -> Result<Option<StyleId>, EngineError> {
        Ok(std::mem::replace(&mut self.row_mut(row)?.style, style))
    }

    /// Sets or clears a row's height in 8 px steps, up to 255 (R219).
    pub(crate) fn set_row_height(&mut self, row: usize, units: Option<u32>) -> Result<Option<u32>, EngineError> {
        let units = crate::limits::line_size(units)?;
        Ok(std::mem::replace(&mut self.row_mut(row)?.height, units))
    }

    /// Sets or clears a field's column style (R62).
    pub(crate) fn set_field_style(
        &mut self,
        field: FieldId,
        style: Option<StyleId>,
    ) -> Result<Option<StyleId>, EngineError> {
        self.position(field).ok_or(EngineError::MissingField)?;
        Ok(match style {
            Some(style) => self.field_styles.insert(field, style),
            None => self.field_styles.remove(&field),
        })
    }

    /// Sets or clears a field's validation (R146).
    pub(crate) fn set_field_validation(
        &mut self,
        field: FieldId,
        validation: Option<ValidationId>,
    ) -> Result<Option<ValidationId>, EngineError> {
        self.position(field).ok_or(EngineError::MissingField)?;
        Ok(match validation {
            Some(validation) => self.field_validations.insert(field, validation),
            None => self.field_validations.remove(&field),
        })
    }

    /// R155: puts these filters in place of the ones there. Each names a
    /// field of the Table (`missing_field`) and has a value that fits its
    /// op (`invalid_shape`).
    pub(crate) fn set_filters(&mut self, filters: Vec<RowFilter>) -> Result<(), EngineError> {
        for filter in &filters {
            self.position(filter.field).ok_or(EngineError::MissingField)?;
            filter.check()?;
        }
        self.filters = filters;
        Ok(())
    }

    /// Sets or clears a field's column width in 4 px units (R64).
    pub(crate) fn set_field_width(&mut self, field: FieldId, units: Option<u32>) -> Result<Option<u32>, EngineError> {
        self.position(field).ok_or(EngineError::MissingField)?;
        Ok(match crate::limits::line_size(units)? {
            Some(units) => self.field_widths.insert(field, units),
            None => self.field_widths.remove(&field),
        })
    }
}
