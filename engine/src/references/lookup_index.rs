//! R171: an index for repeated exact lookups. When two lookups in
//! one recalculation run search the same column of a Grid range or a Table
//! field, the run builds an index of that column: each value's first and last
//! position. Later exact lookups there answer from it instead of scanning.
//!
//! The index is derived and per document: it lives only while a run lasts,
//! never in history or the wire format. Evaluation only reads it (R131); a
//! lookup that finds none asks for one, and the run builds it between
//! formulas. A result written inside an indexed container drops its indexes,
//! and every run starts and ends with none, so an edit, an insert, a delete or
//! a sort never meets an old index.
//!
//! R247: one lookup given many keys can't wait for the run, so it makes an index of
//! its own (`OwnIndex`), which ends with the call.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use crate::address::{Address, Step};
use crate::case::fold;
use crate::document::Document;
use crate::error::EngineError;
use crate::positions::{Positional, Track};
use crate::value::{Literal, Value};

/// The smallest column worth an index: shorter ones are scanned.
const SMALLEST: u32 = 32;

/// Which column an index covers: a Grid column's rows, or a Table field's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct IndexKey {
    pub(crate) container: Address,
    pub(crate) table: bool,
    /// The Grid column, or the Table field's id.
    pub(crate) column: u32,
    pub(crate) top: u32,
    pub(crate) rows: u32,
    /// Every position of each value, for conditional aggregates, rather
    /// than the first and last for lookups.
    pub(crate) every: bool,
}

impl IndexKey {
    pub(crate) fn worth_it(&self) -> bool {
        self.rows >= SMALLEST
    }
}

/// A value as an index holds it: typed, text folded (R87, R136).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Hashed {
    Number(u64),
    Date(u64),
    Time(u64),
    DateTime(u64),
    Duration(u64),
    Text(String),
    Boolean(bool),
}

impl Hashed {
    pub(crate) fn of(literal: &Literal) -> Hashed {
        // 0 and -0 are the same number.
        let bits = |n: f64| if n == 0.0 { 0 } else { n.to_bits() };
        match literal {
            Literal::Number(n) => Hashed::Number(bits(*n)),
            Literal::Date(n) => Hashed::Date(bits(*n)),
            Literal::Time(n) => Hashed::Time(bits(*n)),
            Literal::DateTime(n) => Hashed::DateTime(bits(*n)),
            Literal::Duration(n) => Hashed::Duration(bits(*n)),
            Literal::Text(text) => Hashed::Text(fold(text)),
            Literal::Boolean(b) => Hashed::Boolean(*b),
        }
    }
}

/// Each value's first and last position in the column, from 0; or, for a
/// key with `every`, all of its positions in order.
#[derive(Clone, Debug, Default)]
pub(crate) struct Index {
    places: HashMap<Hashed, (u32, u32)>,
    every: HashMap<Hashed, Vec<u32>>,
    /// The first position holding something other than a literal: an error
    /// or a nested value.
    first_other: Option<u32>,
}

impl Index {
    fn of(positions: &Positional<'_>, line: Track, every: bool) -> Result<Index, EngineError> {
        let mut index = Index::default();
        positions.scan(line, false, &mut |at, value| {
            let at = at as u32;
            match value {
                Value::Literal(literal) if every => {
                    index.every.entry(Hashed::of(literal)).or_default().push(at);
                }
                Value::Literal(literal) => {
                    index
                        .places
                        .entry(Hashed::of(literal))
                        .and_modify(|place| place.1 = at)
                        .or_insert((at, at));
                }
                _ => {
                    index.first_other.get_or_insert(at);
                }
            }
            std::ops::ControlFlow::Continue(())
        })?;
        Ok(index)
    }

    pub(crate) fn find(&self, key: &Literal) -> Option<(u32, u32)> {
        self.places.get(&Hashed::of(key)).copied()
    }

    /// The first position holding an error or a nested value, if any.
    pub(crate) fn first_other(&self) -> Option<u32> {
        self.first_other
    }

    /// Every position of a value, in order.
    pub(crate) fn all(&self, key: &Literal) -> &[u32] {
        self.every.get(&Hashed::of(key)).map_or(&[], Vec::as_slice)
    }
}

/// How many times over the exact searches of one call read a line before the
/// call makes an index of it. Making one costs about as much as reading the
/// line this often, so a call with few keys, or keys found early, never pays
/// more than twice for its searches.
const READS_FIRST: usize = 4;

