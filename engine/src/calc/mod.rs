//! R80–R85, R58, R66, R90, R135: recalculation. Results, spills and
//! validation answers are kept in memory only (R33, R82), never in the slots.
//!
//! An edit files the new readers in the graph and marks the readers of what
//! it changed. `recalc` then works through the marked readers lowest level
//! first (`calc_order.rs`): a formula's level is above those of the formulas
//! it reads, and a cycle's members, found from the graph as a strongly
//! connected group, share one (R83). A formula whose result changes marks its
//! readers; one whose result comes out the same doesn't, and the work stops
//! there (R135). Volatile formulas are dirty after every edit (R58) and always
//! count as changed. With a time budget, the work stops between slots when it
//! runs out and the unfinished work is dropped: everything after what is
//! still marked is marked too, the slots not reached keep their last results
//! and read stale. The answer is `timeout`; the app asks again, and the next
//! recalculation starts from the stale marks (R90).

pub(crate) mod calc_filing;
pub(crate) mod calc_marks;
pub(crate) mod calc_order;
pub(crate) mod calc_run;
pub(crate) mod calc_shift;
pub(crate) mod calc_slice;
pub(crate) mod calc_spill;
pub(crate) mod changed;
pub(crate) mod recalc_context;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::address::{Address, Step};
use crate::calc_marks::Marks;
use crate::document::Document;
use crate::error::EngineError;
use crate::functions::Functions;
use crate::graph::{Dependent, Graph, Id, Rect};
use crate::kinds::ErrorKind;
use crate::read::Context;
use crate::value::Value;

/// The time budget (R90): a limit in milliseconds and the clock that measures
/// it, which the app gives, since the engine has no clock of its own (a
/// browser Worker's clock is the app's).
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub millis: f64,
    /// Milliseconds from any fixed start: only differences are used.
    pub clock: fn() -> f64,
}

/// One spill (R84): the cells its value is laid over, the formula's own cell
/// first, and whether it is drawn. One that isn't drawn is blocked (R85).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Spill {
    pub area: Rect,
    pub placed: bool,
}

/// Everything calculated, kept in memory only (R33, R80, R82).
#[derive(Clone, Debug, Default)]
pub(crate) struct Calc {
    /// R207: active inputs are retained between slices; queued inputs belong
    /// only to the next new run, never an inspection or continuation.
    pub(crate) context: Option<crate::RecalcContext>,
    pub(crate) next_context: Option<crate::RecalcContext>,
    /// Whether the graph holds the document. Until the first `recalc`, and
    /// after a change that moves slots, it doesn't, and the next `recalc`
    /// files everything and calculates it all.
    pub(crate) built: bool,
    pub(crate) graph: Graph,
    pub(crate) results: crate::fast_hash::FastMap<Address, Result<Value, EngineError>>,
    pub(crate) checks: crate::fast_hash::FastMap<Address, Result<bool, EngineError>>,
    /// The stale marks, levels and cycles, by reader id. After a run that
    /// timed out, the marks are all that is kept of it (R90).
    pub(crate) marks: Marks,
    pub(crate) volatile: BTreeSet<Address>,
    /// R148: formulas that inspect a reference, looked at after every edit.
    pub(crate) inspecting: BTreeSet<Address>,
    /// R148: which arguments the function table inspects, for filing.
    pub(crate) inspects: crate::functions::Inspecting,
    pub(crate) reference_functions: Option<Functions>,
    pub(crate) dynamic: BTreeSet<Address>,
    pub(crate) dynamic_reads: crate::fast_hash::FastMap<Address, Vec<crate::graph::Filing>>,
    pub(crate) value_graph: Option<Graph>,
    pub(crate) dynamic_metadata: crate::fast_hash::FastMap<Address, Vec<crate::graph::Filing>>,
    pub(crate) metadata_graph: Option<Graph>,
    /// Formulas filed since the last `recalc`, whose calls aren't yet looked
    /// up in the function table for volatility (R58).
    pub(crate) unflagged: Vec<Address>,
    /// Spills by the Grid they are in, then by the formula's cell.
    pub(crate) spills: BTreeMap<Address, BTreeMap<(u32, u32), Spill>>,
    /// R186: the slice length (the old time budget of R90).
    pub(crate) budget: Option<Budget>,
    /// The app's clock, for the guard when no slice length is set (R187).
    pub(crate) clock: Option<fn() -> f64>,
    /// R238: the host's formatter, for TEXT and FIXED. None where the host
    /// gave none: those functions then aren't available.
    pub(crate) formatter: Option<crate::format_host::Formatter>,
    /// R187: the guard in milliseconds when not the usual 30 s (tests).
    pub(crate) guard: Option<f64>,
    /// Tests: a slice of this many machine steps, so a cut repeats.
    pub(crate) steps: Option<u64>,
    /// R186: the run kept between slices.
    pub(crate) paused: Option<Box<crate::calc_slice::Paused>>,
    /// R171: lookup indexes, only while a run lasts.
    pub(crate) indexes: crate::lookup_index::Indexes,
    /// Tests order without stand-ins (`calc_order.rs`) to compare.
    #[cfg(test)]
    pub(crate) no_stand_ins: bool,
    /// Grids whose lines moved since the last `recalc` began: the Grid, the
    /// axis and the first line that moved. What moved reads stale until
    /// then (R82).
    pub(crate) moved: Vec<(Address, crate::lines::Axis, u32)>,
    /// Formulas calculated so far, for the scaling runner only.
    #[cfg(feature = "bench")]
    pub(crate) counted: usize,
    /// Microseconds spent evaluating formulas, for the scaling runner only.
    #[cfg(feature = "bench")]
    pub(crate) evaluating: f64,
    /// Microseconds spent ordering (levels and cycles), for the scaling
    /// runner only.
    #[cfg(feature = "bench")]
    pub(crate) ordering: f64,
}

