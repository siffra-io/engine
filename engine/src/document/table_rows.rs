//! R240: changes to a Table's rows, written down as what changed: the rows
//! added or removed, a change of order, or the filters before and after.
//! Never the rest of the Table. Rows are named by position: where a row is
//! stored (R73) can differ after an undo.

use crate::address::Address;
use crate::digest::{order_digest, row_digests};
use crate::document::Document;
use crate::error::EngineError;
use crate::filters::RowFilter;
use crate::record::Entry;
use crate::same::{same_filters, same_rows};
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::table::{FieldId, Table, TableRow};
use crate::value::Value;

/// One change to a Table's rows (R240).
#[derive(Clone, Debug)]
pub(crate) struct RowsEntry {
    /// The slot that holds the Table.
    pub(crate) at: Address,
    /// The Table's fields, in order.
    pub(crate) fields: Vec<FieldId>,
    /// How many rows the Table has before the change.
    pub(crate) count: usize,
    pub(crate) change: RowsChange,
}

/// What changed (R240).
#[derive(Clone, Debug)]
pub(crate) enum RowsChange {
    /// These rows went in at a position.
    Inserted { at: usize, rows: Vec<TableRow> },
    /// These rows, from a position, went out.
    Deleted { at: usize, rows: Vec<TableRow> },
    /// `order[i]` is the position the row now at `i` had. `before` and
    /// `after` are the digests of the rows in both orders (`digest.rs`).
    Ordered { order: Vec<u32>, before: u64, after: u64 },
    /// The filters (R155).
    Filtered {
        before: Vec<RowFilter>,
        after: Vec<RowFilter>,
    },
}

impl RowsChange {
    fn rows_inserted(at: usize, rows: Vec<TableRow>) -> Option<RowsChange> {
        (!rows.is_empty()).then_some(RowsChange::Inserted { at, rows })
    }
}

impl Document {
    /// `insert_rows` (R73).
    pub(crate) fn insert_rows(&mut self, table: &Address, at: usize, rows: Vec<Vec<Slot>>) -> Result<(), EngineError> {
        self.change_rows(table, |t| {
            let rows: Vec<TableRow> = rows.into_iter().map(TableRow::new).collect();
            t.put_rows(at, rows.clone())?;
            Ok(RowsChange::rows_inserted(at, rows))
        })
    }

    /// `delete_rows` (R73).
    pub(crate) fn delete_rows(&mut self, table: &Address, at: usize, count: usize) -> Result<(), EngineError> {
        self.change_rows(table, |t| {
            let rows = t.take_rows(at, count)?;
            Ok((!rows.is_empty()).then_some(RowsChange::Deleted { at, rows }))
        })
    }

    /// `sort_rows` (R73, R150).
    pub(crate) fn sort_table(&mut self, table: &Address, field: FieldId, descending: bool) -> Result<(), EngineError> {
        let results = self.sort_results(table, field);
        self.change_order(table, |t| t.sort_rows(field, descending, &results))
    }

    /// `reorder_rows` (R73).
    pub(crate) fn reorder_table(&mut self, table: &Address, order: Vec<usize>) -> Result<(), EngineError> {
        self.change_order(table, |t| t.reorder_rows(&order).map(|()| order))
    }

    /// `set_filters` (R155).
    pub(crate) fn filter_table(&mut self, table: &Address, filters: Vec<RowFilter>) -> Result<(), EngineError> {
        self.change_rows(table, |t| {
            let before = t.filters().to_vec();
            t.set_filters(filters)?;
            let after = t.filters().to_vec();
            Ok((!same_filters(&before, &after)).then_some(RowsChange::Filtered { before, after }))
        })
    }

    /// Changes the order of a Table's rows. `change` answers where each row
    /// was. Rows that look the same afterwards changed nothing.
    fn change_order(
        &mut self,
        table: &Address,
        change: impl FnOnce(&mut Table) -> Result<Vec<usize>, EngineError>,
    ) -> Result<(), EngineError> {
        self.change_rows(table, |t| {
            let digests = row_digests(t);
            let order = change(t)?;
            let before = order_digest(digests.iter().copied());
            let after = order_digest(order.iter().map(|&at| digests[at]));
            let order = order.into_iter().map(|at| at as u32).collect();
            Ok((before != after).then_some(RowsChange::Ordered { order, before, after }))
        })
    }

