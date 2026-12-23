//! R45, R57, R82, R84: reading slots for evaluation. A formula slot reads as
//! its result, kept in memory (R33, R82), and a blank Grid cell under a spill
//! reads as the spilled value (R84). A reference is placed first: the address
//! it points at, or the range it covers.

use crate::address::{Address, Root, Step};
use crate::document::{BlockId, DATA, Document, RETURN};
use crate::error::EngineError;
use crate::formula::{Away, Bracket, Extent, FormulaRef, RangePart, RefStep, Target};
use crate::graph::Rect;
use crate::kinds::ErrorKind;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::names::Named;
use crate::object::Object;
use crate::reach::Reached;
use crate::slot::Slot;
use crate::table::FieldId;
use crate::value::{Literal, Value};

/// What a walk stands on.
#[derive(Clone, Copy)]
pub(crate) enum Here<'a> {
    Object(&'a Object),
    Value(&'a Value),
    /// Nothing there: a blank cell, or a formula not calculated yet.
    Blank,
}

/// Where a reference points (R40, R55).
#[derive(Clone, Debug)]
pub(crate) enum Place {
    /// One slot, or a whole value.
    Slot(Address),
    /// A range of the value at the address: its part and the positions.
    Range(Address, RangePart, Rect),
    /// Steps typed only once the value is known (after an unresolved name
    /// bound): the address so far, the steps left and the range.
    Untyped(Address, Vec<RefStep>, Option<RangePart>),
    /// A Grid cell's whole spill, `B3#`.
    Spilled(Address),
    /// Points at nothing: the error it reads as (R57, R50, R55).
    Gone(ErrorKind),
    /// `PREVIOUS` or `NEXT` with no cell there (R241): it reads as Empty, or
    /// `#REF!` when its field is gone. `at` is where a cell would stand, so
    /// what comes there is heard.
    Vacant { at: Option<Address>, gone: bool },
}

/// Where a formula is evaluated: its slot, where its relative parts are
/// measured from, and the block a plain `B3` is in (R55).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Context<'a> {
    pub(crate) at: &'a Address,
    pub(crate) origin: (u32, u32),
    pub(crate) own: Option<crate::document::BlockId>,
}

