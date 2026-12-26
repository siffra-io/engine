//! An argument read by position. A range is read where its slots
//! are, with nothing copied: one position at a time, or one row or column in
//! order with an early stop. Lookup functions find a position with
//! `Positional::search` (lookup.rs) and read what corresponds to it here.

use std::cell::RefCell;
use std::ops::ControlFlow;

use crate::address::{Address, Step};
use crate::array::Array;
use crate::document::Document;
use crate::error::EngineError;
use crate::eval::Call;
use crate::formula::RangePart;
use crate::grid::Grid;
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::lookup_index::{Index, IndexKey, OwnIndex};
use crate::ops;
use crate::read::{Here, Place};
use crate::read_ranges::range_fits;
use crate::slot::{Input, Slot};
use crate::table::{FieldId, Table};
use crate::value::Value;

/// One row or one column of a `Positional`, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// A row.
    Row(usize),
    /// A column.
    Column(usize),
}

/// An argument's positions: a range read where it is, or a List, an Array
/// or one value. A List is one column; one value is one position.
pub struct Positional<'c> {
    source: Held<'c>,
    rows: usize,
    columns: usize,
    /// Where a search asks for an index of a column it scanned (R171).
    wants: Option<&'c RefCell<Vec<IndexKey>>>,
    reads: Option<&'c crate::reference_reads::Reads>,
    /// The index this call made for its own later keys.
    pub(crate) own: OwnIndex,
}

enum Held<'c> {
    Point {
        doc: &'c Document,
        at: Address,
    },
    /// Stored slots, read where they are: the container's address, the
    /// container, and the range's first row and column in it.
    Stored {
        doc: &'c Document,
        container: Address,
        stored: Stored<'c>,
        first: (u32, u32),
    },
    /// A value the argument evaluated to.
    Value(Value),
}

#[derive(Clone, Copy)]
enum Stored<'c> {
    Grid(&'c Grid),
    List(&'c List),
    Array(&'c Array),
    Table(&'c Table, FieldId),
}

impl<'a> Call<'_, 'a> {
    /// The argument read by position. A reference to a Grid range,
    /// a List's items, an Array's rows or block, or a Table field's rows is
    /// read in place; anything else is its value: a List, an Array, or one
    /// value as one position. `Err` holds the value the function gives
    /// instead: the argument's own error, or `#VALUE!` for a whole Object,
    /// Table or Grid (R162).
    ///
    /// Give the parameter `Takes::Reference` so the range isn't read as one
    /// value before the function runs; a parameter that takes a value gets
    /// that value back here.
    pub fn positions(&mut self, index: usize) -> Result<Result<Positional<'a>, Value>, EngineError> {
        if self.takes(index) != crate::functions::Takes::Inspect
            && let Some(place) = self.reference(index)?
        {
            let eval = self.eval;
            let mut place = place;
            if let Place::Untyped(address, steps, range) = place {
                place = eval.doc.retype(address, &steps, range);
            }
            if let Place::Range(container, part, area) = place {
                return Ok(match stored(eval.doc, container, &part, area) {
                    Some(Ok(mut positions)) => {
                        positions.wants = eval.wants;
                        positions.reads = eval.reads;
                        Ok(positions)
                    }
                    Some(Err(kind)) => Err(Value::error_at(kind, eval.ctx.at)),
                    // A Grid range with a spill in it reads as one value.
                    None => self.value_positions(index)?,
                });
            }
            if let Place::Slot(at) = place {
                let container = match eval.doc.walk(&at) {
                    Ok(Here::Value(Value::List(_) | Value::Array(_))) => true,
                    Ok(Here::Value(Value::Object(_) | Value::Table(_) | Value::Grid(_))) => {
                        return self.value_positions(index);
                    }
                    _ => false,
                };
                if container {
                    if let Ok(view) = crate::reference_view::ReferenceView::of(eval.doc, Place::Slot(at.clone()))
                        && let Place::Range(container, part, area) = view.whole()
                        && let Some(Ok(mut positions)) = stored(eval.doc, container, &part, area)
                    {
                        positions.wants = eval.wants;
                        positions.reads = eval.reads;
                        return Ok(Ok(positions));
                    }
                } else {
                    return Ok(Ok(Positional {
                        source: Held::Point { doc: eval.doc, at },
                        rows: 1,
                        columns: 1,
                        wants: None,
                        reads: eval.reads,
                        own: OwnIndex::default(),
                    }));
                }
            }
        }
        self.value_positions(index)
    }

    fn value_positions(&mut self, index: usize) -> Result<Result<Positional<'a>, Value>, EngineError> {
        let value = self.value(index)?;
        Ok(match value {
            Value::Error(_) => Err(value),
            Value::Object(_) | Value::Table(_) | Value::Grid(_) => Err(self
                .fail(ErrorKind::Value, "expected_iterable_or_scalar")
                .argument(index as u32 + 1)
                .received(&value)
                .into()),
            value => {
                let (rows, columns) = ops::items(&value);
                Ok(Positional {
                    source: Held::Value(value),
                    rows,
                    columns,
                    wants: None,
                    reads: None,
                    own: OwnIndex::default(),
                })
            }
        })
    }
}

