//! R104: applying a change record backwards (undo) and forwards (redo),
//! one entry at a time, each checked to fit first.

use std::collections::BTreeMap;

use crate::address::{Address, Root, Step};
use crate::document::{BlockId, Document, NAME};
use crate::error::EngineError;
use crate::field_formulas::FieldFormulaEntry;
use crate::functions::Functions;
use crate::grid::{Grid, Removed};
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::lines::{Axis, LineShift};
use crate::names::Owner;
use crate::object::same_key;
use crate::record::{Changed, Entry, Record};
use crate::same::{same_block, same_comment, same_named, same_object, same_option, same_sheet, same_slot};
use crate::slot::Slot;
use crate::table_rows::RowsEntry;
use crate::value::{Literal, Value};

/// The one side an entry starts from and the one it ends on.
fn sides<'a, T>(before: &'a Option<T>, after: &'a Option<T>, forward: bool) -> (Option<&'a T>, Option<&'a T>) {
    if forward {
        (before.as_ref(), after.as_ref())
    } else {
        (after.as_ref(), before.as_ref())
    }
}

/// The lines a shift names, as row and column ranges of the Grid.
fn lines_area(axis: Axis, at: u32, count: u32) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let end = at.saturating_add(count);
    match axis {
        Axis::Rows => (at..end, 0..GRID_COLUMNS),
        Axis::Columns => (0..GRID_ROWS, at..end),
    }
}

/// What the lines from `at` hold: cells, styles and sizes, as a delete would
/// take them out.
pub(crate) fn lines_content(grid: &Grid, axis: Axis, at: u32, count: u32) -> Removed {
    let (rows, columns) = lines_area(axis, at, count);
    let mut cells: Vec<((u32, u32), Slot)> = grid
        .range(rows, columns)
        .map(|((row, column), slot)| ((row, column), grid.current_slot(row, column, slot).into_owned()))
        .collect();
    cells.sort_by_key(|(at, _)| *at);
    let inside = |line: u32| line >= at && line - at < count;
    let styles = match axis {
        Axis::Rows => grid.row_styles().filter(|(line, _)| inside(*line)).collect(),
        Axis::Columns => grid.column_styles().filter(|(line, _)| inside(*line)).collect(),
    };
    let sizes = match axis {
        Axis::Rows => grid.row_sizes().filter(|(line, _)| inside(*line)).collect(),
        Axis::Columns => grid.column_sizes().filter(|(line, _)| inside(*line)).collect(),
    };
    let validations = match axis {
        Axis::Rows => grid.row_validations().filter(|(line, _)| inside(*line)).collect(),
        Axis::Columns => grid.column_validations().filter(|(line, _)| inside(*line)).collect(),
    };
    Removed {
        cells,
        styles,
        sizes,
        validations,
        formulas: Vec::new(),
    }
}

pub(crate) fn same_removed(a: &Removed, b: &Removed) -> bool {
    let mut cells: Vec<&((u32, u32), Slot)> = b.cells.iter().collect();
    cells.sort_by_key(|(at, _)| *at);
    a.styles == b.styles
        && a.sizes == b.sizes
        && a.validations == b.validations
        && a.cells.len() == cells.len()
        && a.cells
            .iter()
            .zip(cells)
            .all(|((x, s), (y, t))| x == y && same_slot(s, t))
}

/// Applying records.
impl Document {
    /// R104: applies a change record backwards. The document must hold what
    /// the record ends on; otherwise the answer is `record_mismatch` and
    /// nothing changes. Recalculates as after any edit.
    pub fn undo(&mut self, record: &Record, functions: &Functions) -> Result<Changed, EngineError> {
        self.replay(record, false, functions)
    }

    /// R104: applies a change record forwards again. The document must hold
    /// what the record starts from; otherwise `record_mismatch`.
    pub fn redo(&mut self, record: &Record, functions: &Functions) -> Result<Changed, EngineError> {
        self.replay(record, true, functions)
    }

