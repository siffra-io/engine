//! R186, R187: a recalculation run kept between slices. When a slice ends,
//! the run pauses and is kept here, owning its state: the order it works
//! through, and the formula it was halfway through, if any. Questions are
//! answered between slices; `continue` goes on. Anything that changes the
//! document cancels a paused run first: what is left stays marked and the
//! next run starts from the marks.
//!
//! While a run is paused, a formula reads stale when it is marked, or when
//! it is downstream of a marked one. The formulas downstream are found once
//! per run, at its first pause, by a walk of the graph that itself goes in
//! slices; until the walk is done, every formula at or above the run's
//! level reads stale, which is never wrong, only cautious.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::address::Address;
use crate::calc::Recalculated;
use crate::calc_marks::Marks;
use crate::document::Document;
use crate::eval_machine::{Halfway, Meter, Spare};
use crate::formula::Formula;
use crate::functions::Functions;
use crate::graph::Id;
use crate::kinds::ErrorKind;
use crate::value::Value;

/// R187: how long one formula may be worked out before it pauses and asks
/// to keep going, in milliseconds.
pub(crate) const GUARD_MILLIS: f64 = 30_000.0;

/// R187: the reason a formula stopped at the guard gives, with how many
/// milliseconds it ran.
pub(crate) const TIMED_OUT: &str = "timed_out";

/// A formula a slice ended in the middle of.
pub(crate) struct HalfwayFormula {
    pub(crate) id: Id,
    pub(crate) level: u32,
    pub(crate) at: Address,
    /// The formula as it was when the run met it: the document doesn't
    /// change while the run is paused.
    pub(crate) formula: Formula,
    pub(crate) machine: Halfway,
    /// R171: the lookup indexes it asked for so far.
    pub(crate) wants: Vec<crate::lookup_index::IndexKey>,
    pub(crate) reads: crate::reference_reads::ReferenceReads,
    /// Milliseconds it has been worked out, over every slice (R187).
    pub(crate) ran: f64,
    /// Told to keep going: the guard no longer stops it.
    pub(crate) unguarded: bool,
    /// Stopped by the guard: the run waits for `keep_going` or `stop`.
    pub(crate) held: bool,
}

/// A run between two slices (R186).
#[derive(Default)]
pub(crate) struct Paused {
    pub(crate) heap: BinaryHeap<Reverse<(u32, Id)>>,
    pub(crate) checks: Vec<Id>,
    pub(crate) rounds: HashMap<Id, usize>,
    pub(crate) spare: Spare,
    /// R211: compiled regular expressions, only while the run lasts.
    pub(crate) regex: std::cell::RefCell<crate::formula_functions::RegexCache>,
    pub(crate) halfway: Option<HalfwayFormula>,
    /// Formulas downstream of a marked one, by id, once the walk began.
    pending: Vec<bool>,
    /// What the walk has still to look past.
    walk: Vec<Id>,
    walking: bool,
    /// Until the walk is done, formulas at or above this level read stale.
    level: u32,
}

impl Clone for Paused {
    /// A copy can't take the formula it was halfway through (its machine
    /// isn't data to copy): that formula goes back in the order and starts
    /// again.
    fn clone(&self) -> Paused {
        let mut heap = self.heap.clone();
        if let Some(halfway) = &self.halfway {
            heap.push(Reverse((halfway.level, halfway.id)));
        }
        Paused {
            heap,
            checks: self.checks.clone(),
            rounds: self.rounds.clone(),
            spare: Spare::default(),
            regex: Default::default(),
            halfway: None,
            pending: self.pending.clone(),
            walk: self.walk.clone(),
            walking: self.walking,
            level: self.level,
        }
    }
}

impl std::fmt::Debug for Paused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paused")
            .field("heap", &self.heap.len())
            .field("checks", &self.checks.len())
            .field("halfway", &self.halfway.as_ref().map(|h| (&h.at, h.held, &h.machine)))
            .field("walking", &self.walking)
            .finish()
    }
}

impl Paused {
    /// Whether formula `id` waits: marked, downstream of a marked one, or
    /// (while the walk isn't done) at or above the run's level.
    pub(crate) fn waits(&self, id: Id, marks: &Marks) -> bool {
        marks.is_dirty(id)
            || self.pending.get(id as usize).copied().unwrap_or(false)
            || (!self.walked() && marks.level.get(id as usize).is_some_and(|&level| level >= self.level))
    }

    pub(crate) fn walked(&self) -> bool {
        self.walking && self.walk.is_empty()
    }

    fn set_pending(&mut self, id: Id) -> bool {
        let at = id as usize;
        if at >= self.pending.len() {
            self.pending.resize(at + 1, false);
        }
        !std::mem::replace(&mut self.pending[at], true)
    }

    /// A formula settled: its result is final for this run.
    pub(crate) fn settled(&mut self, id: Id) {
        if let Some(flag) = self.pending.get_mut(id as usize) {
            *flag = false;
        }
    }

