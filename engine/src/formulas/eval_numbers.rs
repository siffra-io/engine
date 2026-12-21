//! Reading an argument's plain numbers in runs, so a function that adds or
//! counts numbers doesn't pay for one call per cell.

use crate::address::Step;
use crate::error::EngineError;
use crate::eval::Call;
use crate::formula::{Node, RangePart};
use crate::read::{Here, Place};
use crate::slice::Summarized;
use crate::slot::Input;
use crate::summary::Summary;
use crate::value::{Literal, Value};

/// Plain numbers as `Call::summaries` hands them over: a run of numbers, or
/// the summary of 32 rows that hold only numbers.
#[derive(Clone, Copy, Debug)]
pub enum Numbers<'a> {
    /// A run of numbers, one per cell.
    Run(&'a [f64]),
    /// The summary of 32 rows that hold only numbers.
    Summary(&'a Summary),
}

/// How many numbers a run holds at most.
const RUN: usize = 256;

/// Numbers waiting to be handed over, in order.
struct Run<'v> {
    numbers: [f64; RUN],
    len: usize,
    visit: &'v mut dyn FnMut(Numbers<'_>),
}

impl Run<'_> {
    #[inline(always)]
    fn push(&mut self, number: f64) {
        self.numbers[self.len] = number;
        self.len += 1;
        if self.len == RUN {
            self.flush();
        }
    }

    /// A summary, after the numbers before it.
    fn summary(&mut self, summary: &Summary) {
        self.flush();
        (self.visit)(Numbers::Summary(summary));
    }

    #[inline(never)]
    fn flush(&mut self) {
        if self.len > 0 {
            (self.visit)(Numbers::Run(&self.numbers[..self.len]));
            self.len = 0;
        }
    }

    /// A value read from a cell: a number joins the run, Empty is skipped,
    /// anything else ends the run and is visited on its own.
    fn take(&mut self, value: &Value, other: &mut dyn FnMut(&Value)) {
        match value {
            Value::Literal(Literal::Number(number)) => self.push(*number),
            Value::Empty => {}
            value => {
                self.flush();
                other(value);
            }
        }
    }
}

impl Call<'_, '_> {
    /// Visits the argument's values in the order `each` visits them, but hands
    /// plain numbers (`Literal::Number`) over in runs: `numbers` gets each run,
    /// `other` every other value that isn't Empty, after the numbers before it.
    pub fn numbers(
        &mut self,
        index: usize,
        numbers: &mut dyn FnMut(&[f64]),
        other: &mut dyn FnMut(&Value),
    ) -> Result<(), EngineError> {
        let mut visit = |given: Numbers<'_>| {
            if let Numbers::Run(run) = given {
                numbers(run);
            }
        };
        self.read_numbers(index, false, &mut visit, other)
    }

    /// As `numbers`, but where 32 rows of a Grid column hold only plain
    /// numbers (or nothing) they come as one summary: their count, sum, least
    /// and most. For functions that only add, count or compare.
    pub fn summaries(
        &mut self,
        index: usize,
        numbers: &mut dyn FnMut(Numbers<'_>),
        other: &mut dyn FnMut(&Value),
    ) -> Result<(), EngineError> {
        self.read_numbers(index, true, numbers, other)
    }

    fn read_numbers(
        &mut self,
        index: usize,
        summaries: bool,
        numbers: &mut dyn FnMut(Numbers<'_>),
        other: &mut dyn FnMut(&Value),
    ) -> Result<(), EngineError> {
        let mut run = Run {
            numbers: [0.0; RUN],
            len: 0,
            visit: numbers,
        };
        if !self.column_numbers(index, summaries, &mut run, other)? {
            self.each(index, &mut |value| run.take(value, other))?;
        }
        run.flush();
        Ok(())
    }

    /// The direct read: a reference to part of one Grid column with no spill
    /// in it, read slice by slice where the cells are. False, with nothing
    /// visited, for any other argument; `each` reads those.
    fn column_numbers(
        &self,
        index: usize,
        summaries: bool,
        run: &mut Run<'_>,
        other: &mut dyn FnMut(&Value),
    ) -> Result<bool, EngineError> {
        // R209: discovery reads through the same tracked range path as every
        // other consumer. Ordinary calculations retain their slice summaries.
        if self.eval.reads.is_some() {
            return Ok(false);
        }
        let mut node = self.arguments.get(index).ok_or(EngineError::OutOfRange)?;
        while let Node::Group(inner) = node {
            node = inner;
        }
        let Node::Reference(reference) = node else {
            return Ok(false);
        };
        let (doc, ctx) = (self.eval.doc, self.eval.ctx);
        let mut place = doc.place(reference, ctx);
        if let Place::Untyped(address, steps, range) = place {
            place = doc.retype(address, &steps, range);
        }
        let Place::Range(container, RangePart::Cells { .. }, area) = place else {
            return Ok(false);
        };
        let column = area.columns.0;
        if area.columns.1 != column || doc.calc.spills_meeting(&container, &area).next().is_some() {
            return Ok(false);
        }
        let Ok(Here::Value(Value::Grid(grid))) = doc.walk(&container) else {
            return Ok(false);
        };
        let mut failed = None;
        for (start, from, to, slice) in grid.column_slices(column, area.rows.0, area.rows.1) {
            let mut visit = |seen: Summarized<'_>| match seen {
                Summarized::Summary(summary) => run.summary(summary),
                Summarized::Cell(offset, slot) => match &slot.input {
                    // Plain numbers, the common case, join the run here.
                    Input::Value(Value::Literal(Literal::Number(number))) => run.push(*number),
                    Input::Value(value @ (Value::Empty | Value::Literal(_) | Value::Error(_))) => {
                        run.take(value, other)
                    }
                    _ if failed.is_some() => {}
                    _ => {
                        let at = container.clone().then(Step::Cell(start + offset, column));
                        match doc.slot_value(slot, &at) {
                            Ok(value) => run.take(&value, other),
                            Err(error) => failed = Some(error),
                        }
                    }
                },
            };
            if summaries {
                slice.summarized(from, to, &mut visit);
            } else {
                slice
                    .range(from, to)
                    .for_each(|(offset, slot)| visit(Summarized::Cell(offset, slot)));
            }
            if let Some(error) = failed {
                return Err(error);
            }
        }
        Ok(true)
    }
}