    fn replay(&mut self, record: &Record, forward: bool, functions: &Functions) -> Result<Changed, EngineError> {
        self.check_record(record)?;
        // R186: an undo or redo cancels a paused run first.
        self.cancel_run();
        let context = self.calc.next_context.take();
        let spills = self.calc.spills.clone();
        let order: Vec<&Entry> = if forward {
            record.entries.iter().collect()
        } else {
            record.entries.iter().rev().collect()
        };
        // A sheet or an Object key goes back at its recorded place, which
        // out of order may not be where it was. So what the record touches is
        // kept as it is, to put back exactly if the record doesn't fit
        // (R104). Values are shared, so this copies no cells.
        let sheets = self.sheets.clone();
        let (mut blocks, mut names) = (BTreeMap::new(), BTreeMap::new());
        for entry in &record.entries {
            let root = match entry {
                Entry::Slot { at, .. }
                | Entry::Rows(RowsEntry { at, .. })
                | Entry::FieldFormula(FieldFormulaEntry { at, .. }) => Some(at.root),
                Entry::Block { id, .. } => Some(Root::Block(*id)),
                Entry::Named { id, .. } => Some(Root::Name(*id)),
                Entry::Lines { block, .. } | Entry::LineLook { block, .. } | Entry::LineValidation { block, .. } => {
                    Some(Root::Block(*block))
                }
                _ => None,
            };
            match root {
                Some(Root::Block(id)) => {
                    blocks.entry(id).or_insert_with(|| self.blocks.get(&id).cloned());
                }
                Some(Root::Name(id)) => {
                    names.entry(id).or_insert_with(|| self.names.get(&id).cloned());
                }
                None => {}
            }
        }
        for (done, entry) in order.iter().enumerate() {
            if self.play(entry, forward, true).is_err() {
                // Every entry before this one fitted, so each goes back.
                for entry in order[..done].iter().rev() {
                    let _ = self.play(entry, !forward, false);
                }
                self.sheets = sheets;
                for (id, block) in blocks {
                    match block {
                        Some(block) => self.blocks.insert(id, block),
                        None => self.blocks.remove(&id),
                    };
                }
                // What went back may have line shifts waiting.
                self.lagging = true;
                for (id, item) in names {
                    match item {
                        Some(item) => self.names.insert(id, item),
                        None => self.names.remove(&id),
                    };
                }
                self.recalc(functions);
                return Err(EngineError::RecordMismatch);
            }
        }
        self.calc.next_context = context;
        let recalculated = self.recalc(functions);
        Ok(self.changed_list(&record.entries, &recalculated, &spills))
    }

    /// Takes back what a failed transaction did so far (R100).
    pub(crate) fn roll_back(&mut self, entries: &[Entry]) {
        for entry in entries.iter().rev() {
            let _ = self.play(entry, false, false);
        }
    }