impl Calc {
    /// The drawn spill covering a cell, if any: its formula's cell and area.
    pub(crate) fn spill_over(&self, grid: &Address, row: u32, column: u32) -> Option<((u32, u32), Rect)> {
        self.spills
            .get(grid)?
            .range(..=(row, u32::MAX))
            .find(|(_, spill)| spill.placed && spill.area.contains(row, column))
            .map(|(&anchor, spill)| (anchor, spill.area))
    }

    /// The drawn spills that meet an area.
    pub(crate) fn spills_meeting<'a>(
        &'a self,
        grid: &Address,
        area: &'a Rect,
    ) -> impl Iterator<Item = ((u32, u32), Rect)> + 'a {
        self.spills
            .get(grid)
            .into_iter()
            .flat_map(|spills| spills.iter())
            .filter(move |(_, spill)| spill.placed && spill.area.meets(area))
            .map(|(&anchor, spill)| (anchor, spill.area))
    }
}

/// A value read through the engine, and whether it is stale: waiting to be
/// recalculated, so it shows the last result (R90).
#[derive(Clone, Debug)]
pub struct Computed {
    pub value: Value,
    pub stale: bool,
}

/// A slot's validation answer (R66): `passes` is `None` until it is first
/// checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    pub passes: Option<bool>,
    pub stale: bool,
}

/// What one `recalc` did.
#[derive(Clone, Debug, Default)]
pub struct Recalculated {
    /// True when nothing is left dirty.
    pub done: bool,
    /// The formula slots recalculated, in the order they were.
    pub formulas: Vec<Address>,
    /// The slots whose validation was checked.
    pub checks: Vec<Address>,
    /// R187: the formula the guard holds, and how many milliseconds it ran.
    pub held: Option<(Address, f64)>,
}

impl Document {
    /// Recalculates what edits made dirty, in dependency order (R80–R85),
    /// within the time budget (R90). The first call calculates everything.
    pub(crate) fn recalc(&mut self, functions: &Functions) -> Recalculated {
        self.cancel_run();
        let fresh_context = self.calc.next_context.is_some();
        if let Some(context) = self.calc.next_context.take() {
            self.calc.context = Some(context);
        }
        if self.calc.reference_functions.as_ref().is_none_or(|old| {
            old.reference_signature() != functions.reference_signature() || old.inspecting() != functions.inspecting()
        }) {
            self.calc.reference_functions = Some(functions.clone());
        }
        // Formulas read lazily through line shifts (`grid_lag.rs`), until
        // that costs more than catching them up.
        self.settle_busy(!self.calc.built);
        // R148: filing needs to know which arguments are only inspected.
        if self.calc.inspects != *functions.inspecting() {
            self.calc.inspects = functions.inspecting().clone();
            self.calc.built = false;
        }
        if !self.calc.built {
            self.rebuild();
        }
        self.flag_volatile(functions);
        if fresh_context {
            self.touch_volatile();
        }
        self.run(functions)
    }

    /// R58: the app asks for volatile formulas to recalculate.
    pub fn recalc_volatile(&mut self, functions: &Functions) -> Recalculated {
        self.cancel_run();
        if self.calc.built {
            self.flag_volatile(functions);
            self.touch_volatile();
        }
        self.recalc(functions)
    }

    /// R90: sets, changes or turns off the time budget.
    pub fn set_budget(&mut self, budget: Option<Budget>) {
        self.calc.budget = budget;
    }

    /// The value at an address, with formulas as their results (R33, R82) and
    /// spilled values where they are drawn (R84). Every read says whether the
    /// result is stale (R90). A formula not yet calculated reads Empty, stale.
    pub fn result(&self, at: &Address) -> Result<Computed, EngineError> {
        crate::new_ids::outside(at)?;
        let ctx = Context::of(at);
        let value = match (at.path.is_empty(), self.base(at.root)) {
            (true, Ok((base, Some(part)))) => match crate::read::rect(&part, (0, 0)) {
                Some(area) => self.range_value(&base, &part, area, ctx)?,
                None => Value::error_at(ErrorKind::Ref, at),
            },
            _ => {
                let here = self.walk(at)?;
                self.owned(here, at)?
            }
        };
        Ok(Computed {
            value,
            stale: self.stale(at),
        })
    }

