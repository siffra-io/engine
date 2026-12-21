//! R152: validation rules follow inserted and deleted lines.
//!
//! A rule's formulas are measured from the slot they check, so each
//! place that holds a rule has the rule rewritten from where it is, as cell
//! formulas are (R42). When every place comes out the same, the rule changes
//! under its id. When they differ, the places that changed get a new rule and
//! the rest keep the old one: only the place that changed changes.

use std::collections::BTreeSet;

use crate::address::{Address, Root, Step};
use crate::content::content_key;
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::formula::{Coord, Extent, FormulaRef, RangePart, RefStep};
use crate::formulas::origin;
use crate::lines::{Axis, LineShift, Shifted};
use crate::names::{NameId, Named};
use crate::object::Object;
use crate::record::Entry;
use crate::shared::Shared;
use crate::shift::{Leads, shift_formula_reference};
use crate::slot::{Input, Slot, ValidationId};
use crate::table::FieldId;
use crate::value::Value;

/// One place that holds a validation id.
#[derive(Clone, Debug)]
pub(crate) enum RuleHolder {
    /// A slot: a Grid or Table cell, an item, an element, a property.
    Slot(Address),
    /// A Grid's whole row or column (R146), on the Grid's address.
    Line(Address, Axis, u32),
    /// A Table's field (R146), on the Table's address.
    Field(Address, FieldId),
}

/// Where a holder's rule is measured from, before and after the shift.
struct RuleMeasure {
    own: Option<BlockId>,
    old: (u32, u32),
    new: (u32, u32),
    /// A whole line's rule keeps its relative parts across the line.
    keep: Option<Axis>,
    /// The holder where it is once the lines have moved.
    moved: RuleHolder,
}

/// New rules split off by a shift, and the places that take each one once
/// the lines have moved (`Document::place_rules`).
pub(crate) struct RuleSplit(Vec<(ValidationId, Vec<RuleHolder>)>);

/// One rule's places, grouped by what the rule becomes there.
struct RuleGroup {
    key: Vec<u8>,
    object: Object,
    holders: Vec<RuleHolder>,
}

impl Document {
    /// R152: rewrites the validation rules that a line shift of `block`'s
    /// Grid changes, splitting a rule whose places change differently. Runs
    /// before the lines move, so every place is where it was. A reference
    /// pushed past the edge answers `out_of_range` before anything changes.
    pub(crate) fn shift_rules(
        &mut self,
        block: BlockId,
        axis: Axis,
        shift: LineShift,
    ) -> Result<RuleSplit, EngineError> {
        let data = self.keys.intern(DATA);
        let names: Vec<(NameId, Leads)> = self.waiting_shift(block, data, axis, shift).names;
        self.regroup_rules(|doc, holder, original| {
            let Some(measure) = doc.measure(holder, block, data, axis, shift)? else {
                return Ok(None);
            };
            let leads = |name: NameId| names.iter().find(|(n, _)| *n == name).map(|(_, leads)| *leads);
            let mut change = |reference: &FormulaRef| {
                shift_formula_reference(
                    &leads,
                    reference,
                    measure.own,
                    block,
                    data,
                    axis,
                    shift,
                    measure.old,
                    measure.new,
                    measure.keep,
                )
            };
            let object = doc
                .rewrite_object(original, &mut change)?
                .unwrap_or_else(|| original.clone());
            Ok(Some((measure.moved, object)))
        })
        .map(|(split, _)| split)
    }

