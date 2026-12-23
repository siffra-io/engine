//! R154: where references go when cells move. A reference to a
//! moved cell follows it; one to a cell the move writes over reads `#REF!`;
//! every other reference keeps pointing where it did.

use std::collections::BTreeMap;

use crate::address::{Address, KeyId, Reference, Root, Step};
use crate::copy::DataKind;
use crate::document::BlockId;
use crate::error::EngineError;
use crate::formula::{CellRef, Coord, Extent, FormulaRef, RangePart, RefStep, Target};
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::names::{NameId, NamedItem};
use crate::shift::{Leads, leads};
use crate::table::FieldId;

/// A position in a block's data: row, then column (a Table's columns are
/// its fields in order, a List is one column).
pub(crate) type CellPlace = (u32, u32);

/// One move of a rectangle of cells (R154).
pub(crate) struct CellMove {
    pub(crate) from: BlockId,
    pub(crate) to: BlockId,
    pub(crate) from_kind: DataKind,
    pub(crate) to_kind: DataKind,
    /// The source rectangle, inclusive.
    pub(crate) rows: (u32, u32),
    pub(crate) columns: (u32, u32),
    /// Added to a source place to give where it lands (a header row counted).
    pub(crate) offset: (i64, i64),
    /// The rectangle the move writes in the target, inclusive.
    pub(crate) target_rows: (u32, u32),
    pub(crate) target_columns: (u32, u32),
    /// Each Table's fields in order, when the block's data is one.
    pub(crate) from_fields: Vec<FieldId>,
    pub(crate) to_fields: Vec<FieldId>,
    /// The target's calculated columns, which the move passes over (R239):
    /// a cell that would land in one is lost.
    pub(crate) calculated: Vec<u32>,
    /// The source Table's rows, and the keys of its opening row's entries by
    /// field (R242): what a moved formula's `PREVIOUS` and `NEXT` read.
    pub(crate) from_rows: u32,
    pub(crate) openings: Vec<(FieldId, [KeyId; 2])>,
    pub(crate) data: KeyId,
    /// Whether the source and the target block have names.
    pub(crate) named: (bool, bool),
}

/// Where a formula sits before and after the move.
pub(crate) struct MoveSeat {
    pub(crate) old_own: Option<BlockId>,
    pub(crate) new_own: Option<BlockId>,
    pub(crate) old: CellPlace,
    pub(crate) new: CellPlace,
    /// The Table row a moved formula sat on, for its `[@Field]` references.
    pub(crate) row: Option<u32>,
}

impl MoveSeat {
    /// A formula that stays where it is.
    pub(crate) fn staying(own: Option<BlockId>, at: CellPlace) -> MoveSeat {
        MoveSeat {
            old_own: own,
            new_own: own,
            old: at,
            new: at,
            row: None,
        }
    }
}

/// What a move does to one position.
enum MoveFate {
    /// It moved, to this place in the target.
    Moved(CellPlace),
    /// It was moved off what the target holds, or written over.
    Lost,
    Stays,
}

fn inside(place: CellPlace, rows: (u32, u32), columns: (u32, u32)) -> bool {
    (rows.0..=rows.1).contains(&place.0) && (columns.0..=columns.1).contains(&place.1)
}

impl CellMove {
    /// A block a reference names must have a name (R41).
    fn named(&self, block: BlockId) -> Result<(), EngineError> {
        let named = if block == self.to { self.named.1 } else { self.named.0 };
        if named { Ok(()) } else { Err(EngineError::UnnamedBlock) }
    }

    fn opening(&self, field: FieldId) -> Option<[KeyId; 2]> {
        self.openings.iter().find(|(of, _)| *of == field).map(|(_, keys)| *keys)
    }

    fn kind(&self, block: BlockId) -> Option<DataKind> {
        if block == self.from {
            Some(self.from_kind)
        } else if block == self.to {
            Some(self.to_kind)
        } else {
            None
        }
    }

    fn fields(&self, block: BlockId) -> &[FieldId] {
        if block == self.to {
            &self.to_fields
        } else {
            &self.from_fields
        }
    }

    /// The block and place a stored slot sits at, when it is a position of
    /// the source's or the target's data (or inside one).
    pub(crate) fn slot_place(&self, at: &Address) -> Option<(BlockId, CellPlace)> {
        let Root::Block(block) = at.root else { return None };
        if block != self.from && block != self.to || at.path.first() != Some(&Step::Key(self.data)) {
            return None;
        }
        let place = match at.path.get(1)? {
            Step::Cell(row, column) | Step::Element(row, column) => (*row, *column),
            Step::Item(item) => (*item, 0),
            Step::Field(field, row) => (*row, self.fields(block).iter().position(|f| f == field)? as u32),
            Step::Key(_) => return None,
        };
        Some((block, place))
    }

