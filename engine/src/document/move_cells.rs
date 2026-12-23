//! R154: `move_cells`, cut and paste as a move. The cells go
//! where they land as `copy_cells` puts them (R149), whole records with
//! their styles and validations, their comments with them, and every
//! reference to them follows (`move_refs.rs`). It is one step to undo.

use std::collections::BTreeSet;

use crate::address::{Address, Reference, Root, Step};
use crate::comments::CommentId;
use crate::copy::{Copied, DataKind, grow_table, inside_grid, written_columns};
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::formula::Node;
use crate::formulas::origin;
use crate::graph::{Dependent, Rect};
use crate::move_refs::{CellMove, CellPlace, MoveSeat};
use crate::names::{NameId, Named};
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::table::FieldId;
use crate::value::Value;

/// A first and a last line, inclusive.
type MoveSpan = (u32, u32);

impl Document {
    /// R154: moves a rectangle of cells to a top left position in another
    /// block's (or the same block's) data. What lands, and what a Table, a
    /// List or an Array makes of it, is as `copy_cells` (R149); the source
    /// cells are left blank, except where the cells land on them.
    pub(crate) fn move_cells(
        &mut self,
        from: BlockId,
        rows: (u32, u32),
        columns: (u32, u32),
        to: BlockId,
        at: (u32, u32),
    ) -> Result<(), EngineError> {
        let rows = (rows.0.min(rows.1), rows.0.max(rows.1));
        let columns = (columns.0.min(columns.1), columns.0.max(columns.1));
        // Every tree as it reads now, so each position is exact.
        self.settle_grid(from);
        self.settle_grid(to);
        let mut copied = self.copied(from, rows, columns)?;
        // R239: what a calculated cell holds can't be taken away.
        if self
            .calculated_columns(from)
            .iter()
            .any(|column| (columns.0..=columns.1).contains(column))
        {
            return Err(EngineError::CalculatedField);
        }
        let header = u32::from(self.add_header(from, to, &mut copied)?);
        let (from_kind, to_kind) = (self.body(from)?, self.body(to)?);
        // A Table makes room first, so every field the move writes has its id.
        let (target_rows, target_columns) = self.target(to, to_kind, at, &copied)?;
        let mv = CellMove {
            from,
            to,
            from_kind,
            to_kind,
            rows,
            columns,
            offset: (
                i64::from(at.0) + i64::from(header) - i64::from(rows.0),
                i64::from(at.1) - i64::from(columns.0),
            ),
            target_rows,
            target_columns,
            from_fields: self.field_ids(from),
            to_fields: self.field_ids(to),
            calculated: self.calculated_columns(to),
            from_rows: self.table_rows(from),
            openings: self.openings(from),
            data: self.keys.intern(DATA),
            named: (self.block_name(from).is_some(), self.block_name(to).is_some()),
        };
        // Every formula that reads the moved cells or the ones written over.
        let mut rewritten: Vec<(Address, Node)> = Vec::new();
        let mut readers = self.move_readers(&mv);
        readers.extend(self.rowless_fields());
        for reader in readers {
            if self.moved_or_written(&mv, &reader) {
                continue;
            }
            let Some(formula) = self.formula_to_rewrite(&reader) else {
                continue;
            };
            let own = match reader.root {
                Root::Block(id) => Some(id),
                Root::Name(_) => None,
            };
            let seat = MoveSeat::staying(own, origin(&reader));
            let mut change = |reference: &_| mv.move_reference(&self.names, reference, &seat);
            if let Some(node) = formula.tree().map_references(&mut change)? {
                rewritten.push((reader, node));
            }
        }
        // The moved formulas: what they read follows too, and the rest is
        // measured again from where they land.
        let mut landed: Vec<(usize, Node)> = Vec::new();
        for (index, (offset, slot)) in copied.cells.iter().enumerate() {
            let Input::Formula(formula) = &slot.input else { continue };
            if offset.0 < header {
                continue;
            }
            let place = (rows.0 + offset.0 - header, columns.0 + offset.1);
            let Some(new) = mv.lands(place) else { continue };
            let grid = |kind, place: CellPlace| if kind == DataKind::Grid { place } else { (0, 0) };
            let seat = MoveSeat {
                old_own: Some(from),
                new_own: Some(to),
                old: grid(from_kind, place),
                new: grid(to_kind, new),
                row: (from_kind == DataKind::Table).then_some(place.0),
            };
            let mut change = |reference: &_| mv.move_reference(&self.names, reference, &seat);
            if let Some(node) = formula.tree().map_references(&mut change)? {
                landed.push((index, node));
            }
        }
        let mut names: Vec<(NameId, Reference)> = Vec::new();
        for (&id, item) in &self.names {
            if let Named::Reference(reference) = &item.content
                && let Some(new) = mv.move_stored(&self.names, reference)
            {
                names.push((id, new));
            }
        }
        // Comments go with their cells; one on a cell written over goes.
        let mut anchors: Vec<(CommentId, Option<Reference>)> = Vec::new();
        for (&id, comment) in &self.comments {
            if let Some(new) = mv.move_stored(&self.names, &comment.anchor) {
                anchors.push((id, (!new.deleted).then_some(new)));
            }
        }
        // R154: validation rules follow too, place by place (R152).
        let (split, rechecked) = self.move_rules(&mv)?;
        // Nothing else has changed yet but a Table's room; now everything does.
        for (reader, node) in rewritten {
            let formula = self.intern(node);
            self.replace_formula(&reader, formula)?;
        }
        for (index, node) in landed {
            let formula = self.intern(node);
            copied.cells[index].1.input = Input::Formula(formula);
        }
        for (id, new) in names {
            self.tracked_named(id, |doc| {
                if let Some(item) = doc.names.get_mut(&id) {
                    item.content = Named::Reference(new);
                }
                Ok(())
            })?;
        }
        for (id, anchor) in anchors {
            self.tracked_comment(id, |doc| match anchor {
                Some(anchor) => {
                    if let Some(comment) = doc.comments.get_mut(&id) {
                        comment.anchor = anchor;
                    }
                    Ok(())
                }
                None => doc.remove_comment(id).map(|_| ()),
            })?;
        }
        self.clear_source(&mv)?;
        self.paste(to, at, &copied)?;
        self.place_rules(split)?;
        self.recheck_rules(rechecked);
        Ok(())
    }