impl<'a> Context<'a> {
    pub(crate) fn of(at: &'a Address) -> Context<'a> {
        Context {
            at,
            origin: crate::formulas::origin(at),
            own: match at.root {
                Root::Block(id) => Some(id),
                Root::Name(_) => None,
            },
        }
    }
}

/// The value an engine error reads as inside a formula: a loop of named items
/// is `#CYCLE!` (R50), and anything that isn't there `#REF!` (R57). An
/// `unspecified` or `not_built` answer stays the slot's answer.
pub(crate) fn miss(error: EngineError, at: &Address) -> Result<Value, EngineError> {
    match error {
        EngineError::Unspecified(_) | EngineError::NotBuilt(_) => Err(error),
        EngineError::Cycle => Ok(Value::error_at(ErrorKind::Cycle, at)),
        _ => Ok(Value::error_at(ErrorKind::Ref, at)),
    }
}

/// The positions of a range (R55). Relative grid parts are measured from
/// `origin`; `None` when one falls off the Grid.
pub(crate) fn rect(part: &RangePart, origin: (u32, u32)) -> Option<Rect> {
    let extent = |extent: Extent, origin: u32, limit: u32| match extent {
        Extent::Whole => Some((0, limit - 1)),
        // A copied mixed range (`$A$2:C3` pasted above row 2) can cross its
        // ends; the range is the lines between them, as in Excel (R55).
        Extent::Lines(a, b) => {
            let (a, b) = (a.resolve(origin, limit)?, b.resolve(origin, limit)?);
            Some((a.min(b), a.max(b)))
        }
    };
    let bracket = |bracket: Bracket| match bracket {
        Bracket::One(n) => (n, n),
        Bracket::Span(a, b) => (a, b),
    };
    Some(match *part {
        RangePart::Cells { rows, columns } => Rect {
            rows: extent(rows, origin.0, GRID_ROWS)?,
            columns: extent(columns, origin.1, GRID_COLUMNS)?,
        },
        RangePart::Items(a, b) => Rect {
            rows: (a, b),
            columns: (0, u32::MAX),
        },
        RangePart::Elements(rows, columns) => Rect {
            rows: bracket(rows),
            columns: bracket(columns),
        },
        RangePart::Rows(field, rows) => Rect {
            rows: rows.unwrap_or((0, u32::MAX)),
            columns: (field.0, field.0),
        },
        // R235: which fields stand between the ends is the Table's to say,
        // and changes as fields move, so the area is every field.
        RangePart::Fields(_, _, rows) | RangePart::List(_, rows) => Rect {
            rows: rows.unwrap_or((0, u32::MAX)),
            columns: (0, u32::MAX),
        },
        // A spill's area is known only once it is placed.
        RangePart::Spill => return None,
    })
}

/// Where a range part of the value at `address` leads: its positions, or the
/// spill of a Grid cell (`B3#`). `#REF!` when it falls off the Grid, or
/// when `#` follows anything but a Grid cell.
pub(crate) fn located(address: Address, part: RangePart, origin: (u32, u32)) -> Place {
    if part == RangePart::Spill {
        return match address.path.last() {
            Some(Step::Cell(..)) => Place::Spilled(address),
            _ => Place::Gone(ErrorKind::Ref),
        };
    }
    match rect(&part, origin) {
        Some(area) => Place::Range(address, part, area),
        None => Place::Gone(ErrorKind::Ref),
    }
}

impl Document {
    /// Where a named item's reference leads, followed through other named
    /// references (R50): the address, and the range part if it is a range.
    /// A loop answers `cycle`, a deleted reference `deleted_reference`.
    pub(crate) fn base(&self, root: Root) -> Result<(Address, Option<RangePart>), EngineError> {
        let mut root = root;
        let mut paths: Vec<&[Step]> = Vec::new();
        let mut range = None;
        loop {
            match root {
                Root::Block(id) => {
                    if !self.blocks.contains_key(&id) {
                        return Err(EngineError::MissingBlock);
                    }
                    break;
                }
                Root::Name(id) => match &self.names.get(&id).ok_or(EngineError::MissingBlock)?.content {
                    Named::Value(_) => break,
                    Named::Reference(reference) => {
                        if reference.deleted {
                            return Err(EngineError::DeletedReference);
                        }
                        if paths.len() >= self.names.len() {
                            return Err(EngineError::Cycle);
                        }
                        // A range leads nowhere further: steps after it don't fit.
                        if range.is_some() || (reference.range.is_some() && !paths.is_empty()) {
                            return Err(EngineError::InvalidReference);
                        }
                        range = reference.range.clone();
                        paths.push(&reference.target.path);
                        root = reference.target.root;
                    }
                },
            }
        }
        let mut address = Address { root, path: Vec::new() };
        for path in paths.into_iter().rev() {
            address.path.extend_from_slice(path);
        }
        Ok((address, range))
    }