    /// The address of a target place.
    pub(crate) fn target_address(&self, place: CellPlace) -> Address {
        let step = match self.to_kind {
            DataKind::Grid => Step::Cell(place.0, place.1),
            DataKind::Table => Step::Field(self.to_fields[place.1 as usize], place.0),
            DataKind::List => Step::Item(place.0),
            DataKind::Array => Step::Element(place.0, place.1),
        };
        Address::block(self.to).then(Step::Key(self.data)).then(step)
    }

    /// Where a source place lands, if the target keeps it.
    pub(crate) fn lands(&self, place: CellPlace) -> Option<CellPlace> {
        let row = u32::try_from(i64::from(place.0) + self.offset.0).ok()?;
        let column = u32::try_from(i64::from(place.1) + self.offset.1).ok()?;
        self.writes((row, column)).then_some((row, column))
    }

    /// Whether the move writes a place of the target.
    fn writes(&self, place: CellPlace) -> bool {
        inside(place, self.target_rows, self.target_columns) && !self.calculated.contains(&place.1)
    }

    pub(crate) fn in_source(&self, block: BlockId, place: CellPlace) -> bool {
        block == self.from && inside(place, self.rows, self.columns)
    }

    pub(crate) fn in_target(&self, block: BlockId, place: CellPlace) -> bool {
        block == self.to && self.writes(place)
    }

    fn fate(&self, block: BlockId, place: CellPlace) -> MoveFate {
        if self.in_source(block, place) {
            self.lands(place).map_or(MoveFate::Lost, MoveFate::Moved)
        } else if self.in_target(block, place) {
            MoveFate::Lost
        } else {
            MoveFate::Stays
        }
    }

    /// The place a formula's step points at in `block`'s data, read from
    /// the formula's `origin`.
    fn place_of(&self, block: BlockId, step: &RefStep, origin: CellPlace) -> Option<CellPlace> {
        match (self.kind(block)?, step) {
            (DataKind::Grid, RefStep::Cell(cell)) => Some((
                cell.row.resolve(origin.0, GRID_ROWS)?,
                cell.column.resolve(origin.1, GRID_COLUMNS)?,
            )),
            (DataKind::Table, RefStep::Field(field, row)) => {
                Some((*row, self.fields(block).iter().position(|f| f == field)? as u32))
            }
            (DataKind::List, RefStep::Item(item)) => Some((*item, 0)),
            (DataKind::Array, RefStep::Element(row, column)) => Some((*row, *column)),
            _ => None,
        }
    }

    /// The step to a target place, for a formula at `origin`. A Grid cell
    /// keeps which of its parts were fixed (`$`) when it was one already.
    fn step_to(&self, place: CellPlace, like: Option<&CellRef>, origin: CellPlace) -> RefStep {
        match self.to_kind {
            DataKind::Grid => {
                let relative = Coord::Relative(0);
                let (row, column) = like.map_or((relative, relative), |cell| (cell.row, cell.column));
                RefStep::Cell(CellRef {
                    row: row.at(place.0, origin.0),
                    column: column.at(place.1, origin.1),
                })
            }
            DataKind::Table => RefStep::Field(self.to_fields[place.1 as usize], place.0),
            DataKind::List => RefStep::Item(place.0),
            DataKind::Array => RefStep::Element(place.0, place.1),
        }
    }

    /// Which block's data a formula reference reaches, and where in its path
    /// that data's positions start.
    fn reached(
        &self,
        names: &BTreeMap<NameId, NamedItem>,
        reference: &FormulaRef,
        own: Option<BlockId>,
    ) -> Option<(BlockId, usize)> {
        let into_data = reference.path.first() == Some(&RefStep::Key(self.data));
        match &reference.target {
            Target::Own => own.map(|block| (block, 0)),
            Target::Block(id) => into_data.then_some((*id, 1)),
            Target::This => own.filter(|_| into_data).map(|block| (block, 1)),
            Target::Name(id) => self.through_name(names, *id, into_data),
            Target::Unresolved(_) => None,
        }
    }

    fn through_name(
        &self,
        names: &BTreeMap<NameId, NamedItem>,
        id: NameId,
        into_data: bool,
    ) -> Option<(BlockId, usize)> {
        [self.from, self.to]
            .into_iter()
            .find_map(|block| match leads(names, id, block, self.data)? {
                Leads::Block => into_data.then_some((block, 1)),
                Leads::Grid => Some((block, 0)),
            })
    }