    /// The rectangle a move writes in the target, rows then columns. Off
    /// what the target can hold answers `out_of_range`, as `copy_cells`
    /// does (R149); a Table grows to fit.
    fn target(
        &mut self,
        to: BlockId,
        kind: DataKind,
        at: (u32, u32),
        copied: &Copied,
    ) -> Result<(MoveSpan, MoveSpan), EngineError> {
        let (height, width) = (copied.height - 1, copied.width - 1);
        let whole = ((at.0, at.0 + height), (at.1, at.1 + width));
        match (kind, self.data_value(to)) {
            (DataKind::Grid, _) if inside_grid(at.0, at.1, (height, width)) => Ok(whole),
            (DataKind::Table, _) => {
                self.change_data(to, |value| match value {
                    Value::Table(table) => {
                        written_columns(table, at.1, copied.width)?;
                        grow_table(Shared::make_mut(table), at, copied)
                    }
                    _ => Err(EngineError::InvalidReference),
                })?;
                Ok(whole)
            }
            (DataKind::List, Some(Value::List(list))) if at.1 == 0 && at.0 as usize <= list.len() => {
                Ok(((at.0, at.0 + height), (0, 0)))
            }
            (DataKind::Array, Some(Value::Array(array)))
                if (at.0 as usize) < array.rows() && (at.1 as usize) < array.columns() =>
            {
                let (last_row, last_column) = (array.rows() as u32 - 1, array.columns() as u32 - 1);
                Ok(((at.0, whole.0.1.min(last_row)), (at.1, whole.1.1.min(last_column))))
            }
            _ => Err(EngineError::OutOfRange),
        }
    }

    fn data_value(&self, block: BlockId) -> Option<&Value> {
        self.block(block)
            .and_then(|block| block.get(DATA))
            .and_then(Slot::value)
    }

    /// The calculated columns of the block's data, when it is a Table.
    fn calculated_columns(&self, block: BlockId) -> Vec<u32> {
        match self.data_value(block) {
            Some(Value::Table(table)) => table.calculated_positions().into_iter().map(|at| at as u32).collect(),
            _ => Vec::new(),
        }
    }

