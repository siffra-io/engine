//! R80–R85, R90, R135: one recalculation run. The marked slots are worked
//! through lowest level first; cycles, spills and results are written back,
//! and readers are marked only after a result that changed. A time budget
//! can stop the run between slots.

use crate::address::{Address, Step};
use crate::calc::{Recalculated, Spill};
use crate::calc_slice::{GUARD_MILLIS, HalfwayFormula, Paused};
use crate::document::Document;
use crate::error::{EngineError, Question};
use crate::eval::{Evaluated, Evaluator};
use crate::eval_machine::{Meter, Worked};
use crate::eval_pause::Stop;
use crate::functions::Functions;
use crate::graph::{Dependent, Id};
use crate::kinds::ErrorKind;
use crate::read::Context;
use crate::shared::Shared;
use crate::value::{ErrorValue, Value};
use std::cmp::Reverse;

/// How many times one `recalc` calculates the same slot when spills keep
/// marking their readers again. Past it, the slots left answer `unspecified`.
/// A guard only: since R142 a spill that feeds itself is `#CYCLE!`, and the
/// spill and undo fuzzes find no document that reaches it.
const MAX_PASSES: usize = 64;

/// How a slice ended.
enum SliceEnd {
    Finished,
    Paused,
}

/// How settling one formula ended.
enum Settled {
    Done(Vec<Address>),
    Paused(Box<HalfwayFormula>),
}

impl Document {
    /// Works through the marked readers, lowest level first. A formula whose
    /// value comes out the same doesn't mark its readers: the work stops
    /// there. With a slice length (R186), the run pauses when a slice is
    /// used up and is kept: `continue_run` goes on.
    pub(crate) fn run(&mut self, functions: &Functions) -> Recalculated {
        self.cancel_run();
        // R171: lookup indexes live only while a run lasts.
        self.calc.indexes.clear();
        self.calc.moved.clear();
        #[cfg(feature = "bench")]
        let ordering = std::time::Instant::now();
        self.order();
        #[cfg(feature = "bench")]
        {
            self.calc.ordering += ordering.elapsed().as_secs_f64() * 1e6;
        }
        // Every reader marked: each one settles after what it reads, so no
        // result needs to mark its readers (until a level is raised).
        self.calc.marks.whole = self.calc.marks.count() == self.calc.graph.live();
        self.slice(Box::default(), functions)
    }

    /// One slice of a run: until the run is done, the slice is used up, or
    /// the guard holds a formula (R186, R187).
    pub(crate) fn slice(&mut self, mut paused: Box<Paused>, functions: &Functions) -> Recalculated {
        let clock = self.calc.budget.map(|budget| budget.clock).or(self.calc.clock);
        let mut meter = Meter::new(clock, self.calc.budget.map(|budget| budget.millis), self.calc.steps);
        let mut report = Recalculated::default();
        let spare = std::cell::RefCell::new(std::mem::take(&mut paused.spare));
        let ended = self.work_through(&mut paused, functions, &spare, &mut meter, &mut report);
        paused.spare = spare.into_inner();
        match ended {
            SliceEnd::Paused => {
                self.start_walk(&mut paused);
                report.held = paused.held();
                self.calc.paused = Some(paused);
            }
            SliceEnd::Finished => {
                self.finish_run();
                report.done = true;
            }
        }
        report
    }