    /// R152: every place that holds a rule with a formula, given to `each`
    /// with the rule: it answers where the place is after the change and
    /// what the rule becomes there, or `None` when the place goes. Rules
    /// whose places come out differently split (`split_rule`). Answers the
    /// split, and every place, where it is after, whose rule changed.
    pub(crate) fn regroup_rules(
        &mut self,
        mut each: impl FnMut(&mut Document, &RuleHolder, &Object) -> Result<Option<(RuleHolder, Object)>, EngineError>,
    ) -> Result<(RuleSplit, Vec<RuleHolder>), EngineError> {
        let wanted: BTreeSet<u32> = (1..=self.validations.seats() as u32)
            .filter(|&id| self.validations.get(ValidationId(id)).is_some_and(object_has_formula))
            .collect();
        if wanted.is_empty() {
            return Ok((RuleSplit(Vec::new()), Vec::new()));
        }
        let mut holders = Vec::new();
        let mut walk = RuleWalk {
            wanted: &wanted,
            out: &mut holders,
        };
        for (&id, held) in &self.blocks {
            walk.object(held.object(), &Address::block(id), &self.keys);
        }
        for (&name, item) in &self.names {
            if let Named::Value(slot) = &item.content {
                walk.slot(slot, Address::name(name), &self.keys);
            }
        }
        let mut groups: Vec<(ValidationId, Vec<u8>, Vec<RuleGroup>)> = Vec::new();
        for (id, holder) in holders {
            let Some(original) = self.validations.get(id).cloned() else {
                continue;
            };
            let Some((moved, object)) = each(self, &holder, &original)? else {
                continue;
            };
            let key = content_key(&object);
            let index = match groups.iter().position(|(held, ..)| *held == id) {
                Some(index) => index,
                None => {
                    let before = self.validations.get(id).map(content_key).unwrap_or_default();
                    groups.push((id, before, Vec::new()));
                    groups.len() - 1
                }
            };
            let rule = &mut groups[index].2;
            match rule.iter_mut().find(|group| group.key == key) {
                Some(group) => group.holders.push(moved),
                None => rule.push(RuleGroup {
                    key,
                    object,
                    holders: vec![moved],
                }),
            }
        }
        let mut split = Vec::new();
        let mut changed = Vec::new();
        for (id, before, rule) in groups {
            changed.extend(
                rule.iter()
                    .filter(|group| group.key != before)
                    .flat_map(|group| group.holders.iter().cloned()),
            );
            split.extend(self.split_rule(id, &before, rule)?);
        }
        Ok((RuleSplit(split), changed))
    }

    /// R152: after lines along `axis` moved, in this Grid or any other, a
    /// whole line's rule that reads along `axis` by relative parts reads
    /// other cells for some of its cells: its line is checked again. Lines
    /// across `axis` only; a line along it is measured from where it is.
    pub(crate) fn recheck_across(&mut self, axis: Axis) {
        if !self.calc.built {
            return;
        }
        let mut lines = Vec::new();
        for &block in self.blocks.keys() {
            let Ok(grid) = self.grid(block) else { continue };
            let held: Vec<(u32, ValidationId)> = match axis {
                Axis::Columns => grid.row_validations().collect(),
                Axis::Rows => grid.column_validations().collect(),
            };
            let along = if axis == Axis::Columns {
                Axis::Rows
            } else {
                Axis::Columns
            };
            for (line, id) in held {
                if self.validations.get(id).is_some_and(|rule| reads_across(rule, axis)) {
                    lines.push((block, along, line));
                }
            }
        }
        for (block, along, line) in lines {
            self.recheck_line(block, along, line);
        }
    }