/// A range's stored slots, or the error it reads as (R57). None for a Grid
/// range a spill meets: its spilled values aren't stored slots.
fn stored<'c>(
    doc: &'c Document,
    container: Address,
    part: &RangePart,
    area: crate::graph::Rect,
) -> Option<Result<Positional<'c>, ErrorKind>> {
    let here = match doc.walk(&container) {
        Ok(Here::Value(value)) => value,
        Err(EngineError::Cycle) => return Some(Err(ErrorKind::Cycle)),
        _ => return Some(Err(ErrorKind::Ref)),
    };
    if !range_fits(here, part, area) {
        return Some(Err(ErrorKind::Ref));
    }
    let span = |(a, b): (u32, u32)| (b - a + 1) as usize;
    let (stored, first, rows, columns) = match (part, here) {
        (RangePart::Cells { .. }, Value::Grid(grid)) => {
            if doc.calc.spills_meeting(&container, &area).next().is_some() {
                return None;
            }
            let first = (area.rows.0, area.columns.0);
            (Stored::Grid(grid), first, span(area.rows), span(area.columns))
        }
        (RangePart::Items(a, b), Value::List(list)) => (Stored::List(list), (*a, 0), span((*a, *b)), 1),
        (RangePart::Items(..), Value::Array(array)) => {
            let columns = array.columns();
            (Stored::Array(array), (area.rows.0, 0), span(area.rows), columns)
        }
        (RangePart::Elements(..), Value::Array(array)) => (
            Stored::Array(array),
            (area.rows.0, area.columns.0),
            span(area.rows),
            span(area.columns),
        ),
        (RangePart::Rows(field, rows), Value::Table(table)) => {
            let (a, b) = rows.unwrap_or((0, table.row_count() as u32));
            let count = if rows.is_some() { span((a, b)) } else { b as usize };
            (Stored::Table(table, *field), (a, 0), count, 1)
        }
        // R235, R236: several fields aren't one stored run; read as one
        // value.
        (RangePart::Fields(..) | RangePart::List(..), Value::Table(_)) => return None,
        _ => return Some(Err(ErrorKind::Ref)),
    };
    Some(Ok(Positional {
        source: Held::Stored {
            doc,
            container,
            stored,
            first,
        },
        rows,
        columns,
        wants: None,
        reads: None,
        own: OwnIndex::default(),
    }))
}