    fn work_through(
        &mut self,
        paused: &mut Paused,
        functions: &Functions,
        spare: &std::cell::RefCell<crate::eval_machine::Spare>,
        meter: &mut Meter,
        report: &mut Recalculated,
    ) -> SliceEnd {
        if paused.halfway.as_ref().is_some_and(|halfway| halfway.held) {
            return SliceEnd::Paused;
        }
        if !self.walk_pending(paused, meter) {
            return SliceEnd::Paused;
        }
        // The formula the last slice ended in goes first: it was the
        // lowest when it began, and nothing settled since.
        if let Some(halfway) = paused.halfway.take() {
            let (id, level) = (halfway.id, halfway.level);
            match self.settle(id, level, functions, spare, meter, paused, Some(halfway)) {
                Settled::Paused(halfway) => {
                    paused.halfway = Some(*halfway);
                    return SliceEnd::Paused;
                }
                Settled::Done(done) => report.formulas.extend(done),
            }
            if meter.formula_done() {
                return SliceEnd::Paused;
            }
        }
        loop {
            for id in std::mem::take(&mut self.calc.marks.queue) {
                if !self.calc.marks.is_dirty(id) {
                    continue;
                }
                match self.calc.graph.who(id) {
                    Some(Dependent::Formula(_)) => {
                        paused.heap.push(Reverse((self.calc.marks.level[id as usize], id)));
                    }
                    Some(Dependent::Check(_)) => paused.checks.push(id),
                    None => self.calc.marks.clear(id),
                }
            }
            if let Some(Reverse((level, id))) = paused.heap.pop() {
                if !self.calc.marks.is_dirty(id) || self.calc.marks.level[id as usize] != level {
                    continue;
                }
                let count = paused.rounds.entry(id).or_default();
                *count += 1;
                if *count > MAX_PASSES {
                    return SliceEnd::Finished;
                }
                match self.settle(id, level, functions, spare, meter, paused, None) {
                    Settled::Paused(halfway) => {
                        paused.halfway = Some(*halfway);
                        return SliceEnd::Paused;
                    }
                    Settled::Done(done) => {
                        #[cfg(feature = "bench")]
                        {
                            self.calc.counted += done.len();
                        }
                        report.formulas.extend(done);
                    }
                }
                if meter.formula_done() {
                    return SliceEnd::Paused;
                }
                continue;
            }
            let Some(id) = paused.checks.pop() else {
                return SliceEnd::Finished;
            };
            if !self.calc.marks.is_dirty(id) {
                continue;
            }
            let Some(Dependent::Check(at)) = self.calc.graph.who(id).cloned() else {
                continue;
            };
            let answer = self.passes(&at, functions);
            self.calc.checks.insert(at.clone(), answer);
            self.calc.marks.clear(id);
            report.checks.push(at);
            if meter.formula_done() {
                return SliceEnd::Paused;
            }
        }
    }

    /// The end of a run: what is still marked is spills that keep marking
    /// their readers, and is left open.
    fn finish_run(&mut self) {
        if self.calc.marks.count() > 0 {
            for id in self.calc.marks.marked() {
                self.calc.marks.clear(id);
                match self.calc.graph.who(id).cloned() {
                    Some(Dependent::Formula(at)) => {
                        self.calc
                            .results
                            .insert(at, Err(EngineError::Unspecified(Question::SpillEdges)));
                    }
                    Some(Dependent::Check(at)) => {
                        self.calc
                            .checks
                            .insert(at, Err(EngineError::Unspecified(Question::SpillEdges)));
                    }
                    None => {}
                }
            }
        }
        self.calc.marks.queue.clear();
        self.calc.marks.partial = false;
        self.calc.marks.whole = false;
        self.calc.indexes.clear();
    }