    /// The whole value a Grid cell's drawn spill holds (`B3#`), or
    /// `None` when the cell doesn't spill.
    pub(crate) fn spilled_whole(&self, at: &Address) -> Option<Value> {
        let (Step::Cell(row, column), grid) = at.path.split_last()? else {
            return None;
        };
        let grid = Address {
            root: at.root,
            path: grid.to_vec(),
        };
        let spill = self.calc.spills.get(&grid)?.get(&(*row, *column))?;
        if !spill.placed {
            return None;
        }
        match self.calc.results.get(at)? {
            Ok(value) => Some(value.clone()),
            Err(_) => None,
        }
    }

    /// The validation answer of a slot (R66), or `None` when it has no
    /// validation. A check that answered an engine error answers it here.
    pub fn check(&self, at: &Address) -> Result<Option<Checked>, EngineError> {
        crate::new_ids::outside(at)?;
        self.reach(at)?;
        if self.validation_at(at).is_none() {
            // R230: an empty Grid cell under a required line fails. Nothing
            // is filed for it: the answer is the rule's `required` alone.
            return Ok(self.required_of_its_line(at).then_some(Checked {
                passes: Some(false),
                stale: false,
            }));
        }
        let passes = match self.calc.checks.get(at) {
            Some(Ok(passes)) => Some(*passes),
            Some(Err(error)) => return Err(*error),
            None => None,
        };
        Ok(Some(Checked {
            passes,
            stale: !self.calc.built
                || self.moved_since(at)
                || self
                    .calc
                    .graph
                    .id(&Dependent::Check(at.clone()))
                    .is_some_and(|id| self.calc.marks.is_dirty(id)),
        }))
    }

    /// The formulas and checks that read a slot, for tests of the graph (R80).
    #[cfg(test)]
    pub(crate) fn dependents(&self, at: &Address) -> BTreeSet<Dependent> {
        let mut found = Vec::new();
        self.calc.graph.dependents(at, &mut found);
        found
            .into_iter()
            .filter_map(|id| self.calc.graph.who(id).cloned())
            .collect()
    }

    fn stale(&self, at: &Address) -> bool {
        let spilled = || match at.path.split_last() {
            Some((Step::Cell(row, column), grid)) => {
                let grid = Address {
                    root: at.root,
                    path: grid.to_vec(),
                };
                self.calc.spill_over(&grid, *row, *column)
            }
            _ => None,
        };
        if !self.calc.built {
            return !self.readers_inside(Some(at)).0.is_empty() || spilled().is_some();
        }
        if self.moved_since(at) && (!self.readers_inside(Some(at)).0.is_empty() || spilled().is_some()) {
            return true;
        }
        let paused = self.calc.paused.as_deref();
        if self.calc.marks.count() == 0 && paused.is_none() {
            return false;
        }
        let graph = &self.calc.graph;
        // R186: a paused run knows what waits; otherwise the marks say.
        let waiting = if paused.is_some() { None } else { self.waiting() };
        let is_dirty = |id: Id| match paused {
            Some(paused) => paused.waits(id, &self.calc.marks),
            None => waiting
                .as_ref()
                .map_or(self.calc.marks.is_dirty(id), |set| set.contains(&id)),
        };
        let dirty_inside = graph
            .filed_within(at)
            .into_iter()
            .any(|id| matches!(graph.who(id), Some(Dependent::Formula(_))) && is_dirty(id));
        let spill_dirty = || {
            spilled().is_some_and(|(anchor, _)| {
                let mut anchor_at = at.clone();
                if let Some(last) = anchor_at.path.last_mut() {
                    *last = Step::Cell(anchor.0, anchor.1);
                }
                graph.id(&Dependent::Formula(anchor_at)).is_some_and(is_dirty)
            })
        };
        dirty_inside || spill_dirty()
    }

    /// R82: whether `at` is in lines that moved since the last `recalc`
    /// began.
    fn moved_since(&self, at: &Address) -> bool {
        self.calc.moved.iter().any(|(grid, axis, start)| {
            at.root == grid.root
                && at.path.first() == grid.path.first()
                && matches!(at.path.get(1), Some(Step::Cell(row, column))
                    if (if *axis == crate::lines::Axis::Rows { *row } else { *column }) >= *start)
        })
    }

    /// When marks weren't followed to the readers after them (an edit not
    /// yet recalculated): every formula that waits, marked or reached from
    /// one that is. `None` when the marks are complete.
    fn waiting(&self) -> Option<HashSet<Id>> {
        if !self.calc.marks.partial {
            return None;
        }
        let mut seen: HashSet<Id> = self.calc.marks.marked().into_iter().collect();
        let mut work: Vec<Id> = seen.iter().copied().collect();
        let mut next = Vec::new();
        while let Some(id) = work.pop() {
            self.successors(id, &mut next);
            for &s in &next {
                if seen.insert(s) {
                    work.push(s);
                }
            }
        }
        Some(seen)
    }
}