    /// Applies one entry forwards or backwards. With `check`, first makes
    /// sure the document holds the side the entry starts from (R104), and
    /// changes nothing otherwise.
    fn play(&mut self, entry: &Entry, forward: bool, check: bool) -> Result<(), EngineError> {
        let mismatch = Err(EngineError::RecordMismatch);
        match entry {
            Entry::Slot { at, key, before, after } => {
                let (from, to) = sides(before, after, forward);
                if check && !same_option(self.recorded(at).as_ref(), from, same_slot) {
                    return mismatch;
                }
                // A block's `_name` takes its name: it has to be free (R105).
                if check
                    && let (Root::Block(block), Some(name)) = (at.root, self.names_slot(at, to))
                    && !self.name_fits(&name, Owner::Block(block))
                {
                    return mismatch;
                }
                self.put(at, to, key.as_ref())
            }
            Entry::Block { id, before, after } => {
                let (from, to) = sides(before, after, forward);
                if check && !same_option(self.blocks.get(id), from, same_block) {
                    return mismatch;
                }
                if check
                    && let Some(name) = to.and_then(|block| text(block.get(NAME)))
                    && !self.name_fits(name, Owner::Block(*id))
                {
                    return mismatch;
                }
                if let Some(name) = self.block_name(*id).map(String::from) {
                    self.namespace.release(&name);
                }
                match to {
                    Some(block) => {
                        // It may hold a Grid with line shifts waiting.
                        self.lagging = true;
                        self.blocks.insert(*id, block.clone());
                        if let Some(name) = self.block_name(*id).map(String::from) {
                            self.namespace.claim(&name, Owner::Block(*id))?;
                        }
                    }
                    None => {
                        self.blocks.remove(id);
                    }
                }
                // A formula that read a removed block has nothing filed (the
                // block was gone), so a block coming back files everything
                // again on the next recalculation (R80, open question 61).
                self.invalidate();
                Ok(())
            }
            Entry::Named { id, before, after } => {
                let (from, to) = sides(before, after, forward);
                if check && !same_option(self.names.get(id), from, same_named) {
                    return mismatch;
                }
                if check && to.is_some_and(|item| !self.name_fits(&item.name, Owner::Name(*id))) {
                    return mismatch;
                }
                if let Some(old) = self.names.get(id).map(|item| item.name.clone()) {
                    self.namespace.release(&old);
                }
                match to {
                    Some(item) => {
                        self.names.insert(*id, item.clone());
                        self.namespace.claim(&item.name, Owner::Name(*id))?;
                    }
                    None => {
                        self.names.remove(id);
                    }
                }
                if from
                    .zip(to)
                    .is_some_and(|(from, to)| crate::same::same_named_content(&from.content, &to.content))
                {
                    self.name_spelling_changed(*id);
                } else {
                    // Readers are filed through the item's content.
                    self.invalidate();
                }
                Ok(())
            }
            Entry::Sheet {
                id,
                position,
                before,
                after,
            } => {
                let (from, to) = sides(before, after, forward);
                let current = self.sheets.iter().position(|sheet| sheet.id == *id);
                if check && !same_option(current.map(|at| &self.sheets[at]), from, same_sheet) {
                    return mismatch;
                }
                // Sheet names are unique too (R10).
                if check && to.is_some_and(|sheet| self.sheet_named(&sheet.name).is_some_and(|other| other != *id)) {
                    return mismatch;
                }
                match (current, to) {
                    (Some(at), Some(sheet)) => self.sheets[at] = sheet.clone(),
                    (None, Some(sheet)) => {
                        let at = (*position).min(self.sheets.len());
                        self.sheets.insert(at, sheet.clone());
                    }
                    (Some(at), None) => {
                        self.sheets.remove(at);
                    }
                    (None, None) => {}
                }
                Ok(())
            }
            Entry::Comment { id, before, after } => {
                let (from, to) = sides(before, after, forward);
                if check && !same_option(self.comments.get(id), from, same_comment) {
                    return mismatch;
                }
                match to {
                    Some(comment) => self.comments.insert(*id, comment.clone()),
                    None => self.comments.remove(id),
                };
                Ok(())
            }
            Entry::Settings { before, after } => {
                let (from, to) = if forward { (before, after) } else { (after, before) };
                if check && !same_object(&self.settings, from) {
                    return mismatch;
                }
                self.settings = to.clone();
                Ok(())
            }
            Entry::NamedStyle { id, before, after } => {
                let (from, to) = sides(before, after, forward);
                if check && self.named_styles.get(id) != from {
                    return mismatch;
                }
                // R104: a look still based on it would dangle.
                if check && to.is_none() && self.named_style_in_use(*id) {
                    return mismatch;
                }
                match to {
                    Some(style) => self.named_styles.insert(*id, style.clone()),
                    None => self.named_styles.remove(id),
                };
                Ok(())
            }
            Entry::Look { id, before, after } => {
                let (from, to) = sides(before, after, forward);
                if check && self.styles.look(*id) != from {
                    return mismatch;
                }
                if check && to.is_none() && self.style_in_use(*id) {
                    return mismatch;
                }
                match to {
                    Some(look) => self.styles.restore(*id, *look),
                    None => self.styles.withdraw(*id),
                }
                Ok(())
            }
            Entry::Validation { id, before, after } => {
                let (from, to) = sides(before, after, forward);
                let current = self.validations.get(*id);
                if check && !same_option(current, from, same_object) {
                    return mismatch;
                }
                if check && to.is_none() && self.validation_in_use(*id) {
                    return mismatch;
                }
                match (current.is_some(), to) {
                    (true, Some(object)) => {
                        self.validations.replace(*id, object.clone());
                        // The slots checked by it check again (R66).
                        self.invalidate();
                    }
                    (false, Some(object)) => self.validations.restore(*id, object.clone()),
                    (_, None) => self.validations.withdraw(*id),
                }
                Ok(())
            }
            Entry::Unresolved { name, before, after } => {
                let (from, to) = if forward { (*before, *after) } else { (*after, *before) };
                if check && self.unresolved.contains(name) != from {
                    return mismatch;
                }
                if to {
                    self.unresolved.insert(name.clone());
                } else {
                    self.unresolved.remove(name);
                }
                Ok(())
            }
            Entry::Lines {
                block,
                axis,
                shift,
                removed,
            } => self.play_lines(*block, *axis, *shift, removed, forward, check),
            Entry::LineLook {
                block,
                axis,
                line,
                size,
                before,
                after,
            } => {
                let sides = if forward { (*before, *after) } else { (*after, *before) };
                self.play_line_look(*block, *axis, *line, *size, sides, check)
            }
            Entry::LineValidation {
                block,
                axis,
                line,
                before,
                after,
            } => {
                let sides = if forward { (*before, *after) } else { (*after, *before) };
                self.play_line_validation(*block, *axis, *line, sides, check)
            }
            Entry::Rows(entry) => self.play_rows(entry, forward, check),
            Entry::FieldFormula(entry) => self.play_field_formula(entry, forward, check),
        }
    }

