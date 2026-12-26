//! R80, R81, R45: the dependency graph. It is kept in memory only and maps
//! what is read to the formulas and validation checks that read it.
//!
//! Two levels. The block graph has one link per pair of blocks (or named
//! items) with a count: "Sales is read by Report". Under each link is a
//! section: the readers one block has in the other (or in itself), kept as a
//! small tree that follows the value's path (`section`):
//!
//! - A reference to a whole value, or to an Object's key, is filed in the
//!   "whole" list at its level (R45). A key that doesn't exist yet is filed
//!   the same way, so its readers wake when it is added.
//! - A range or a cell of a Grid, an Array or a Table is filed in that
//!   level's index: by column, sorted row ranges (R81). Whole columns are
//!   one range; ranges wider than 64 columns go in one list of their own.
//! - A List's items are rows of one column, filed the same way (R81). The
//!   brief proposed filing all of a List under its "whole"; today's tests
//!   (R81) file items by position, so that stays.
//! - An unresolved name is filed under its name (R55).
//!
//! Formulas filled down a column or across a row of a Grid are kept as one
//! group (`groups`): each reference is one pattern, filed once. A lone
//! formula is filed plainly, one entry per reference.
//!
//! Every reader has a 4-byte id. Entries hold ids, not addresses, and there
//! is no map from a reader to its entries: to take a plain reader out, its
//! own references are read again (the formula it was filed with is kept).
//! Recalculation state is kept apart, in arrays by id (`calc.rs`); the graph
//! doesn't change while it is read.

mod column;
mod entries;
mod filing;
mod grouping;
pub(crate) mod groups;
mod lookup;
mod section;
#[cfg(test)]
pub(crate) use section::WIDE;
pub(crate) mod shift;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::address::{Address, Root, Step};
use crate::formula::Formula;

use groups::Group;
pub(crate) use section::Lane;
use section::Level;

/// A reader's id. Ids are reused once their reader leaves.
pub(crate) type Id = u32;

/// No id, no group.
pub(crate) const NONE: u32 = u32::MAX;

/// Marks an entry that is a plain reader's id rather than a group's pattern.
const PLAIN: u32 = 1 << 31;

/// Who reads: a formula slot, or a slot whose validation is checked (R66).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Dependent {
    Formula(Address),
    Check(Address),
}

impl Dependent {
    pub(crate) fn address(&self) -> &Address {
        match self {
            Dependent::Formula(at) | Dependent::Check(at) => at,
        }
    }
}

/// A rectangle of positions in a container, both ends included: rows, then
/// columns. A List's items are column 0; a Table's columns are field ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rect {
    pub rows: (u32, u32),
    pub columns: (u32, u32),
}

impl Rect {
    pub fn contains(&self, row: u32, column: u32) -> bool {
        (self.rows.0..=self.rows.1).contains(&row) && (self.columns.0..=self.columns.1).contains(&column)
    }

    pub fn meets(&self, other: &Rect) -> bool {
        self.rows.0 <= other.rows.1
            && other.rows.0 <= self.rows.1
            && self.columns.0 <= other.columns.1
            && other.columns.0 <= self.columns.1
    }

    fn cell(row: u32, column: u32) -> Rect {
        Rect {
            rows: (row, row),
            columns: (column, column),
        }
    }
}

/// Where one reference is filed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Filing {
    /// The whole value at the address (or a part of a List in it).
    Whole(Address),
    /// Positions of one kind in the value at the address: a Grid's cells,
    /// an Array's elements, a Table's cells or a List's items.
    Area(Address, Lane, Rect),
    /// An unresolved name, case-folded (R55).
    Name(String),
}

impl Filing {
    /// A slot (or a whole value) a reference points at.
    pub(crate) fn point(at: Address) -> Filing {
        match at.path.last().copied().and_then(section::position) {
            Some((lane, row, column)) => {
                let mut container = at;
                container.path.pop();
                Filing::Area(container, lane, Rect::cell(row, column))
            }
            None => Filing::Whole(at),
        }
    }

    /// A range of positions of one kind in the value at `container`. A
    /// List's items are rows of column 0.
    pub(crate) fn range(container: Address, lane: Lane, area: Rect) -> Filing {
        let area = if lane == Lane::Item {
            Rect {
                columns: (0, 0),
                ..area
            }
        } else {
            area
        };
        Filing::Area(container, lane, area)
    }
}

/// What a reader was filed with, to read its references again when it
/// leaves.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    Formula(Formula),
    /// A check's filings, kept as they are: checks are few.
    Check(Vec<Filing>),
}

