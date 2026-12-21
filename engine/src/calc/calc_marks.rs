//! R80, R83, R90: the recalculation state of every reader, kept apart from
//! the graph in arrays by reader id: whether it waits to be recalculated
//! (its stale mark), its level in the calculation order, and the cycle it is
//! in. The graph is only read while a recalculation runs.
//!
//! Levels: a formula's level is above the level of every formula it reads,
//! except inside a cycle, whose members share one. A run takes the marked
//! formulas lowest level first. A formula filed since the last run gets a
//! level above every other, and what it reaches is ordered again from it
//! (`calc_order.rs`).

use crate::graph::{Id, NONE};

#[derive(Clone, Debug, Default)]
pub(crate) struct Marks {
    dirty: Vec<bool>,
    count: usize,
    /// Readers marked since the run last took them.
    pub(crate) queue: Vec<Id>,
    pub(crate) level: Vec<u32>,
    /// The highest level given so far.
    pub(crate) top: u32,
    /// Each formula's cycle, or `NONE`.
    pub(crate) cycle: Vec<u32>,
    pub(crate) cycles: Vec<Vec<Id>>,
    free_cycles: Vec<u32>,
    /// Formulas filed since the last run: what they reach is ordered again.
    pub(crate) fresh: Vec<Id>,
    /// Set when a mark was not followed to the readers after it: what a
    /// formula reads changed and it waits, but its readers aren't marked
    /// yet (they are only once its value is known to change).
    pub(crate) partial: bool,
    /// While a run settles a formula: its level and cycle. A reader marked
    /// meanwhile at or below that level is raised above it.
    pub(crate) now: Option<(u32, u32)>,
    /// Set while a run that began with every reader marked has raised no
    /// level: each reader of a formula then already waits, above it, so
    /// settling a result needs to mark no reader (a full calculation).
    pub(crate) whole: bool,
    /// Scratch marks for ordering (`calc_order.rs`).
    pub(crate) visits: crate::calc_order::Visits,
}

impl Marks {
    pub(crate) fn grow(&mut self, size: usize) {
        if self.dirty.len() < size {
            self.dirty.resize(size, false);
            self.level.resize(size, 0);
            self.cycle.resize(size, NONE);
        }
    }

    pub(crate) fn is_dirty(&self, id: Id) -> bool {
        self.dirty.get(id as usize).copied().unwrap_or(false)
    }

    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// Marks a reader stale. Answers whether it is newly marked.
    pub(crate) fn mark(&mut self, id: Id) -> bool {
        self.grow(id as usize + 1);
        let i = id as usize;
        let mut raised = false;
        if let Some((level, cycle)) = self.now
            && self.level[i] <= level
            && (cycle == NONE || self.cycle[i] != cycle)
        {
            self.level[i] = level + 1;
            self.top = self.top.max(level + 1);
            raised = true;
            self.whole = false;
        }
        if !self.dirty[i] {
            self.dirty[i] = true;
            self.count += 1;
            self.queue.push(id);
            return true;
        }
        if raised {
            self.queue.push(id);
        }
        false
    }

    pub(crate) fn clear(&mut self, id: Id) {
        if let Some(d) = self.dirty.get_mut(id as usize)
            && *d
        {
            *d = false;
            self.count -= 1;
        }
    }

    /// A reader left the graph: its id may be given to another. Answers the
    /// other members of a cycle it was in, which is undone.
    pub(crate) fn forget(&mut self, id: Id) -> Vec<Id> {
        self.clear(id);
        let i = id as usize;
        if i >= self.level.len() {
            return Vec::new();
        }
        self.level[i] = 0;
        let cycle = self.cycle[i];
        if cycle == NONE {
            return Vec::new();
        }
        let members = self.undo_cycle(cycle);
        members.into_iter().filter(|&m| m != id).collect()
    }

    /// Takes a cycle apart: its members are in none. Answers them.
    pub(crate) fn undo_cycle(&mut self, cycle: u32) -> Vec<Id> {
        let members = std::mem::take(&mut self.cycles[cycle as usize]);
        for &m in &members {
            self.cycle[m as usize] = NONE;
        }
        self.free_cycles.push(cycle);
        members
    }

    #[cfg(test)]
    pub(crate) fn visits_len(&self) -> usize {
        self.visits.len()
    }

    pub(crate) fn add_cycle(&mut self, members: Vec<Id>) {
        let index = match self.free_cycles.pop() {
            Some(i) => i,
            None => {
                self.cycles.push(Vec::new());
                self.cycles.len() as u32 - 1
            }
        };
        for &m in &members {
            self.cycle[m as usize] = index;
        }
        self.cycles[index as usize] = members;
    }

    pub(crate) fn cycle_of(&self, id: Id) -> Option<&[Id]> {
        let cycle = *self.cycle.get(id as usize)?;
        (cycle != NONE).then(|| self.cycles[cycle as usize].as_slice())
    }

    /// Every marked reader.
    pub(crate) fn marked(&self) -> Vec<Id> {
        (0..self.dirty.len() as Id)
            .filter(|&id| self.dirty[id as usize])
            .collect()
    }
}