/// The index one call makes of the line it searches, for the rest of its
/// keys.
#[derive(Default)]
pub(crate) struct OwnIndex {
    /// The line searched, and the positions read in it so far.
    line: Cell<Option<Track>>,
    read: Cell<usize>,
    index: RefCell<Option<OwnMade>>,
}

/// What came of making an index.
enum OwnMade {
    Index(Box<Index>),
    /// The line can't be read whole: its searches go on one by one, as each
    /// may stop before what can't be read.
    Unreadable,
}

impl OwnIndex {
    /// Counts the positions an exact search of a line read.
    pub(crate) fn count(&self, line: Track, read: usize) {
        if self.line.get() != Some(line) {
            if self.line.get().is_some() {
                return;
            }
            self.line.set(Some(line));
        }
        self.read.set(self.read.get().saturating_add(read));
    }

    /// The first and last position of `key` in the line, if any; or None when
    /// there is no index to ask, as not enough was read to be worth one.
    pub(crate) fn find(&self, positions: &Positional<'_>, line: Track, key: &Literal) -> Option<Option<(u32, u32)>> {
        let length = positions.len(line);
        if self.line.get() != Some(line)
            || length < SMALLEST as usize
            || self.read.get() / READS_FIRST < length
            || positions.notes_reads()
        {
            return None;
        }
        let mut index = self.index.borrow_mut();
        let made = index.get_or_insert_with(|| match Index::of(positions, line, false) {
            Ok(index) => OwnMade::Index(Box::new(index)),
            Err(_) => OwnMade::Unreadable,
        });
        match made {
            OwnMade::Index(index) => Some(index.find(key)),
            OwnMade::Unreadable => None,
        }
    }
}

/// The indexes of the run under way, and the columns asked for once.
#[derive(Clone, Debug, Default)]
pub(crate) struct Indexes {
    built: HashMap<IndexKey, Index>,
    asked: HashSet<IndexKey>,
    /// Tests turn indexes off to compare with plain scans.
    #[cfg(test)]
    pub(crate) off: bool,
    /// How many indexes were built, ever: tests see that one was used.
    #[cfg(test)]
    pub(crate) made: usize,
}

impl Indexes {
    pub(crate) fn get(&self, key: &IndexKey) -> Option<&Index> {
        self.built.get(key)
    }

    #[cfg(test)]
    pub(crate) fn get_any(&self) -> Option<&Index> {
        self.built.values().next()
    }

    /// Forgets everything: a run starts or ends.
    pub(crate) fn clear(&mut self) {
        self.built.clear();
        self.asked.clear();
    }

    /// Drops the indexes a result written at `at` may change: those of the
    /// column it is in, or all of its container's when it spills or spilled
    /// (a spill can land in another column), or all under it.
    pub(crate) fn written(&mut self, at: &Address, spilled: bool) {
        if self.built.is_empty() {
            return;
        }
        self.built.retain(|key, _| {
            let container = &key.container.path;
            if key.container.root != at.root || !(at.path.starts_with(container) || container.starts_with(&at.path)) {
                return true;
            }
            if spilled || at.path.len() <= container.len() {
                return false;
            }
            match at.path[container.len()] {
                Step::Cell(row, column) if !key.table => {
                    column != key.column || row < key.top || row - key.top >= key.rows
                }
                Step::Field(field, _) if key.table => field.0 != key.column,
                _ => false,
            }
        });
    }
}

impl Document {
    /// Builds the indexes asked for a second time in this run.
    pub(crate) fn want_indexes(&mut self, wants: Vec<IndexKey>) {
        #[cfg(test)]
        if self.calc.indexes.off {
            return;
        }
        for key in wants {
            if self.calc.indexes.built.contains_key(&key) {
                continue;
            }
            if self.calc.indexes.asked.insert(key.clone()) {
                continue;
            }
            if let Some(index) = self.build_index(&key) {
                self.calc.indexes.built.insert(key, index);
                #[cfg(test)]
                {
                    self.calc.indexes.made += 1;
                }
            }
        }
    }

    fn build_index(&self, key: &IndexKey) -> Option<Index> {
        let positions = Positional::column_of(self, key)?;
        Index::of(&positions, Track::Column(0), key.every).ok()
    }
}