    /// Changes the Table at `at` and writes down what `change` says it did,
    /// if anything.
    fn change_rows(
        &mut self,
        at: &Address,
        change: impl FnOnce(&mut Table) -> Result<Option<RowsChange>, EngineError>,
    ) -> Result<(), EngineError> {
        let (slot, mut table) = self.table_at(at)?;
        let fields = field_ids(&table);
        let count = table.row_count();
        let change = change(&mut table)?;
        let index = self.journal_len();
        self.set_slot(at, holding(slot, table))?;
        if let (Some(index), Some(change)) = (index, change) {
            let at = at.clone();
            self.journal_insert(
                index,
                Entry::Rows(RowsEntry {
                    at,
                    fields,
                    count,
                    change,
                }),
            );
        }
        Ok(())
    }

    /// The slot at `at` and a copy of the Table it holds, to change.
    pub(crate) fn table_at(&self, at: &Address) -> Result<(Slot, Table), EngineError> {
        let Some(slot) = self.peek(at) else {
            self.reach(at)?;
            return Err(EngineError::MissingProperty);
        };
        match slot.value() {
            Some(Value::Table(table)) => {
                let table = (**table).clone();
                Ok((slot, table))
            }
            _ => Err(EngineError::InvalidReference),
        }
    }

    /// Applies a change to a Table's rows forwards or backwards. With
    /// `check`, first makes sure it fits (R104, R240), and changes nothing
    /// otherwise.
    pub(crate) fn play_rows(&mut self, entry: &RowsEntry, forward: bool, check: bool) -> Result<(), EngineError> {
        let mismatch = EngineError::RecordMismatch;
        let (slot, mut table) = self.table_at(&entry.at).map_err(|_| mismatch)?;
        if check && (field_ids(&table) != entry.fields || Some(table.row_count()) != entry.rows_from(forward)) {
            return Err(mismatch);
        }
        match &entry.change {
            RowsChange::Inserted { at, rows } | RowsChange::Deleted { at, rows } => {
                if matches!(entry.change, RowsChange::Inserted { .. }) == forward {
                    table.put_rows(*at, rows.clone())
                } else {
                    match table.take_rows(*at, rows.len()) {
                        Ok(taken) if check && !same_rows(&taken, rows) => Err(mismatch),
                        taken => taken.map(|_| ()),
                    }
                }
            }
            RowsChange::Ordered { order, before, after } => {
                let from = if forward { before } else { after };
                if check && order_digest(row_digests(&table).into_iter()) != *from {
                    return Err(mismatch);
                }
                let order: Vec<usize> = order.iter().map(|&at| at as usize).collect();
                if forward {
                    table.reorder_rows(&order)
                } else {
                    table.reorder_rows(&turned_back(&order))
                }
            }
            RowsChange::Filtered { before, after } => {
                let (from, to) = if forward { (before, after) } else { (after, before) };
                if check && !same_filters(table.filters(), from) {
                    return Err(mismatch);
                }
                table.set_filters(to.clone())
            }
        }
        .map_err(|_| mismatch)?;
        self.put(&entry.at, Some(&holding(slot, table)), None)
    }
}

impl RowsEntry {
    /// How many rows the Table has on the side the change starts from, or
    /// `None` when there can be no such Table.
    fn rows_from(&self, forward: bool) -> Option<usize> {
        match &self.change {
            RowsChange::Inserted { rows, .. } if !forward => self.count.checked_add(rows.len()),
            RowsChange::Deleted { rows, .. } if !forward => self.count.checked_sub(rows.len()),
            _ => Some(self.count),
        }
    }
}

/// The order that takes back `order`. A position not named exactly once
/// leaves one that `reorder_rows` refuses.
fn turned_back(order: &[usize]) -> Vec<usize> {
    let mut back = vec![usize::MAX; order.len()];
    for (to, &from) in order.iter().enumerate() {
        if let Some(back) = back.get_mut(from) {
            *back = to;
        }
    }
    back
}

fn field_ids(table: &Table) -> Vec<FieldId> {
    table.fields().iter().map(|field| field.id).collect()
}

/// `slot` with this Table in it.
pub(crate) fn holding(slot: Slot, table: Table) -> Slot {
    Slot {
        input: Input::Value(Value::Table(Shared::new(table))),
        ..slot
    }
}
