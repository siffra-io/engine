//! R207: app-supplied inputs to one calculation, never a host clock or global RNG.
use crate::address::{Address, Root, Step};
use crate::calendar::{DAY_MS, MAX_DAY, MIN_DAY};
use crate::{Document, EngineError};

/// Wall-clock inputs and random seed frozen for one actual recalculation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecalcContext {
    /// UTC milliseconds since 1970-01-01, a finite whole millisecond.
    pub utc_millis: f64,
    /// Minutes east of UTC. The resulting local value carries no time zone.
    pub offset_minutes: i32,
    /// The seed for random functions such as `RAND()`.
    pub seed: u64,
}

impl RecalcContext {
    pub(crate) fn validate(self) -> Result<Self, EngineError> {
        let valid = |millis: f64| {
            millis.is_finite()
                && millis.trunc() == millis
                && millis >= MIN_DAY as f64 * DAY_MS
                && millis < (MAX_DAY + 1) as f64 * DAY_MS
        };
        if valid(self.utc_millis) && valid(self.local_millis()) {
            Ok(self)
        } else {
            Err(EngineError::OutOfRange)
        }
    }

    pub(crate) fn local_millis(self) -> f64 {
        self.utc_millis + f64::from(self.offset_minutes) * 60_000.0
    }

    pub(crate) fn bits(self, at: &Address, counter: u64) -> u64 {
        mix((self.seed ^ position(at)).wrapping_add(counter.wrapping_mul(0x9e3779b97f4a7c15)))
    }
}

impl Document {
    /// Queues inputs for the next new run; a paused run retains its own inputs.
    pub(crate) fn set_recalc_context(&mut self, context: Option<RecalcContext>) -> Result<(), EngineError> {
        self.calc.next_context = context.map(RecalcContext::validate).transpose()?;
        Ok(())
    }
}

// SplitMix64's published bijective finalizer, original integer arithmetic.
// Steele, Lea & Flood, OOPSLA 2014, https://doi.org/10.1145/2660193.2660195.
fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

/// Numeric ids and positions, with explicit tags: independent of host hashes,
/// pointers, key spelling, architecture and iteration order.
fn position(at: &Address) -> u64 {
    let (tag, id) = match at.root {
        Root::Block(id) => (1, id.0),
        Root::Name(id) => (2, u64::from(id.0)),
    };
    let mut state = mix(mix(tag) ^ id);
    for step in &at.path {
        let (tag, first, second) = match *step {
            Step::Key(id) => (3, id.0, 0),
            Step::Item(index) => (4, index, 0),
            Step::Element(row, column) => (5, row, column),
            Step::Cell(row, column) => (6, row, column),
            Step::Field(field, row) => (7, field.0, row),
        };
        state = mix(state ^ tag);
        state = mix(state ^ (u64::from(first) << 32) ^ u64::from(second));
    }
    state
}