    /// Calculates one formula, or the whole cycle it is in, and writes the
    /// results back. Readers are marked only for a result that changed.
    /// Answers the slots calculated, or the formula paused halfway.
    #[allow(clippy::too_many_arguments)]
    fn settle(
        &mut self,
        id: Id,
        level: u32,
        functions: &Functions,
        spare: &std::cell::RefCell<crate::eval_machine::Spare>,
        meter: &mut Meter,
        paused: &mut Paused,
        halfway: Option<HalfwayFormula>,
    ) -> Settled {
        let (at, formula, machine, wants, reads, ran, unguarded) = match halfway {
            Some(h) => (h.at, h.formula, Some(h.machine), h.wants, h.reads, h.ran, h.unguarded),
            None => {
                if let Some(members) = self.calc.marks.cycle_of(id).map(<[Id]>::to_vec) {
                    for &member in &members {
                        paused.settled(member);
                    }
                    return Settled::Done(self.settle_cycle(&members));
                }
                let Some(Dependent::Formula(at)) = self.calc.graph.who(id).cloned() else {
                    self.calc.marks.clear(id);
                    return Settled::Done(Vec::new());
                };
                let Some(formula) = self.formula_at(&at) else {
                    self.calc.marks.clear(id);
                    return Settled::Done(Vec::new());
                };
                (
                    at,
                    formula,
                    None,
                    Vec::new(),
                    crate::reference_reads::ReferenceReads::default(),
                    0.0,
                    false,
                )
            }
        };
        #[cfg(feature = "bench")]
        let started = std::time::Instant::now();
        let wants = std::cell::RefCell::new(wants);
        let reads = std::cell::RefCell::new(reads);
        let dynamic = self.calc.dynamic.contains(&at);
        let evaluator = Evaluator {
            doc: self,
            functions,
            ctx: Context::of(&at),
            wants: Some(&wants),
            env: None,
            calls: 0,
            spare: Some(spare),
            regex: Some(&paused.regex),
            reads: dynamic.then_some(&reads),
            reference_mode: Some(dynamic),
        };
        // R187: the guard counts this formula's time over every slice.
        let began = meter.now;
        // The guard acts while the app drives the run in slices: an app
        // that doesn't can't answer a held formula (R187).
        let guarded = self.calc.budget.is_some() || self.calc.guard.is_some();
        let guard = self.calc.guard.unwrap_or(GUARD_MILLIS);
        meter.guard_end = if unguarded || !guarded || !meter.timed() {
            f64::INFINITY
        } else {
            began + guard - ran
        };
        let worked = crate::eval_machine::work(&evaluator, formula.tree(), machine, meter);
        meter.guard_end = f64::INFINITY;
        let answer = match worked {
            Worked::Paused(machine) => {
                return Settled::Paused(Box::new(HalfwayFormula {
                    id,
                    level,
                    held: meter.stop == Stop::Guard,
                    ran: ran + (meter.now - began).max(0.0),
                    at,
                    formula,
                    machine,
                    wants: wants.into_inner(),
                    reads: reads.into_inner(),
                    unguarded,
                }));
            }
            Worked::Done(value) => Evaluated {
                value: evaluator.finished(formula.tree(), value),
                spills: evaluator.spills_whole(formula.tree()),
            },
        };
        #[cfg(feature = "bench")]
        {
            self.calc.evaluating += started.elapsed().as_secs_f64() * 1e6;
        }
        let (mut value, mut spill) = match answer.value {
            Ok(value @ (Value::Array(_) | Value::List(_))) if answer.spills => self.spill(&at, value),
            other => (other, None),
        };
        // R142: a spill that reads its own cells is a loop: #CYCLE! on
        // its cell, and nothing spills. The area is kept, held back, so an
        // edit inside it looks again, as for a blocked spill (R85).
        if let Some(Spill { area, placed: true }) = spill
            && self.spill_reads_itself(&at, &area)
        {
            value = Ok(Value::Error(Shared::new(ErrorValue {
                kind: ErrorKind::Cycle,
                origin: Some(at.clone()),
                addresses: Shared::from(vec![at.clone()]),
                reason: None,
            })));
            spill = Some(Spill { area, placed: false });
        }
        self.want_indexes(wants.into_inner());
        if dynamic {
            let reads = reads.into_inner();
            self.record_reference_reads(&at, reads.filings, reads.metadata);
            if reads.blocked || self.calc.marks.cycle_of(id).is_some() {
                return Settled::Done(Vec::new());
            }
        }
        Settled::Done(self.settle_value(id, self.calc.marks.level[id as usize], &at, value, spill, paused))
    }

    /// Writes a formula's result, unless it is what it was, and marks its
    /// readers when it changed. Answers the slot.
    pub(crate) fn settle_value(
        &mut self,
        id: Id,
        level: u32,
        at: &Address,
        value: Result<Value, EngineError>,
        spill: Option<Spill>,
        paused: &mut Paused,
    ) -> Vec<Address> {
        paused.settled(id);
        let unchanged = !self.calc.volatile.contains(at)
            && self.calc.results.get(at).is_some_and(|old| same_result(old, &value))
            && self.spill_of(at) == spill;
        if unchanged {
            self.calc.marks.clear(id);
            return vec![at.clone()];
        }
        self.calc.marks.now = Some((level, crate::graph::NONE));
        self.write(at, value, spill);
        if self.calc.marks.whole {
            // Every reader already waits, above this formula.
            self.calc.marks.now = None;
            return vec![at.clone()];
        }
        let mut found = Vec::new();
        self.value_readers(at, &mut found);
        self.walk_pending_from(paused, &found);
        self.mark_ids(&found);
        self.calc.marks.now = None;
        vec![at.clone()]
    }

    /// R83: every slot of the loop shows #CYCLE!, naming them all in one
    /// list the loop shares.
    fn settle_cycle(&mut self, members: &[Id]) -> Vec<Address> {
        let mut group: Vec<Address> = members
            .iter()
            .filter_map(|&m| self.calc.graph.who(m).map(|w| w.address().clone()))
            .collect();
        group.sort();
        // The list the loop showed last time, when it names the same slots:
        // shared again, so each member's result compares in one step.
        let before = group.first().and_then(|at| match self.calc.results.get(at) {
            Some(Ok(Value::Error(error))) if error.kind == ErrorKind::Cycle => Some(error.addresses.clone()),
            _ => None,
        });
        let addresses: Shared<[Address]> = match before {
            Some(list) if *list == *group => list,
            _ => Shared::from(group.as_slice()),
        };
        // The whole loop leaves the dirty list before any of it is written,
        // so a spill one member takes away marks the rest again.
        for &m in members {
            self.calc.marks.clear(m);
        }
        let first = members[0];
        let level = self.calc.marks.level[first as usize];
        let cycle = self.calc.marks.cycle[first as usize];
        for at in &group {
            let error = ErrorValue {
                kind: ErrorKind::Cycle,
                origin: Some(at.clone()),
                addresses: addresses.clone(),
                reason: None,
            };
            let value = Ok(Value::Error(Shared::new(error)));
            if self.calc.results.get(at).is_some_and(|old| same_result(old, &value)) && self.spill_of(at).is_none() {
                continue;
            }
            self.calc.marks.now = Some((level, cycle));
            self.put_result(at, value, None);
            let mut found = Vec::new();
            self.value_readers(at, &mut found);
            found.retain(|&d| self.calc.marks.cycle.get(d as usize) != Some(&cycle));
            self.mark_ids(&found);
            self.calc.marks.now = None;
        }
        group
    }