/// A neighbour a new formula could group with: its id, the distance, and,
/// when it is a lone formula, what it reads.
pub(crate) struct Near {
    pub(crate) id: Id,
    pub(crate) distance: u32,
    pub(crate) filings: Option<Vec<Filing>>,
}

/// The formulas closest to a cell in a Grid: above, below, left, right.
pub(crate) type Neighbours = [Option<Near>; 4];

/// The graph (R80). Nothing in it is ever saved.
#[derive(Clone, Debug, Default)]
pub(crate) struct Graph {
    who: Vec<Option<Dependent>>,
    ids: BTreeMap<Dependent, Id>,
    free: Vec<Id>,
    sources: Vec<Option<Source>>,
    /// Each reader's group, or `NONE`.
    of: Vec<u32>,
    /// By (what is read, who reads it).
    sections: HashMap<(Root, Root), Level>,
    /// The block graph: for each block, the blocks reading it and how many
    /// entries each has.
    links: HashMap<Root, BTreeMap<Root, u32>>,
    names: BTreeMap<String, BTreeSet<Id>>,
    groups: Vec<Option<Group>>,
    free_groups: Vec<u32>,
    /// A group entry's group and pattern.
    entries: Vec<(u32, u32)>,
    free_entries: Vec<u32>,
}

/// A formula in a Grid cell: the Grid and the cell.
fn grid_cell(who: &Dependent) -> Option<(Address, u32, u32)> {
    let Dependent::Formula(at) = who else { return None };
    let (Step::Cell(row, column), grid) = at.path.split_last()? else {
        return None;
    };
    Some((
        Address {
            root: at.root,
            path: grid.to_vec(),
        },
        *row,
        *column,
    ))
}

fn groupable(filings: &[Filing]) -> bool {
    !filings.is_empty() && !filings.iter().any(|s| matches!(s, Filing::Name(_)))
}

impl Graph {
    pub(crate) fn id(&self, who: &Dependent) -> Option<Id> {
        self.ids.get(who).copied()
    }

    pub(crate) fn who(&self, id: Id) -> Option<&Dependent> {
        self.who.get(id as usize)?.as_ref()
    }

    pub(crate) fn source(&self, id: Id) -> Option<&Source> {
        self.sources.get(id as usize)?.as_ref()
    }

    /// How many readers are filed.
    pub(crate) fn live(&self) -> usize {
        self.who.len() - self.free.len()
    }

    /// One more than the largest id: the size arrays by id need.
    pub(crate) fn capacity(&self) -> usize {
        self.who.len()
    }

    pub(crate) fn grouped(&self, id: Id) -> bool {
        self.of.get(id as usize).is_some_and(|&g| g != NONE)
    }

    fn allocate(&mut self, who: Dependent, source: Source) -> Id {
        let id = self.free.pop().unwrap_or_else(|| {
            self.who.push(None);
            self.sources.push(None);
            self.of.push(NONE);
            self.who.len() as Id - 1
        });
        self.ids.insert(who.clone(), id);
        self.who[id as usize] = Some(who);
        self.sources[id as usize] = Some(source);
        self.of[id as usize] = NONE;
        id
    }

    /// Takes a reader out. A plain reader's entries are found from `filings`,
    /// what it reads now; a grouped reader leaves its group.
    pub(crate) fn unfile(&mut self, id: Id, filings: &[Filing]) {
        let group = self.of[id as usize];
        if group != NONE {
            self.leave(group, id);
        } else {
            self.unfile_plain(id, filings);
        }
        if let Some(who) = self.who[id as usize].take() {
            self.ids.remove(&who);
        }
        self.sources[id as usize] = None;
        self.of[id as usize] = NONE;
        self.free.push(id);
    }

    /// The entries of readers filed alone: a random test counts them against
    /// what the readers read.
    #[cfg(test)]
    pub(crate) fn plain_entries(&self) -> usize {
        self.sections.values().map(section::Level::plain_entries).sum()
    }

    /// Every reader whose own slot is at or inside `at`.
    pub(crate) fn filed_within(&self, at: &Address) -> Vec<Id> {
        let mut found = Vec::new();
        for start in [Dependent::Formula(at.clone()), Dependent::Check(at.clone())] {
            let same_kind = |d: &Dependent| std::mem::discriminant(d) == std::mem::discriminant(&start);
            found.extend(
                self.ids
                    .range(start.clone()..)
                    .take_while(|(who, _)| same_kind(who) && at.covers(who.address()))
                    .map(|(_, &id)| id),
            );
        }
        found
    }

    /// The readers waiting for an unresolved name, case-folded.
    pub(crate) fn waiting_for(&self, folded: &str) -> Vec<Id> {
        self.names
            .get(folded)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default()
    }
}