    /// The held formula: where it is and how long it ran (R187).
    pub(crate) fn held(&self) -> Option<(Address, f64)> {
        self.halfway
            .as_ref()
            .filter(|halfway| halfway.held)
            .map(|halfway| (halfway.at.clone(), halfway.ran))
    }
}

impl Document {
    /// R186: cancels a paused run. What it didn't settle stays marked and
    /// goes back in the queue, so the next run starts from the marks.
    pub(crate) fn cancel_run(&mut self) {
        self.calc.marks.whole = false;
        let Some(paused) = self.calc.paused.take() else { return };
        let queue = &mut self.calc.marks.queue;
        queue.extend(paused.heap.into_iter().map(|Reverse((_, id))| id));
        queue.extend(paused.checks);
        if let Some(halfway) = paused.halfway {
            queue.push(halfway.id);
        }
        // Readers of what is still marked aren't marked yet.
        self.calc.marks.partial = true;
        self.calc.indexes.clear();
    }

    /// R186: the paused run goes on for one more slice. With none paused,
    /// a run starts from the marks (an edit refused after it cancelled one
    /// leaves them), and finds nothing to do when nothing is marked.
    pub(crate) fn continue_run(&mut self, functions: &Functions) -> Recalculated {
        match self.calc.paused.take() {
            Some(paused) => self.slice(paused, functions),
            None => self.recalc(functions),
        }
    }

    /// R187: the held formula keeps going with no guard, then the run goes
    /// on for one more slice.
    pub(crate) fn keep_going(&mut self, functions: &Functions) -> Recalculated {
        if let Some(halfway) = self.calc.paused.as_mut().and_then(|paused| paused.halfway.as_mut())
            && halfway.held
        {
            halfway.held = false;
            halfway.unguarded = true;
        }
        self.continue_run(functions)
    }

    /// R187: the held formula stops with `#CALC!`, saying it timed out and
    /// how long it ran; the run goes on for one more slice. The next time
    /// it is marked, it is worked out afresh.
    pub(crate) fn stop_held(&mut self, functions: &Functions) -> Recalculated {
        let Some(mut paused) = self.calc.paused.take() else {
            return self.continue_run(functions);
        };
        match paused.halfway.take() {
            Some(halfway) if halfway.held => {
                if self.calc.dynamic.contains(&halfway.at) {
                    // A stopped formula may not have reached its selected
                    // source yet. Stored edits to any written source must
                    // still restart it, without treating those locations as
                    // value dependencies or introducing speculative cycles.
                    let edits = self.filings(halfway.formula.tree(), crate::read::Context::of(&halfway.at));
                    self.calc
                        .dynamic_reads
                        .insert(halfway.at.clone(), halfway.reads.filings);
                    self.calc.dynamic_metadata.insert(halfway.at.clone(), edits);
                    self.refile_value_reader(crate::graph::Dependent::Formula(halfway.at.clone()));
                }
                let reason = crate::value::Reason::new(TIMED_OUT).with(Value::number(halfway.ran.round()));
                let value = Ok(Value::error_because(ErrorKind::Calc, &halfway.at, reason));
                let done = self.settle_value(halfway.id, halfway.level, &halfway.at, value, None, &mut paused);
                let mut report = self.slice(paused, functions);
                report.formulas.splice(0..0, done);
                report
            }
            other => {
                paused.halfway = other;
                self.slice(paused, functions)
            }
        }
    }

    /// At a run's first pause: what reads stale from now on is found by a
    /// walk from every marked formula, which the next slices make.
    pub(crate) fn start_walk(&self, paused: &mut Paused) {
        if paused.walking {
            return;
        }
        paused.walking = true;
        paused.level = u32::MAX;
        for id in self.calc.marks.marked() {
            if let Some(&level) = self.calc.marks.level.get(id as usize) {
                paused.level = paused.level.min(level);
            }
            if paused.set_pending(id) {
                paused.walk.push(id);
            }
        }
    }

    /// Goes on with the walk until it is done (true) or the meter says stop.
    pub(crate) fn walk_pending(&self, paused: &mut Paused, meter: &mut Meter) -> bool {
        let mut next = Vec::new();
        while let Some(id) = paused.walk.pop() {
            if meter.tick() {
                paused.walk.push(id);
                return false;
            }
            self.successors(id, &mut next);
            for &reader in &next {
                if paused.set_pending(reader) {
                    paused.walk.push(reader);
                }
            }
        }
        true
    }

    /// Readers a slice marks that the walk didn't reach (a spill that
    /// changed its area): what is downstream of them reads stale too.
    pub(crate) fn walk_pending_from(&self, paused: &mut Paused, found: &[Id]) {
        if !paused.walked() {
            return;
        }
        let mut work = Vec::new();
        for &id in found {
            if matches!(self.calc.graph.who(id), Some(crate::graph::Dependent::Formula(_))) && paused.set_pending(id) {
                work.push(id);
            }
        }
        let mut next = Vec::new();
        while let Some(id) = work.pop() {
            self.successors(id, &mut next);
            for &reader in &next {
                if paused.set_pending(reader) {
                    work.push(reader);
                }
            }
        }
    }
}
