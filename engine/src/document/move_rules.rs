//! R154: validation rules follow moved cells, as cell formulas do (R154),
//! place by place, splitting a rule whose places come out differently, as
//! R152 does for inserted and deleted lines.

use crate::address::{Address, Root, Step};
use crate::copy::DataKind;
use crate::document::Document;
use crate::error::EngineError;
use crate::formula::{Coord, Extent, FormulaRef, RangePart, RefStep};
use crate::formulas::origin;
use crate::move_refs::{CellMove, MoveSeat};
use crate::rule_shift::{RuleHolder, RuleSplit};
use crate::value::Value;

/// True when a reference reads the same cells for every cell it checks:
/// no relative part anywhere.
fn fixed(reference: &FormulaRef) -> bool {
    let absolute = |coord: &Coord| matches!(coord, Coord::Absolute(_));
    let extent = |extent: &Extent| match extent {
        Extent::Whole => true,
        Extent::Lines(a, b) => absolute(a) && absolute(b),
    };
    let steps = reference.path.iter().all(|step| match step {
        RefStep::Cell(cell) => absolute(&cell.row) && absolute(&cell.column),
        RefStep::Here(_) | RefStep::HereName(_) | RefStep::Neighbour(..) | RefStep::NeighbourName(..) => false,
        _ => true,
    });
    let range = match &reference.range {
        Some(RangePart::Cells { rows, columns }) => extent(rows) && extent(columns),
        _ => true,
    };
    steps && range
}

impl Document {
    /// R154: rewrites the validation rules a move changes, before anything
    /// moves. A cell's own rule is measured from where the cell is and where
    /// it lands, like the formula in it; a rule on a cell written over goes
    /// with the cell. A whole row's, column's or field's rule checks many
    /// cells, so only its references that read the same cells for all of
    /// them follow. Answers the split, and every place whose rule changed,
    /// where it is once the cells have moved.
    pub(crate) fn move_rules(&mut self, mv: &CellMove) -> Result<(RuleSplit, Vec<RuleHolder>), EngineError> {
        let names = self.names.clone();
        self.regroup_rules(|doc, holder, original| {
            let (seat, moved, whole) = match holder {
                RuleHolder::Slot(at) => match mv.slot_place(at) {
                    Some((block, place)) if mv.in_source(block, place) => {
                        let Some(new) = mv.lands(place) else { return Ok(None) };
                        let mut after = mv.target_address(new);
                        after.path.extend(at.path[2..].iter().copied());
                        let seat = MoveSeat {
                            old_own: Some(mv.from),
                            new_own: Some(mv.to),
                            old: origin(at),
                            new: origin(&after),
                            row: (mv.from_kind == DataKind::Table).then_some(place.0),
                        };
                        (seat, RuleHolder::Slot(after), false)
                    }
                    Some((block, place)) if mv.in_target(block, place) => return Ok(None),
                    _ => (MoveSeat::staying(own(at), origin(at)), holder.clone(), false),
                },
                RuleHolder::Line(at, ..) | RuleHolder::Field(at, _) => {
                    (MoveSeat::staying(own(at), (0, 0)), holder.clone(), true)
                }
            };
            let mut change = |reference: &FormulaRef| {
                if whole && !fixed(reference) {
                    return Ok(None);
                }
                mv.move_reference(&names, reference, &seat)
            };
            let object = doc
                .rewrite_object(original, &mut change)?
                .unwrap_or_else(|| original.clone());
            Ok(Some((moved, object)))
        })
    }

    /// R154: after the move, files the check of every place whose rule
    /// changed again.
    pub(crate) fn recheck_rules(&mut self, holders: Vec<RuleHolder>) {
        for holder in holders {
            match holder {
                RuleHolder::Slot(at) => self.recheck(at),
                RuleHolder::Line(at, axis, line) => {
                    if let Root::Block(block) = at.root {
                        self.recheck_line(block, axis, line);
                    }
                }
                RuleHolder::Field(at, field) => {
                    let rows = match self.peek(&at).and_then(|slot| slot.value().cloned()) {
                        Some(Value::Table(table)) => table.row_count() as u32,
                        _ => 0,
                    };
                    for row in 0..rows {
                        self.recheck(at.clone().then(Step::Field(field, row)));
                    }
                }
            }
        }
    }
}

fn own(at: &Address) -> Option<crate::document::BlockId> {
    match at.root {
        Root::Block(id) => Some(id),
        Root::Name(_) => None,
    }
}
