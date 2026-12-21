//! R80, R83: the calculation order. Each formula has a level above the
//! levels of the formulas it reads; a cycle's members share one, and the
//! cycle is found here, from the graph, before anything is calculated.
//!
//! The whole order is worked out when the graph is built. After that only
//! formulas filed since the last run, and what they reach, are ordered again:
//! a new formula's level is above every other, and the levels of what reads
//! it, and of what reads those, are raised in topological order. Strongly
//! connected groups are found on the way (Tarjan's algorithm, with an
//! explicit stack: chains can be long and the wasm stack is small).
//!
//! While ordering, a group's pattern that every member reads the same way (a
//! fixed range filled down, or a whole value) is one stand-in: each cell it
//! holds leads to the stand-in, and the stand-in to the members, worked out
//! once. Passing a stand-in adds no level, so every formula's level and
//! every cycle come out as without it. Stand-ins live only while one
//! ordering runs.

use std::collections::HashSet;

use crate::document::Document;
use crate::fast_hash::FastMap;
use crate::graph::{Dependent, Filing, Id, NONE};

/// The stand-ins of one ordering: ids from `first` up, past every reader's.
#[derive(Default)]
struct StandIns {
    first: Id,
    /// A shared entry's stand-in, or `NONE` where its members are listed as
    /// they are (one of them only inspects what it reads, R148).
    of: FastMap<u32, Id>,
    /// Each stand-in's members: formulas, sorted, each once.
    members: Vec<Vec<Id>>,
    level: Vec<u32>,
    /// Each visited node's successors, kept from the search for the levels.
    seen: FastMap<Id, Vec<Id>>,
    off: bool,
}

impl StandIns {
    fn is(&self, id: Id) -> bool {
        id >= self.first
    }
}

impl Document {
    /// The formulas that read a formula, each once.
    pub(crate) fn successors(&self, id: Id, out: &mut Vec<Id>) {
        out.clear();
        let graph = &self.calc.graph;
        let Some(Dependent::Formula(at)) = graph.who(id) else {
            return;
        };
        self.value_readers(at, out);
        out.retain(|&d| matches!(graph.who(d), Some(Dependent::Formula(_))));
        out.sort_unstable();
        out.dedup();
    }

    /// Orders what was filed since the last run (R83).
    pub(crate) fn order(&mut self) {
        let fresh = std::mem::take(&mut self.calc.marks.fresh);
        if fresh.is_empty() {
            return;
        }
        if self.calc.marks.top > u32::MAX / 2 {
            self.order_all();
            return;
        }
        let graph = &self.calc.graph;
        let mut seen = HashSet::new();
        let starts: Vec<Id> = fresh
            .into_iter()
            .filter(|&id| matches!(graph.who(id), Some(Dependent::Formula(_))) && seen.insert(id))
            .collect();
        let level = self.calc.marks.top + 1;
        for &id in &starts {
            self.calc.marks.level[id as usize] = level;
        }
        self.calc.marks.top = level;
        self.reorder(&starts);
    }

    /// Orders every formula afresh (a rebuilt graph).
    pub(crate) fn order_all(&mut self) {
        let graph = &self.calc.graph;
        let all: Vec<Id> = (0..graph.capacity() as Id)
            .filter(|&id| matches!(graph.who(id), Some(Dependent::Formula(_))))
            .collect();
        let marks = &mut self.calc.marks;
        marks.fresh.clear();
        marks.top = 0;
        marks.grow(graph.capacity());
        for cycle in 0..marks.cycles.len() as u32 {
            if !marks.cycles[cycle as usize].is_empty() {
                marks.undo_cycle(cycle);
            }
        }
        for &id in &all {
            marks.level[id as usize] = 0;
        }
        self.reorder(&all);
    }