    /// Where a formula reference points, for a formula evaluated in `ctx`.
    pub(crate) fn place(&self, reference: &FormulaRef, ctx: Context<'_>) -> Place {
        if reference.deleted {
            return Place::Gone(ErrorKind::Ref);
        }
        let (mut address, base_range) = match &reference.target {
            Target::Block(id) if self.blocks.contains_key(id) => (Address::block(*id), None),
            Target::Block(_) => return Place::Gone(ErrorKind::Ref),
            Target::Name(id) => match self.base(Root::Name(*id)) {
                Ok(base) => base,
                Err(EngineError::Cycle) => return Place::Gone(ErrorKind::Cycle),
                Err(_) => return Place::Gone(ErrorKind::Ref),
            },
            Target::Own => match (ctx.own, self.keys.id(DATA)) {
                (Some(own), Some(data)) if self.blocks.contains_key(&own) => {
                    (Address::block(own).then(Step::Key(data)), None)
                }
                _ => return Place::Gone(ErrorKind::Ref),
            },
            // R137: the block that holds the formula, whichever it is now.
            Target::This => match ctx.own {
                Some(own) if self.blocks.contains_key(&own) => (Address::block(own), None),
                _ => return Place::Gone(ErrorKind::Ref),
            },
            Target::Unresolved(_) => return Place::Gone(ErrorKind::Name),
        };
        // R156: a bare block reads the property its `_return` names.
        if let Some(block) = bare_block(reference, &address, base_range.as_ref())
            && let Some(key) = self.returned(block)
        {
            address.path.push(Step::Key(key));
        }
        if let Some(part) = base_range {
            if !reference.path.is_empty() || reference.range.is_some() {
                return Place::Gone(ErrorKind::Ref);
            }
            return located(address, part, (0, 0));
        }
        for (index, step) in reference.path.iter().enumerate() {
            address.path.push(match *step {
                RefStep::Key(id) => Step::Key(id),
                RefStep::Item(item) => Step::Item(item),
                RefStep::Element(row, column) => Step::Element(row, column),
                RefStep::Field(field, row) => Step::Field(field, row),
                RefStep::Cell(cell) => {
                    let row = cell.row.resolve(ctx.origin.0, GRID_ROWS);
                    let column = cell.column.resolve(ctx.origin.1, GRID_COLUMNS);
                    match (row, column) {
                        (Some(row), Some(column)) => Step::Cell(row, column),
                        _ => return Place::Gone(ErrorKind::Ref),
                    }
                }
                RefStep::Position(_) | RefStep::FieldName(_) => {
                    return Place::Untyped(address, reference.path[index..].to_vec(), reference.range.clone());
                }
                // R153: the cell on the row of the Table cell read from, in
                // this Table only.
                RefStep::Here(field) => match same_row(&address, ctx.at) {
                    Some(row) => Step::Field(field, row),
                    None => return Place::Gone(ErrorKind::Ref),
                },
                RefStep::HereName(ref name) => {
                    let field = match self.walk(&address) {
                        Ok(Here::Value(Value::Table(table))) => table.field_id(name),
                        _ => None,
                    };
                    match (field, same_row(&address, ctx.at)) {
                        (Some(field), Some(row)) => Step::Field(field, row),
                        _ => return Place::Gone(ErrorKind::Ref),
                    }
                }
                RefStep::Neighbour(field, away) => return self.neighbour(address, field, away, ctx.at),
                RefStep::NeighbourName(ref name, away) => {
                    let field = match self.walk(&address) {
                        Ok(Here::Value(Value::Table(table))) => table.field_id(name),
                        _ => None,
                    };
                    return match field {
                        Some(field) => self.neighbour(address, field, away, ctx.at),
                        None => Place::Gone(ErrorKind::Ref),
                    };
                }
            });
        }
        match &reference.range {
            None => Place::Slot(address),
            Some(part) => located(address, part.clone(), ctx.origin),
        }
    }

    /// R241: the cell `away` from the row of `at`, in the field `field` of
    /// the Table at `table`. The place above the first row is the field's
    /// opening entry (R242). A field no longer there reads `#REF!`, as
    /// `[@Field]` does. The address of each answer depends on the formula's
    /// own place alone, so a reader leaves the graph from where it was filed.
    fn neighbour(&self, table: Address, field: FieldId, away: Away, at: &Address) -> Place {
        let Some(row) = same_row(&table, at) else {
            return Place::Gone(ErrorKind::Ref);
        };
        let to = away.from(row);
        let cell = match u32::try_from(to) {
            Ok(row) => Some(table.clone().then(Step::Field(field, row))),
            Err(_) if to == -1 => self.opening(&table, field),
            Err(_) => None,
        };
        let held = match self.reach(&table) {
            Ok(Reached::Slot(slot)) => match slot.value() {
                Some(Value::Table(held)) => held.fields().iter().any(|held| held.id == field),
                _ => false,
            },
            _ => false,
        };
        match cell {
            Some(cell) if held && self.reach(&cell).is_ok() => Place::Slot(cell),
            at => Place::Vacant { at, gone: !held },
        }
    }