    /// R152: once the lines have moved, the places a shift split off take
    /// their new rules. They are checked again from where they are now.
    pub(crate) fn place_rules(&mut self, split: RuleSplit) -> Result<(), EngineError> {
        for (new, holders) in split.0 {
            for holder in holders {
                match holder {
                    RuleHolder::Slot(at) => self.change_record(&at, |slot| slot.validation = Some(new))?,
                    RuleHolder::Line(at, axis, line) => self.set_line_validation(&at, axis, line, Some(new))?,
                    RuleHolder::Field(at, field) => {
                        let Some(Value::Table(table)) = self.peek(&at).and_then(|slot| slot.value().cloned()) else {
                            continue;
                        };
                        let Some(position) = table.fields().iter().position(|f| f.id == field) else {
                            continue;
                        };
                        self.set_line_validation(&at, Axis::Columns, position as u32, Some(new))?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Writes one rule's groups: the group the rule stays the same for keeps
    /// the id (else the first one, rewritten under it), and every other group
    /// gets a new id. Nothing is merged with an equal rule (R152). Answers
    /// the new ids with the places that take them.
    fn split_rule(
        &mut self,
        id: ValidationId,
        before: &[u8],
        rule: Vec<RuleGroup>,
    ) -> Result<Vec<(ValidationId, Vec<RuleHolder>)>, EngineError> {
        let mut split = Vec::new();
        let keeper = rule.iter().position(|group| group.key == before).unwrap_or(0);
        for (index, group) in rule.into_iter().enumerate() {
            if index == keeper {
                if group.key != before {
                    let old = self.validations.get(id).cloned();
                    self.journal_push(Entry::Validation {
                        id,
                        before: old,
                        after: Some(group.object.clone()),
                    });
                    self.validations.replace(id, group.object);
                }
                continue;
            }
            let new = self.add_validation(group.object)?;
            let after = self.validations.get(new).cloned();
            self.journal_push(Entry::Validation {
                id: new,
                before: None,
                after,
            });
            split.push((new, group.holders));
        }
        Ok(split)
    }

    /// Where a holder's rule is measured from before and after the shift;
    /// `None` when the holder goes with deleted lines.
    fn measure(
        &self,
        holder: &RuleHolder,
        block: BlockId,
        data: crate::address::KeyId,
        axis: Axis,
        shift: LineShift,
    ) -> Result<Option<RuleMeasure>, EngineError> {
        let own_of = |at: &Address| match at.root {
            Root::Block(id) => Some(id),
            Root::Name(_) => None,
        };
        let in_grid = |at: &Address| at.root == Root::Block(block) && at.path[..] == [Step::Key(data)];
        let moved = |line: u32| match shift.position(line, axis.limit()) {
            Shifted::To(to) => Ok(Some(to)),
            Shifted::Deleted => Ok(None),
            Shifted::PastEdge => Err(EngineError::OutOfRange),
        };
        Ok(Some(match holder {
            RuleHolder::Slot(at) => {
                let old = origin(at);
                let mut new = old;
                let mut place = at.clone();
                if at.root == Root::Block(block)
                    && let [Step::Key(key), Step::Cell(row, column), ..] = at.path[..]
                    && key == data
                {
                    let line = if axis == Axis::Rows { row } else { column };
                    let Some(to) = moved(line)? else { return Ok(None) };
                    let cell = if axis == Axis::Rows { (to, column) } else { (row, to) };
                    place.path[1] = Step::Cell(cell.0, cell.1);
                    // A slot inside a cell's value moves with the cell, but
                    // is measured from its own origin.
                    if at.path.len() == 2 {
                        new = cell;
                    }
                }
                RuleMeasure {
                    own: own_of(at),
                    old,
                    new,
                    keep: None,
                    moved: RuleHolder::Slot(place),
                }
            }
            RuleHolder::Line(at, along, line) => {
                let mut to = *line;
                if in_grid(at) && *along == axis {
                    match moved(*line)? {
                        Some(moved) => to = moved,
                        None => return Ok(None),
                    }
                }
                let (old, new, keep) = match along {
                    Axis::Rows => ((*line, 0), (to, 0), Axis::Columns),
                    Axis::Columns => ((0, *line), (0, to), Axis::Rows),
                };
                RuleMeasure {
                    own: own_of(at),
                    old,
                    new,
                    keep: Some(keep),
                    moved: RuleHolder::Line(at.clone(), *along, to),
                }
            }
            RuleHolder::Field(..) => RuleMeasure {
                own: own_of(holder_at(holder)),
                old: (0, 0),
                new: (0, 0),
                keep: None,
                moved: holder.clone(),
            },
        }))
    }

    /// The Object with its formulas' references changed, or `None` when
    /// nothing changes.
    pub(crate) fn rewrite_object(
        &mut self,
        object: &Object,
        change: &mut impl FnMut(&FormulaRef) -> Result<Option<FormulaRef>, EngineError>,
    ) -> Result<Option<Object>, EngineError> {
        let mut changed = object.clone();
        let mut any = false;
        let entries: Vec<(String, Slot)> = object
            .entries()
            .map(|(key, slot)| (key.to_string(), slot.clone()))
            .collect();
        for (key, slot) in entries {
            if let Some(slot) = self.rewrite_slot(&slot, change)? {
                let _ = changed.set(&key, slot);
                any = true;
            }
        }
        Ok(any.then_some(changed))
    }

    fn rewrite_slot(
        &mut self,
        slot: &Slot,
        change: &mut impl FnMut(&FormulaRef) -> Result<Option<FormulaRef>, EngineError>,
    ) -> Result<Option<Slot>, EngineError> {
        let input = match &slot.input {
            Input::Formula(formula) => {
                let Some(node) = formula.tree().map_references(change)? else {
                    return Ok(None);
                };
                Input::Formula(self.intern(node))
            }
            Input::Value(Value::Object(object)) => match self.rewrite_object(object, change)? {
                Some(object) => Input::Value(Value::Object(Shared::new(object))),
                None => return Ok(None),
            },
            Input::Value(Value::List(list)) => {
                let mut list = (**list).clone();
                let mut any = false;
                for index in 0..list.len() {
                    let Some(item) = list.get(index).cloned() else { continue };
                    if let Some(item) = self.rewrite_slot(&item, change)? {
                        list.set(index, item)?;
                        any = true;
                    }
                }
                if !any {
                    return Ok(None);
                }
                Input::Value(Value::List(Shared::new(list)))
            }
            Input::Value(_) | Input::Text(_) => return Ok(None),
        };
        let mut slot = slot.clone();
        slot.input = input;
        Ok(Some(slot))
    }
}

fn holder_at(holder: &RuleHolder) -> &Address {
    match holder {
        RuleHolder::Slot(at) | RuleHolder::Line(at, ..) | RuleHolder::Field(at, _) => at,
    }
}

/// Whether a rule's formulas have a relative part on `axis`.
fn reads_across(object: &Object, axis: Axis) -> bool {
    let mut formulas = Vec::new();
    crate::check::formulas_in(object, &mut formulas);
    let relative = |coord: &Coord| matches!(coord, Coord::Relative(_));
    let extent = |extent: &Extent| matches!(extent, Extent::Lines(a, b) if relative(a) || relative(b));
    formulas.iter().any(|formula| {
        formula.tree().references().into_iter().any(|reference| {
            let cells = reference.path.iter().any(|step| match step {
                RefStep::Cell(cell) => relative(if axis == Axis::Rows { &cell.row } else { &cell.column }),
                _ => false,
            });
            let range = match &reference.range {
                Some(RangePart::Cells { rows, columns }) => extent(if axis == Axis::Rows { rows } else { columns }),
                _ => false,
            };
            cells || range
        })
    })
}

fn object_has_formula(object: &Object) -> bool {
    object.entries().any(|(_, slot)| slot_has_formula(slot))
}

fn slot_has_formula(slot: &Slot) -> bool {
    match &slot.input {
        Input::Formula(_) => true,
        Input::Value(Value::Object(object)) => object_has_formula(object),
        Input::Value(Value::List(list)) => list.iter().any(slot_has_formula),
        Input::Value(_) | Input::Text(_) => false,
    }
}

/// Every place that holds one of the wanted ids, in document order.
struct RuleWalk<'a> {
    wanted: &'a BTreeSet<u32>,
    out: &'a mut Vec<(ValidationId, RuleHolder)>,
}

impl RuleWalk<'_> {
    fn wants(&self, id: Option<ValidationId>) -> Option<ValidationId> {
        id.filter(|id| self.wanted.contains(&id.0))
    }

    fn object(&mut self, object: &Object, at: &Address, keys: &crate::address::Keys) {
        for (key, slot) in object.entries() {
            if let Some(key) = keys.id(key) {
                self.slot(slot, at.clone().then(Step::Key(key)), keys);
            }
        }
    }

    fn slot(&mut self, slot: &Slot, at: Address, keys: &crate::address::Keys) {
        if let Some(id) = self.wants(slot.validation) {
            self.out.push((id, RuleHolder::Slot(at.clone())));
        }
        let Input::Value(value) = &slot.input else { return };
        match value {
            Value::Object(object) => self.object(object, &at, keys),
            Value::List(list) => {
                for (index, item) in list.iter().enumerate() {
                    self.slot(item, at.clone().then(Step::Item(index as u32)), keys);
                }
            }
            Value::Array(array) => {
                for ((row, column), item) in array.filled_cells() {
                    self.slot(item, at.clone().then(Step::Element(row as u32, column as u32)), keys);
                }
            }
            Value::Table(table) => {
                for (field, id) in table.field_validations() {
                    if let Some(id) = self.wants(Some(id)) {
                        self.out.push((id, RuleHolder::Field(at.clone(), field)));
                    }
                }
                for row in 0..table.row_count() {
                    for field in table.fields() {
                        if let Some(cell) = table.get(row, field.id) {
                            self.slot(cell, at.clone().then(Step::Field(field.id, row as u32)), keys);
                        }
                    }
                }
            }
            Value::Grid(grid) => {
                let lines: Vec<(Axis, u32, ValidationId)> = grid
                    .row_validations()
                    .map(|(line, id)| (Axis::Rows, line, id))
                    .chain(grid.column_validations().map(|(line, id)| (Axis::Columns, line, id)))
                    .collect();
                for (axis, line, id) in lines {
                    if let Some(id) = self.wants(Some(id)) {
                        self.out.push((id, RuleHolder::Line(at.clone(), axis, line)));
                    }
                }
                for ((row, column), cell) in grid.cells() {
                    self.slot(cell, at.clone().then(Step::Cell(row, column)), keys);
                }
            }
            Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
        }
    }
}