    /// What a formula's level must be above while ordering: its readers,
    /// with a stand-in in place of each shared entry's members; or a
    /// stand-in's members.
    fn ordered_successors(&self, id: Id, out: &mut Vec<Id>, stand: &mut StandIns) {
        out.clear();
        if stand.is(id) {
            out.extend_from_slice(&stand.members[(id - stand.first) as usize]);
            return;
        }
        if stand.off {
            return self.successors(id, out);
        }
        let graph = &self.calc.graph;
        let Some(Dependent::Formula(at)) = graph.who(id) else {
            return;
        };
        let inspecting = &self.calc.inspecting;
        let mut shared = Vec::new();
        graph.hits(at, |entry, area| {
            if !graph.shared(entry, area) {
                return graph.expand(entry, area, out);
            }
            let next = stand.first + stand.members.len() as Id;
            let standing = *stand.of.entry(entry).or_insert_with(|| {
                let mut members = Vec::new();
                graph.expand(entry, None, &mut members);
                members.retain(|&d| matches!(graph.who(d), Some(Dependent::Formula(_))));
                if members
                    .iter()
                    .any(|&d| graph.who(d).is_some_and(|who| inspecting.contains(who.address())))
                {
                    return NONE;
                }
                members.sort_unstable();
                members.dedup();
                stand.members.push(members);
                stand.level.push(0);
                next
            });
            if standing == NONE {
                graph.expand(entry, area, out);
            } else {
                shared.push(standing);
            }
        });
        if !inspecting.is_empty() {
            self.retain_value_readers(&Filing::point(at.clone()), out);
        }
        out.retain(|&d| matches!(graph.who(d), Some(Dependent::Formula(_))));
        out.sort_unstable();
        out.dedup();
        shared.sort_unstable();
        shared.dedup();
        out.extend(shared);
    }

    /// Finds the cycles among what `starts` reach and raises levels so each
    /// formula is above what it reads.
    fn reorder(&mut self, starts: &[Id]) {
        let mut stand = StandIns {
            first: self.calc.graph.capacity() as Id,
            #[cfg(test)]
            off: self.calc.no_stand_ins,
            ..StandIns::default()
        };
        let mut visits = std::mem::take(&mut self.calc.marks.visits);
        let components = self.components(starts, &mut visits, &mut stand);
        // Stand-ins leave nothing behind.
        visits.truncate(stand.first as usize);
        self.calc.marks.visits = visits;
        let marks = &mut self.calc.marks;
        for component in &components {
            for &m in component.iter().filter(|&&m| !stand.is(m)) {
                let cycle = marks.cycle[m as usize];
                if cycle != NONE {
                    marks.undo_cycle(cycle);
                }
            }
        }
        // Tarjan gives each group after the groups that read it: reversed,
        // each group comes before its readers.
        for component in components.into_iter().rev() {
            let first = component[0];
            let mut next = stand.seen.remove(&first).unwrap_or_default();
            let looped = component.len() > 1 || next.contains(&first);
            let marks = &mut self.calc.marks;
            let level_of = |m: Id, marks: &crate::calc_marks::Marks, stand: &StandIns| {
                if stand.is(m) {
                    stand.level[(m - stand.first) as usize]
                } else {
                    marks.level[m as usize]
                }
            };
            let level = component.iter().map(|&m| level_of(m, marks, &stand)).max().unwrap_or(0);
            let mut real = Vec::with_capacity(component.len());
            for &m in &component {
                if stand.is(m) {
                    stand.level[(m - stand.first) as usize] = level;
                } else {
                    if marks.level[m as usize] != level && marks.is_dirty(m) {
                        marks.queue.push(m);
                    }
                    marks.level[m as usize] = level;
                    real.push(m);
                }
            }
            if !real.is_empty() {
                marks.top = marks.top.max(level);
            }
            let members = if looped {
                let cycle_first = real[0];
                marks.add_cycle(real);
                Some(marks.cycle[cycle_first as usize])
            } else {
                None
            };
            let inside: HashSet<Id> = if looped {
                component.iter().copied().filter(|&m| stand.is(m)).collect()
            } else {
                HashSet::new()
            };
            for (k, &m) in component.iter().enumerate() {
                if k > 0 {
                    next = stand.seen.remove(&m).unwrap_or_default();
                }
                // A lone stand-in passes its level on as it is: its level
                // is already one above what it is read from. In a cycle, it
                // is read from members at the cycle's level.
                let step = u32::from(!stand.is(m) || looped);
                let marks = &mut self.calc.marks;
                for &s in &next {
                    if stand.is(s) {
                        if !inside.contains(&s) {
                            let at = (s - stand.first) as usize;
                            stand.level[at] = stand.level[at].max(level + step);
                        }
                        continue;
                    }
                    if members.is_some_and(|c| marks.cycle[s as usize] == c) {
                        continue;
                    }
                    let raised = marks.level[s as usize].max(level + step);
                    if raised != marks.level[s as usize] && marks.is_dirty(s) {
                        marks.queue.push(s);
                    }
                    marks.level[s as usize] = raised;
                }
            }
        }
    }