    /// How many rows the block's Table has; 0 when its data isn't one.
    fn table_rows(&self, block: BlockId) -> u32 {
        match self.data_value(block) {
            Some(Value::Table(table)) => table.row_count() as u32,
            _ => 0,
        }
    }

    pub(crate) fn field_ids(&self, block: BlockId) -> Vec<FieldId> {
        match self.data_value(block) {
            Some(Value::Table(table)) => table.fields().iter().map(|field| field.id).collect(),
            _ => Vec::new(),
        }
    }

    /// The formulas that may read the moved cells or the ones the move
    /// writes over: from the graph when it is built, else every formula.
    fn move_readers(&mut self, mv: &CellMove) -> Vec<Address> {
        if !self.calc.built {
            return self.formula_slots();
        }
        let mut ids = Vec::new();
        let areas = [
            (mv.from, mv.from_kind, mv.rows, mv.columns),
            (mv.to, mv.to_kind, mv.target_rows, mv.target_columns),
        ];
        for (block, kind, rows, columns) in areas {
            let container = Address::block(block).then(Step::Key(mv.data));
            if kind == DataKind::Grid {
                self.calc
                    .graph
                    .dependents_in_area(&container, &Rect { rows, columns }, &mut ids);
                continue;
            }
            let fields = if block == mv.to { &mv.to_fields } else { &mv.from_fields };
            for row in rows.0..=rows.1 {
                for column in columns.0..=columns.1 {
                    let step = match kind {
                        DataKind::Table => Step::Field(fields[column as usize], row),
                        DataKind::List => Step::Item(row),
                        _ => Step::Element(row, column),
                    };
                    self.calc.graph.dependents(&container.clone().then(step), &mut ids);
                }
            }
        }
        let readers: BTreeSet<Address> = ids
            .into_iter()
            .filter_map(|id| match self.calc.graph.who(id) {
                Some(Dependent::Formula(at)) => Some(at.clone()),
                _ => None,
            })
            .collect();
        readers.into_iter().collect()
    }

    /// True for a slot the move takes or writes over (and anything inside
    /// it): it goes with its cell, or is gone.
    fn moved_or_written(&self, mv: &CellMove, at: &Address) -> bool {
        mv.slot_place(at)
            .is_some_and(|(block, place)| mv.in_source(block, place) || mv.in_target(block, place))
    }

    /// Blanks the source cells the move doesn't write over.
    fn clear_source(&mut self, mv: &CellMove) -> Result<(), EngineError> {
        let keep = |place: CellPlace| mv.in_target(mv.from, place);
        if mv.from_kind == DataKind::Grid {
            let cells: Vec<CellPlace> = self
                .grid(mv.from)?
                .range(mv.rows.0..mv.rows.1 + 1, mv.columns.0..mv.columns.1 + 1)
                .map(|(place, _)| place)
                .filter(|&place| !keep(place))
                .collect();
            for (row, column) in cells {
                let cell = Address::block(mv.from)
                    .then(Step::Key(mv.data))
                    .then(Step::Cell(row, column));
                self.tracked(&cell, |doc| doc.set_slot(&cell, Slot::empty()))?;
            }
            return Ok(());
        }
        let places: Vec<CellPlace> = (mv.rows.0..=mv.rows.1)
            .flat_map(|row| (mv.columns.0..=mv.columns.1).map(move |column| (row, column)))
            .filter(|&place| !keep(place))
            .collect();
        if places.is_empty() {
            return Ok(());
        }
        let fields = mv.from_fields.clone();
        self.change_data(mv.from, |value| {
            for &(row, column) in &places {
                match value {
                    Value::Table(table) => {
                        Shared::make_mut(table).set(row as usize, fields[column as usize], Slot::empty())?;
                    }
                    Value::List(list) => {
                        Shared::make_mut(list).set(row as usize, Slot::empty())?;
                    }
                    Value::Array(array) => {
                        Shared::make_mut(array).set(row as usize, column as usize, Slot::empty())?;
                    }
                    _ => return Err(EngineError::InvalidReference),
                }
            }
            Ok(())
        })
    }
}