impl<'c> Positional<'c> {
    /// The column an index covers, read in place: None when it is gone or a
    /// spill meets it.
    pub(crate) fn column_of(doc: &'c Document, key: &IndexKey) -> Option<Positional<'c>> {
        let Ok(Here::Value(here)) = doc.walk(&key.container) else {
            return None;
        };
        let stored = match (here, key.table) {
            (Value::Grid(grid), false) => {
                let area = crate::graph::Rect {
                    rows: (key.top, key.top + key.rows - 1),
                    columns: (key.column, key.column),
                };
                if doc.calc.spills_meeting(&key.container, &area).next().is_some() {
                    return None;
                }
                Stored::Grid(grid)
            }
            (Value::Table(table), true) => Stored::Table(table, FieldId(key.column)),
            _ => return None,
        };
        let first = (key.top, if key.table { 0 } else { key.column });
        Some(Positional {
            source: Held::Stored {
                doc,
                container: key.container.clone(),
                stored,
                first,
            },
            rows: key.rows as usize,
            columns: 1,
            wants: None,
            reads: None,
            own: OwnIndex::default(),
        })
    }

    /// R171: the index of a column read in place, if this run has one; or
    /// None, after asking the run for one.
    pub(crate) fn index(&self, track: Track) -> Option<&'c Index> {
        let Track::Column(column) = track else {
            return None;
        };
        self.index_of(column, false)
    }

    /// The index of every position of each value in a column read in place
    /// (conditional aggregates), if this run has one; or None, after asking
    /// the run for one.
    pub(crate) fn every(&self, column: usize) -> Option<&'c Index> {
        self.index_of(column, true)
    }

    fn index_of(&self, column: usize, every: bool) -> Option<&'c Index> {
        let Held::Stored {
            doc,
            container,
            stored,
            first,
        } = &self.source
        else {
            return None;
        };
        let (table, column) = match stored {
            Stored::Grid(_) => (false, first.1 + column as u32),
            Stored::Table(_, field) => (true, field.0),
            _ => return None,
        };
        let key = IndexKey {
            container: container.clone(),
            table,
            column,
            top: first.0,
            rows: self.rows as u32,
            every,
        };
        if !key.worth_it() {
            return None;
        }
        let doc: &'c Document = doc;
        match doc.calc.indexes.get(&key) {
            Some(index) => Some(index),
            None => {
                if let Some(wants) = self.wants {
                    wants.borrow_mut().push(key);
                }
                None
            }
        }
    }
}