    /// Types the steps left after an unresolved name bound, by the value they
    /// step into: `[n]` on a List is an item, `[r][c]` on an Array an
    /// element, `[Field][r]` on a Table a cell. Anything else is `#REF!`.
    pub(crate) fn retype(&self, mut address: Address, steps: &[RefStep], range: Option<RangePart>) -> Place {
        let mut at = 0;
        while at < steps.len() {
            let next = steps.get(at + 1);
            let here = match self.walk(&address) {
                Ok(Here::Value(value)) => value,
                _ => return Place::Gone(ErrorKind::Ref),
            };
            let (step, used) = match (&steps[at], here, next) {
                (RefStep::Key(id), Value::Object(_), _) => (Step::Key(*id), 1),
                (RefStep::Position(Bracket::One(n)), Value::List(_), _) => (Step::Item(*n), 1),
                (RefStep::Position(Bracket::One(r)), Value::Array(_), Some(RefStep::Position(Bracket::One(c)))) => {
                    (Step::Element(*r, *c), 2)
                }
                // R143: on a Table the first bracket is a field, so a stored
                // `[2023]` names the field `2023`.
                (RefStep::Position(Bracket::One(n)), Value::Table(table), Some(RefStep::Position(Bracket::One(r)))) => {
                    match table.field_id(&(u64::from(*n) + 1).to_string()) {
                        Some(field) => (Step::Field(field, *r), 2),
                        None => return Place::Gone(ErrorKind::Ref),
                    }
                }
                (RefStep::FieldName(name), Value::Table(table), Some(RefStep::Position(Bracket::One(r)))) => {
                    match table.field_id(name) {
                        Some(field) => (Step::Field(field, *r), 2),
                        None => return Place::Gone(ErrorKind::Ref),
                    }
                }
                _ => return Place::Gone(ErrorKind::Ref),
            };
            address.path.push(step);
            at += used;
        }
        match range {
            None => Place::Slot(address),
            Some(part) => located(address, part, (0, 0)),
        }
    }
}

/// True when a slot holds a formula or a value that isn't Empty (R85).
pub(crate) fn holds(slot: &Slot) -> bool {
    slot.compiled().is_some() || slot.value().is_some_and(|value| !value.is_empty())
}

/// The size of a range: a List's item count, or rows and columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RangeSize {
    Items(u32),
    Rect(u32, u32),
}

/// R153: the row of `at` when it is a cell of the Table at `table`.
fn same_row(table: &Address, at: &Address) -> Option<u32> {
    match at.path.split_last() {
        Some((Step::Field(_, row), rest)) if at.root == table.root && rest == &table.path[..] => Some(*row),
        _ => None,
    }
}

/// R156: the block a reference names bare, with nothing after it: a block's
/// name, `this`, or a Name that points at a whole block.
pub(crate) fn bare_block<T>(reference: &FormulaRef, address: &Address, base_range: Option<&T>) -> Option<BlockId> {
    let bare =
        reference.path.is_empty() && reference.range.is_none() && base_range.is_none() && address.path.is_empty();
    match address.root {
        Root::Block(block) if bare => Some(block),
        _ => None,
    }
}

impl Document {
    /// R156: the block a formula reference reads bare, wherever it is: a
    /// block's name, `this` (any block), or a Name that ends at a whole
    /// block. `own` is the block of the formula, for `this`.
    pub(crate) fn bare_reference(&self, reference: &FormulaRef, own: Option<BlockId>) -> Option<BlockId> {
        if !reference.path.is_empty() || reference.range.is_some() || reference.deleted {
            return None;
        }
        match &reference.target {
            Target::Block(id) if self.blocks.contains_key(id) => Some(*id),
            Target::This => own.filter(|own| self.blocks.contains_key(own)),
            Target::Name(id) => match self.base(Root::Name(*id)) {
                Ok((address, None)) if address.path.is_empty() => match address.root {
                    Root::Block(block) => Some(block),
                    Root::Name(_) => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    /// R156: true when `block`'s `_return` is the text `name`.
    pub(crate) fn names_return(&self, block: BlockId, name: &str) -> bool {
        let Some(found) = self.blocks.get(&block) else {
            return false;
        };
        matches!(
            found.get(RETURN).and_then(Slot::value),
            Some(Value::Literal(Literal::Text(text))) if crate::case::same(text, name)
        )
    }

    /// R156: the key a bare reference to `block` reads, from its `_return`:
    /// text, as stored, that names another property the block has. Anything
    /// else, or no `_return`, reads the whole block.
    pub(crate) fn returned(&self, block: BlockId) -> Option<crate::address::KeyId> {
        let object = self.blocks.get(&block)?.object();
        let Some(Value::Literal(Literal::Text(name))) = object.get(RETURN).and_then(Slot::value) else {
            return None;
        };
        if crate::case::same(name, RETURN) || object.get(name).is_none() {
            return None;
        }
        self.keys.id(name)
    }
}