    /// R154: where one formula reference goes. `None` when it doesn't
    /// change. A reference that can only point at a block it can't name
    /// answers `unnamed_block` (R41).
    pub(crate) fn move_reference(
        &self,
        names: &BTreeMap<NameId, NamedItem>,
        reference: &FormulaRef,
        seat: &MoveSeat,
    ) -> Result<Option<FormulaRef>, EngineError> {
        if reference.deleted || matches!(reference.target, Target::Unresolved(_)) {
            return Ok(None);
        }
        let leaves = seat.old_own != seat.new_own;
        let mut moved = reference.clone();
        // `[@Field]` is the formula's own row: out of its Table, that row's
        // cell, as written (R153). A neighbour is the cell it read (R241).
        if leaves
            && let Some(row) = seat.row
            && let Some(own) = seat.old_own
        {
            for step in &mut moved.path {
                if let RefStep::Here(field) = *step {
                    *step = RefStep::Field(field, row);
                }
            }
            if let Some(&RefStep::Neighbour(field, away)) = moved.path.first() {
                let to = away.from(row);
                match (u32::try_from(to), self.opening(field)) {
                    (Ok(row), _) if row < self.from_rows => moved.path = vec![RefStep::Field(field, row)],
                    (Err(_), Some(keys)) if to == -1 => {
                        self.named(own)?;
                        moved.target = Target::Block(own);
                        moved.path = keys.map(RefStep::Key).to_vec();
                    }
                    _ => moved.deleted = true,
                }
            }
        }
        if let Some((block, start)) = self.reached(names, &moved, seat.old_own) {
            if let Some(place) = moved
                .path
                .get(start)
                .and_then(|step| self.place_of(block, step, seat.old))
            {
                match self.fate(block, place) {
                    MoveFate::Moved(new) => {
                        let like = match &moved.path[start] {
                            RefStep::Cell(cell) => Some(*cell),
                            _ => None,
                        };
                        let mut path = vec![self.step_to(new, like.as_ref(), seat.new)];
                        path.extend(moved.path[start + 1..].iter().cloned());
                        return self.retarget(moved, path, seat).map(Some);
                    }
                    MoveFate::Lost => moved.deleted = true,
                    MoveFate::Stays => {}
                }
            } else if start == moved.path.len()
                && self.kind(block) == Some(DataKind::Grid)
                && let Some(RangePart::Cells { rows, columns }) = moved.range
                && let Some(((top, bottom), (left, right))) =
                    lines(rows, seat.old.0, GRID_ROWS).zip(lines(columns, seat.old.1, GRID_COLUMNS))
            {
                let corners = [(top, left), (bottom, right)];
                if corners.iter().all(|&corner| self.in_source(block, corner)) && self.to_kind == DataKind::Grid {
                    // A Grid range all inside the moved cells moves with them.
                    let lands = |place: CellPlace| self.lands(place);
                    if let (Some(first), Some(last)) = (lands(corners[0]), lands(corners[1])) {
                        moved.range = Some(RangePart::Cells {
                            rows: at_lines(rows, (first.0, last.0), seat.new.0),
                            columns: at_lines(columns, (first.1, last.1), seat.new.1),
                        });
                        return self.retarget(moved, Vec::new(), seat).map(Some);
                    }
                    moved.deleted = true;
                } else if corners.iter().all(|&corner| self.in_target(block, corner))
                    && !corners.iter().any(|&corner| self.in_source(block, corner))
                {
                    moved.deleted = true;
                }
            }
        }
        // Everything else points where it did, measured from where the
        // formula is now.
        if seat.old != seat.new {
            remeasure(&mut moved, seat.old, seat.new);
        }
        if leaves && !moved.deleted && moved.target == Target::Own {
            let own = seat.old_own.ok_or(EngineError::InvalidReference)?;
            self.named(own)?;
            moved.target = Target::Block(own);
            moved.path.insert(0, RefStep::Key(self.data));
        }
        Ok((moved != *reference).then_some(moved))
    }

    /// A reference made to point into the target's data: the formula's own
    /// data when it sits in the target block, else the target block by name.
    fn retarget(&self, mut moved: FormulaRef, path: Vec<RefStep>, seat: &MoveSeat) -> Result<FormulaRef, EngineError> {
        if seat.new_own == Some(self.to) {
            moved.target = Target::Own;
            moved.path = path;
        } else {
            self.named(self.to)?;
            moved.target = Target::Block(self.to);
            moved.path = std::iter::once(RefStep::Key(self.data)).chain(path).collect();
        }
        moved.deleted = false;
        Ok(moved)
    }