impl Positional<'_> {
    /// How many rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// How many columns.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// How many positions a line holds.
    pub fn len(&self, line: Track) -> usize {
        match line {
            Track::Row(_) => self.columns,
            Track::Column(_) => self.rows,
        }
    }

    /// Whether it has no positions.
    pub fn is_empty(&self) -> bool {
        self.rows == 0 || self.columns == 0
    }

    /// Whether the positions are stored slots read where they are, not a
    /// value the argument evaluated to.
    pub(crate) fn in_place(&self) -> bool {
        matches!(self.source, Held::Stored { .. })
    }

    /// Whether the positions are a List's items: a List value, or a range of
    /// a List's items.
    pub fn is_list(&self) -> bool {
        matches!(
            self.source,
            Held::Value(Value::List(_))
                | Held::Stored {
                    stored: Stored::List(_),
                    ..
                }
        )
    }

    /// The value at a position, as it is: Empty where nothing is stored, an
    /// error or a whole nested value unchanged. Past the end answers
    /// `out_of_range`.
    pub fn get(&self, row: usize, column: usize) -> Result<Value, EngineError> {
        if row >= self.rows || column >= self.columns {
            return Err(EngineError::OutOfRange);
        }
        if let Some(reads) = self.reads
            && let Some(at) = self.source_address(row, column)
        {
            reads.borrow_mut().add(crate::graph::Filing::point(at.clone()));
            let doc = match &self.source {
                Held::Point { doc, .. } | Held::Stored { doc, .. } => Some(*doc),
                _ => None,
            };
            if doc.is_some_and(|doc| crate::reference_reads::pending(doc, &Place::Slot(at))) {
                if let Some(reads) = self.reads {
                    reads.borrow_mut().blocked = true;
                }
                return Ok(Value::error(ErrorKind::Calc));
            }
        }
        match &self.source {
            Held::Point { doc, at } => doc.read_value(at, crate::read::Context::of(at)),
            Held::Value(value) => Ok(ops::item(value, row, column)),
            Held::Stored {
                doc,
                container,
                stored,
                first,
            } => {
                let (row, column) = (first.0 + row as u32, first.1 + column as u32);
                match slot_at(*stored, row, column) {
                    Some((slot, step)) => read(doc, container, slot, step),
                    None => Ok(Value::Empty),
                }
            }
        }
    }

    /// Whether reading a position is written down for this formula: it is
    /// rerun when a position it read changes, so it reads no more than it
    /// needs.
    pub(crate) fn notes_reads(&self) -> bool {
        self.reads.is_some()
    }

    /// The source slot before reading its value. None for computed values;
    /// empty stored positions still have an address. No value dependency.
    pub(crate) fn source_address(&self, row: usize, column: usize) -> Option<Address> {
        if row >= self.rows || column >= self.columns {
            return None;
        }
        if let Held::Point { at, .. } = &self.source {
            return Some(at.clone());
        }
        let Held::Stored {
            container,
            stored,
            first,
            ..
        } = &self.source
        else {
            return None;
        };
        let (row, column) = (first.0 + row as u32, first.1 + column as u32);
        let step = match stored {
            Stored::Grid(_) => Step::Cell(row, column),
            Stored::List(_) => Step::Item(row),
            Stored::Array(_) => Step::Element(row, column),
            Stored::Table(_, field) => Step::Field(*field, row),
        };
        Some(container.clone().then(step))
    }

    /// Visits the positions of one line that hold something, in order or in
    /// reverse, until `visit` breaks: the position along the line and its
    /// value. Positional holding nothing may be left out; each one left out
    /// is Empty. Answers whether `visit` broke.
    pub fn scan(
        &self,
        line: Track,
        reverse: bool,
        visit: &mut dyn FnMut(usize, &Value) -> ControlFlow<()>,
    ) -> Result<bool, EngineError> {
        let (row, column) = match line {
            Track::Row(row) => (row, 0),
            Track::Column(column) => (0, column),
        };
        if row >= self.rows.max(1) || column >= self.columns.max(1) {
            return Err(EngineError::OutOfRange);
        }
        if let (
            Held::Stored {
                doc,
                container,
                stored: Stored::Grid(grid),
                first,
            },
            Track::Column(column),
        ) = (&self.source, line)
        {
            if let Some(reads) = self.reads
                && self.rows > 0
            {
                let area = crate::graph::Rect {
                    rows: (first.0, first.0 + self.rows as u32 - 1),
                    columns: (first.1 + column as u32, first.1 + column as u32),
                };
                reads.borrow_mut().add(crate::graph::Filing::range(
                    container.clone(),
                    crate::graph::Lane::Cell,
                    area,
                ));
                if crate::reference_reads::pending(
                    doc,
                    &Place::Range(
                        container.clone(),
                        RangePart::Cells {
                            rows: crate::formula::Extent::Whole,
                            columns: crate::formula::Extent::Whole,
                        },
                        area,
                    ),
                ) {
                    reads.borrow_mut().blocked = true;
                    return Ok(visit(0, &Value::error(ErrorKind::Calc)).is_break());
                }
            }
            return scan_grid_column(doc, container, grid, *first, column, self.rows, reverse, visit);
        }
        let length = self.len(line);
        for at in 0..length {
            let at = if reverse { length - 1 - at } else { at };
            let value = match line {
                Track::Row(row) => self.get(row, at)?,
                Track::Column(column) => self.get(at, column)?,
            };
            if !value.is_empty() && visit(at, &value).is_break() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// One row as a value: an Array of one row, its values as they are.
    pub fn row(&self, row: usize) -> Result<Value, EngineError> {
        if row >= self.rows {
            return Err(EngineError::OutOfRange);
        }
        let mut array = Array::new(1, self.columns)?;
        for column in 0..self.columns {
            put(&mut array, 0, column, self.get(row, column)?)?;
        }
        Ok(array.into())
    }

    /// One column as a value: a List's items stay a List; any other column
    /// is an Array of one column.
    pub fn column(&self, column: usize) -> Result<Value, EngineError> {
        if column >= self.columns {
            return Err(EngineError::OutOfRange);
        }
        if self.is_list() {
            let mut items = Vec::with_capacity(self.rows);
            for row in 0..self.rows {
                items.push(Slot::new(self.get(row, 0)?));
            }
            return Ok(List::from_slots(items)?.into());
        }
        let mut array = Array::new(self.rows, 1)?;
        for row in 0..self.rows {
            put(&mut array, row, 0, self.get(row, column)?)?;
        }
        Ok(array.into())
    }
}

fn put(array: &mut Array, row: usize, column: usize, value: Value) -> Result<(), EngineError> {
    if !value.is_empty() {
        array.set(row, column, Slot::new(value))?;
    }
    Ok(())
}

/// The stored slot at a container position, and the step that reaches it.
fn slot_at(stored: Stored<'_>, row: u32, column: u32) -> Option<(&Slot, Step)> {
    match stored {
        Stored::Grid(grid) => grid.get(row, column).map(|slot| (slot, Step::Cell(row, column))),
        Stored::List(list) => list.get(row as usize).map(|slot| (slot, Step::Item(row))),
        Stored::Array(array) => array
            .get(row as usize, column as usize)
            .map(|slot| (slot, Step::Element(row, column))),
        Stored::Table(table, field) => table
            .get(row as usize, field)
            .map(|slot| (slot, Step::Field(field, row))),
    }
}

/// A stored slot's value: a literal as it is, anything else read with its
/// formula's result (R45).
fn read(doc: &Document, container: &Address, slot: &Slot, step: Step) -> Result<Value, EngineError> {
    match &slot.input {
        Input::Value(value @ (Value::Empty | Value::Literal(_) | Value::Error(_))) => Ok(value.clone()),
        _ => doc.slot_value(slot, &container.clone().then(step)),
    }
}

/// A Grid column read slice by slice, where its cells are.
#[allow(clippy::too_many_arguments)]
fn scan_grid_column(
    doc: &Document,
    container: &Address,
    grid: &Grid,
    first: (u32, u32),
    column: usize,
    rows: usize,
    reverse: bool,
    visit: &mut dyn FnMut(usize, &Value) -> ControlFlow<()>,
) -> Result<bool, EngineError> {
    if rows == 0 {
        return Ok(false);
    }
    let column = first.1 + column as u32;
    let (top, bottom) = (first.0, first.0 + rows as u32 - 1);
    let mut one = |start: u32, offset: u32, slot: &Slot| -> Result<bool, EngineError> {
        let row = start + offset;
        let value = match &slot.input {
            Input::Value(value @ (Value::Empty | Value::Literal(_) | Value::Error(_))) => {
                if value.is_empty() {
                    return Ok(false);
                }
                return Ok(visit((row - top) as usize, value).is_break());
            }
            _ => doc.slot_value(slot, &container.clone().then(Step::Cell(row, column)))?,
        };
        Ok(!value.is_empty() && visit((row - top) as usize, &value).is_break())
    };
    if reverse {
        for (start, from, to, slice) in grid.column_slices(column, top, bottom).rev() {
            for (offset, slot) in slice.range(from, to).rev() {
                if one(start, offset, slot)? {
                    return Ok(true);
                }
            }
        }
    } else {
        for (start, from, to, slice) in grid.column_slices(column, top, bottom) {
            for (offset, slot) in slice.range(from, to) {
                if one(start, offset, slot)? {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}