    /// The spill a formula's cell has now.
    fn spill_of(&self, at: &Address) -> Option<Spill> {
        let (Step::Cell(row, column), grid) = at.path.split_last()? else {
            return None;
        };
        let grid = Address {
            root: at.root,
            path: grid.to_vec(),
        };
        self.calc.spills.get(&grid)?.get(&(*row, *column)).copied()
    }

    /// The formula slots and the slots with a validation at or inside `at`,
    /// or in the whole document. Gives each key on the way its id (R40).
    pub(crate) fn readers_inside(&self, at: Option<&Address>) -> (Vec<Address>, Vec<Address>) {
        let mut keys = self.keys.clone();
        let mut found = (Vec::new(), Vec::new());
        match at {
            None => {
                for (&id, block) in &self.blocks {
                    for (key, slot) in block.object().entries() {
                        let address = Address::block(id).then(Step::Key(keys.intern(key)));
                        collect(slot, address, None, &mut keys, &mut found);
                    }
                }
                for (&id, item) in &self.names {
                    if let crate::names::Named::Value(slot) = &item.content {
                        collect(slot, Address::name(id), None, &mut keys, &mut found);
                    }
                }
            }
            Some(at) => match self.reach(at) {
                Ok(crate::reach::Reached::Slot(slot)) => {
                    let line = self.inherited_validation(at, slot);
                    collect(slot, at.clone(), line, &mut keys, &mut found)
                }
                Ok(crate::reach::Reached::Block(block)) => {
                    for (key, slot) in block.object().entries() {
                        let address = at.clone().then(Step::Key(keys.intern(key)));
                        collect(slot, address, None, &mut keys, &mut found);
                    }
                }
                _ => {}
            },
        }
        found
    }
}

/// Finds the formula slots and validated slots inside one slot. `line` is
/// the validation the slot gets from its Grid lines or Table field (R146).
fn collect(
    slot: &crate::slot::Slot,
    at: Address,
    line: Option<crate::slot::ValidationId>,
    keys: &mut crate::address::Keys,
    found: &mut (Vec<Address>, Vec<Address>),
) {
    if slot.validation.or(line).is_some() {
        found.1.push(at.clone());
    }
    let value = match &slot.input {
        crate::slot::Input::Formula(_) => {
            found.0.push(at);
            return;
        }
        crate::slot::Input::Value(value) => value,
        crate::slot::Input::Text(_) => return,
    };
    match value {
        Value::Object(object) => {
            for (key, slot) in object.entries() {
                collect(slot, at.clone().then(Step::Key(keys.intern(key))), None, keys, found);
            }
        }
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                collect(slot, at.clone().then(Step::Item(index as u32)), None, keys, found);
            }
        }
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                collect(
                    slot,
                    at.clone().then(Step::Element(row as u32, column as u32)),
                    None,
                    keys,
                    found,
                );
            }
        }
        Value::Table(table) => {
            for row in 0..table.row_count() {
                for field in table.fields() {
                    if let Some(slot) = table.get(row, field.id) {
                        let line = table.field_validation(field.id);
                        collect(
                            slot,
                            at.clone().then(Step::Field(field.id, row as u32)),
                            line,
                            keys,
                            found,
                        );
                    }
                }
            }
        }
        Value::Grid(grid) => {
            for ((row, column), slot) in grid.cells() {
                let line = crate::line_validations::from_grid(grid, row, column, slot);
                collect(slot, at.clone().then(Step::Cell(row, column)), line, keys, found);
            }
        }
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
    }
}

/// Whether a result is what it was: the same value, or the same error (kind,
/// origin and the addresses it names).
fn same_result(old: &Result<Value, EngineError>, new: &Result<Value, EngineError>) -> bool {
    match (old, new) {
        (Ok(a), Ok(b)) => crate::same::same_value(a, b),
        (Err(a), Err(b)) => a == b,
        _ => false,
    }
}