    /// Strongly connected groups of what `starts` reach, each after every
    /// group that reads it. No recursion. The visit marks are arrays by id,
    /// kept between calls and cleared after each, so a call costs what it
    /// visits.
    fn components(&self, starts: &[Id], visits: &mut Visits, stand: &mut StandIns) -> Vec<Vec<Id>> {
        visits.grow(self.calc.graph.capacity());
        let mut stack: Vec<Id> = Vec::new();
        let mut groups = Vec::new();
        let mut next = 0u32;
        let mut calls: Vec<(Id, Vec<Id>, usize)> = Vec::new();
        let visit = |id: Id,
                     visits: &mut Visits,
                     stack: &mut Vec<Id>,
                     calls: &mut Vec<(Id, Vec<Id>, usize)>,
                     next: &mut u32,
                     stand: &mut StandIns| {
            visits.grow(id as usize + 1);
            visits.index[id as usize] = *next;
            visits.low[id as usize] = *next;
            *next += 1;
            stack.push(id);
            visits.on_stack[id as usize] = true;
            let mut successors = Vec::new();
            self.ordered_successors(id, &mut successors, stand);
            calls.push((id, successors, 0));
        };
        for &start in starts {
            if visits.index[start as usize] != NONE {
                continue;
            }
            visit(start, visits, &mut stack, &mut calls, &mut next, stand);
            while let Some(frame) = calls.last_mut() {
                let node = frame.0;
                let ahead = frame.1.get(frame.2).copied();
                if let Some(other) = ahead {
                    frame.2 += 1;
                    if visits.index.get(other as usize).is_none_or(|&index| index == NONE) {
                        visit(other, visits, &mut stack, &mut calls, &mut next, stand);
                    } else if visits.on_stack[other as usize] {
                        let low = visits.low[node as usize].min(visits.index[other as usize]);
                        visits.low[node as usize] = low;
                    }
                    continue;
                }
                if let Some((_, successors, _)) = calls.pop() {
                    stand.seen.insert(node, successors);
                }
                let low = visits.low[node as usize];
                if let Some(&(parent, _, _)) = calls.last() {
                    visits.low[parent as usize] = visits.low[parent as usize].min(low);
                }
                if low == visits.index[node as usize] {
                    let mut group = Vec::new();
                    while let Some(member) = stack.pop() {
                        visits.on_stack[member as usize] = false;
                        group.push(member);
                        if member == node {
                            break;
                        }
                    }
                    groups.push(group);
                }
            }
        }
        for &id in groups.iter().flatten() {
            visits.index[id as usize] = NONE;
        }
        groups
    }
}

/// Tarjan's marks by id, `NONE` when not visited.
#[derive(Clone, Debug, Default)]
pub(crate) struct Visits {
    index: Vec<u32>,
    low: Vec<u32>,
    on_stack: Vec<bool>,
}

impl Visits {
    fn grow(&mut self, size: usize) {
        if self.index.len() < size {
            self.index.resize(size, NONE);
            self.low.resize(size, 0);
            self.on_stack.resize(size, false);
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.index.len()
    }

    /// Drops the marks past `size`: the stand-ins'.
    fn truncate(&mut self, size: usize) {
        self.index.truncate(size);
        self.low.truncate(size);
        self.on_stack.truncate(size);
    }
}