    /// A line shift raw: the Grid's own cells, styles and sizes, and the
    /// results with them (R82). The references it moved have entries of
    /// their own.
    fn play_lines(
        &mut self,
        block: BlockId,
        axis: Axis,
        shift: LineShift,
        removed: &Removed,
        forward: bool,
        check: bool,
    ) -> Result<(), EngineError> {
        #[cfg(test)]
        if self.eager_lines {
            return self.eager_play_lines(block, axis, shift, removed, forward, check);
        }
        let (LineShift::Insert { at, count } | LineShift::Delete { at, count }) = shift;
        let inserting = matches!(shift, LineShift::Insert { .. }) == forward;
        let effective = if inserting {
            LineShift::Insert { at, count }
        } else {
            LineShift::Delete { at, count }
        };
        let mismatch = Err(EngineError::RecordMismatch);
        let grid = match self.grid(block) {
            Ok(grid) => grid,
            Err(_) if check => return mismatch,
            Err(error) => return Err(error),
        };
        if check {
            if inserting && grid.check_shift(axis, effective).is_err() {
                return mismatch;
            }
            if !inserting {
                // What goes must be what the record says: blank lines for an
                // undone insert, the deleted lines for a redone delete.
                let expected = if forward { removed.clone() } else { Removed::default() };
                if !same_removed(&lines_content(grid, axis, at, count), &expected) {
                    return mismatch;
                }
            }
            if !forward && !removed.formulas.is_empty() {
                // Each formula kept for undo goes back over the formula the
                // change made of it, wherever the change moved it.
                let data = self.keys.id(crate::document::DATA);
                let place = data.map(|data| Address::block(block).then(Step::Key(data)));
                let Some(place) = place else { return mismatch };
                let mv = crate::graph::shift::Move {
                    grid: &place,
                    axis,
                    shift,
                };
                let holds = |&((row, column), _): &((u32, u32), crate::formula::Formula)| {
                    mv.cell(row, column).is_some_and(|(row, column)| {
                        matches!(
                            grid.get(row, column),
                            Some(Slot {
                                input: crate::slot::Input::Formula(_),
                                ..
                            })
                        )
                    })
                };
                if !removed.formulas.iter().all(holds) {
                    return mismatch;
                }
            }
        }
        // The graph moves in place (`calc_shift.rs`). Each formula's source
        // there is what the change makes of its text: the record's own
        // entries write the texts back after this one. The formulas that move
        // with their cells wait for the shift (`grid_lag.rs`).
        let mut shifting = self.begin_shift(block, axis, effective);
        let mut off_grid = Vec::new();
        let mut rewritten = Vec::new();
        let mut again = Vec::new();
        if let Some(s) = &shifting {
            // Formulas that move and may hold a reference off the grid are
            // filed again once moved (`Document::file_again`).
            let grid = self.grid(block)?;
            let now = s
                .split(axis, effective, &[], &mut |at| {
                    if crate::grid_lag::kept_for_undo(grid, at)
                        && let [_, Step::Cell(row, column)] = at.path[..]
                    {
                        off_grid.push((row, column));
                    }
                    false
                })
                .now;
            let places: Vec<usize> = now.iter().map(|(index, _)| *index).collect();
            match self.shift_formulas(
                block,
                axis,
                effective,
                Some(now.into_iter().map(|(_, at)| at).collect()),
            ) {
                Ok(formulas) => {
                    for (index, at, node) in formulas {
                        let formula = self.intern(node);
                        rewritten.push((places[index], formula));
                        again.push(at);
                    }
                }
                // Filed again from nothing on the next recalculation.
                Err(_) => shifting = None,
            }
        }
        self.invalidate();
        let data = self.keys.intern(crate::document::DATA);
        let waiting = self.waiting_shift(block, data, axis, effective);
        self.with_grid(block, |grid| {
            grid.shift(axis, effective, Some(waiting))?;
            if !forward {
                // Undone: the formulas the change moved past undoing (they
                // read deleted lines, or a reference off the grid) are as
                // they were.
                for ((row, column), formula) in &removed.formulas {
                    if let Some(slot) = grid.get(*row, *column) {
                        let slot = Slot {
                            input: crate::slot::Input::Formula(formula.clone()),
                            ..slot.clone()
                        };
                        grid.set(*row, *column, slot)?;
                    }
                }
            }
            if inserting && !forward {
                // An undone delete: what it took out goes back.
                for ((row, column), slot) in &removed.cells {
                    grid.set(*row, *column, slot.clone())?;
                }
                for &(line, style) in &removed.styles {
                    match axis {
                        Axis::Rows => grid.set_row_style(line, Some(style))?,
                        Axis::Columns => grid.set_column_style(line, Some(style))?,
                    };
                }
                for &(line, units) in &removed.sizes {
                    match axis {
                        Axis::Rows => grid.set_row_size(line, Some(units))?,
                        Axis::Columns => grid.set_column_size(line, Some(units))?,
                    };
                }
                for &(line, validation) in &removed.validations {
                    grid.set_line_validation(axis, line, Some(validation))?;
                }
            }
            Ok(())
        })?;
        self.lagging = true;
        match shifting {
            Some(shifting) => {
                // A replay doesn't write those texts: each is filed again
                // from what its slot holds now, where it is now.
                let grid = Address::block(block).then(Step::Key(data));
                self.end_shift(axis, effective, shifting, rewritten);
                let mv = crate::graph::shift::Move {
                    grid: &grid,
                    axis,
                    shift: effective,
                };
                for at in again {
                    let at = match mv.address(&at) {
                        None => Some(at),
                        Some(to) => to,
                    };
                    if let Some(at) = at {
                        self.edited(&at);
                    }
                }
                if !forward {
                    // The cells an undone delete put back are filed, and the
                    // formulas put back as they were.
                    let restored = removed.cells.iter().filter(|_| inserting).map(|(at, _)| *at);
                    let kept = removed.formulas.iter().map(|(at, _)| *at);
                    for (row, column) in restored.chain(kept).collect::<Vec<_>>() {
                        self.edited(&grid.clone().then(Step::Cell(row, column)));
                    }
                }
                self.file_again(block, axis, effective, &off_grid);
                // R152: whole lines whose rule reads across them.
                self.recheck_across(axis);
            }
            None => self.shift_calc(block, axis, effective),
        }
        Ok(())
    }
}

/// R104, R105: ids can't be taken again, but names can, so a record that
/// would put a name back checks it is free first.
impl Document {
    /// True when `owner` can hold `name`: nobody holds it, or `owner` does.
    fn name_fits(&self, name: &str, owner: Owner) -> bool {
        self.namespace.owner(name).is_none_or(|holder| holder == owner)
    }

    /// The name a slot entry would give a block, when it puts a block's
    /// `_name`.
    fn names_slot(&self, at: &Address, to: Option<&Slot>) -> Option<String> {
        let [Step::Key(key)] = at.path[..] else {
            return None;
        };
        if !self.keys.key(key).is_some_and(|key| same_key(key, NAME)) {
            return None;
        }
        text(to).map(String::from)
    }
}

/// A slot's text, if it holds text.
fn text(slot: Option<&Slot>) -> Option<&str> {
    match slot?.value()? {
        Value::Literal(Literal::Text(text)) => Some(text),
        _ => None,
    }
}