    /// R154: where a named item's reference or a comment's anchor goes.
    /// Their positions are fixed (R50). `None` when it doesn't change.
    pub(crate) fn move_stored(&self, names: &BTreeMap<NameId, NamedItem>, reference: &Reference) -> Option<Reference> {
        if reference.deleted {
            return None;
        }
        let path = &reference.target.path;
        let into_data = path.first() == Some(&Step::Key(self.data));
        let (block, start) = match reference.target.root {
            Root::Block(id) => into_data.then_some((id, 1))?,
            Root::Name(id) => {
                [self.from, self.to]
                    .into_iter()
                    .find_map(|block| match leads(names, id, block, self.data)? {
                        Leads::Block => into_data.then_some((block, 1)),
                        Leads::Grid => Some((block, 0)),
                    })?
            }
        };
        let kind = self.kind(block)?;
        let place = match (kind, path.get(start)) {
            (DataKind::Grid, Some(Step::Cell(row, column))) | (DataKind::Array, Some(Step::Element(row, column))) => {
                Some((*row, *column))
            }
            (DataKind::Table, Some(Step::Field(field, row))) => {
                Some((*row, self.fields(block).iter().position(|f| f == field)? as u32))
            }
            (DataKind::List, Some(Step::Item(item))) => Some((*item, 0)),
            _ => None,
        };
        let lost = |reference: &Reference| {
            let mut kept = reference.clone();
            kept.deleted = true;
            Some(kept)
        };
        if let Some(place) = place {
            return match self.fate(block, place) {
                MoveFate::Moved(new) => {
                    let mut target = self.target_address(new);
                    target.path.extend(path[start + 1..].iter().copied());
                    Some(Reference {
                        target,
                        range: reference.range.clone(),
                        deleted: false,
                    })
                }
                MoveFate::Lost => lost(reference),
                MoveFate::Stays => None,
            };
        }
        // A named range over a Grid's cells.
        let Some(RangePart::Cells { rows, columns }) = reference.range else {
            return None;
        };
        if start != path.len() || kind != DataKind::Grid {
            return None;
        }
        let ((top, bottom), (left, right)) = (lines(rows, 0, GRID_ROWS)?, lines(columns, 0, GRID_COLUMNS)?);
        let corners = [(top, left), (bottom, right)];
        if corners.iter().all(|&corner| self.in_source(block, corner)) && self.to_kind == DataKind::Grid {
            let (first, last) = (self.lands(corners[0])?, self.lands(corners[1])?);
            return Some(Reference {
                target: Address::block(self.to).then(Step::Key(self.data)),
                range: Some(RangePart::Cells {
                    rows: at_lines(rows, (first.0, last.0), 0),
                    columns: at_lines(columns, (first.1, last.1), 0),
                }),
                deleted: false,
            });
        }
        let over = corners.iter().all(|&corner| self.in_target(block, corner))
            && !corners.iter().any(|&corner| self.in_source(block, corner));
        if over { lost(reference) } else { None }
    }
}

/// The first and last line of an extent, from `origin`; `None` for whole
/// lines, or lines off the Grid.
fn lines(extent: Extent, origin: u32, limit: u32) -> Option<(u32, u32)> {
    match extent {
        Extent::Whole => None,
        Extent::Lines(a, b) => Some((a.resolve(origin, limit)?, b.resolve(origin, limit)?)),
    }
}

/// The same kind of extent, over `lines`, from `origin`.
fn at_lines(extent: Extent, lines: (u32, u32), origin: u32) -> Extent {
    match extent {
        Extent::Whole => Extent::Whole,
        Extent::Lines(a, b) => Extent::Lines(a.at(lines.0, origin), b.at(lines.1, origin)),
    }
}

/// Every Grid position of a reference measured again from a new origin, so
/// it points at the same cells (R55).
fn remeasure(reference: &mut FormulaRef, old: CellPlace, new: CellPlace) {
    let again = |coord: Coord, old: u32, new: u32, limit: u32| coord.resolve(old, limit).map(|at| coord.at(at, new));
    for step in &mut reference.path {
        if let RefStep::Cell(cell) = step
            && let (Some(row), Some(column)) = (
                again(cell.row, old.0, new.0, GRID_ROWS),
                again(cell.column, old.1, new.1, GRID_COLUMNS),
            )
        {
            *cell = CellRef { row, column };
        }
    }
    if let Some(RangePart::Cells { rows, columns }) = &mut reference.range {
        for (extent, old, new, limit) in [(rows, old.0, new.0, GRID_ROWS), (columns, old.1, new.1, GRID_COLUMNS)] {
            if let Extent::Lines(a, b) = *extent
                && let (Some(a), Some(b)) = (again(a, old, new, limit), again(b, old, new, limit))
            {
                *extent = Extent::Lines(a, b);
            }
        }
    }
}
