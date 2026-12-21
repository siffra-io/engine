//! Looking readers up (R45, R81, R135): what reads a slot, an area, or
//! anything inside them. Nothing changes while a lookup runs.

use crate::address::Address;

use super::section;
use super::{Graph, Id, Lane, PLAIN, Rect};

impl Graph {
    /// The readers an entry stands for that read `area` (all of them when
    /// `None`).
    pub(crate) fn expand(&self, entry: u32, area: Option<&Rect>, out: &mut Vec<Id>) {
        if entry & PLAIN != 0 {
            out.push(entry & !PLAIN);
            return;
        }
        let (group, pattern) = self.entries[entry as usize];
        if let Some(g) = &self.groups[group as usize] {
            g.readers(pattern as usize, area, out);
        }
    }

    /// Whether an entry stands for the same readers whatever cell it is
    /// asked for: a group's pattern read whole, or fixed along the group's
    /// direction, asked for a cell it holds. A plain reader's entry is
    /// itself.
    pub(crate) fn shared(&self, entry: u32, area: Option<&Rect>) -> bool {
        if entry & PLAIN != 0 {
            return false;
        }
        let (group, pattern) = self.entries[entry as usize];
        area.is_none()
            || self.groups[group as usize]
                .as_ref()
                .is_some_and(|g| g.fixed(pattern as usize))
    }

    /// Every reader of what changed at `at` (R45, R81): readers of `at`
    /// itself, of anything around it and of anything inside it, and the
    /// ranges at each level on the way that hold its position. `out` may
    /// get an id more than once.
    pub(crate) fn dependents(&self, at: &Address, out: &mut Vec<Id>) {
        self.hits(at, |entry, area| self.expand(entry, area, out));
    }

    /// Each entry `dependents` expands, with the area it is asked for:
    /// the cell for a range that holds `at`, None for all of its readers.
    pub(crate) fn hits(&self, at: &Address, mut hit: impl FnMut(u32, Option<&Rect>)) {
        let Some(readers) = self.links.get(&at.root) else {
            return;
        };
        let mut hits = Vec::new();
        for reader in readers.keys() {
            let Some(mut node) = self.sections.get(&(at.root, *reader)) else {
                continue;
            };
            let mut reached = true;
            for &step in &at.path {
                for &e in &node.whole {
                    hit(e, None);
                }
                if let Some((lane, row, column)) = section::position(step) {
                    let cell = Rect::cell(row, column);
                    hits.clear();
                    node.meeting(lane, &cell, &mut hits);
                    for &e in &hits {
                        hit(e, Some(&cell));
                    }
                }
                match node.children.get(&step) {
                    Some(child) => node = child,
                    None => {
                        reached = false;
                        break;
                    }
                }
            }
            if reached {
                hits.clear();
                node.everything(&mut hits);
                for &e in &hits {
                    hit(e, None);
                }
            }
        }
    }

    /// The readers of the whole value at `at` and of each value holding it:
    /// a change that reorders what is inside it, keeping each part (R42).
    pub(crate) fn readers_of_whole(&self, at: &Address, out: &mut Vec<Id>) {
        let Some(readers) = self.links.get(&at.root) else {
            return;
        };
        for reader in readers.keys() {
            let Some(mut node) = self.sections.get(&(at.root, *reader)) else {
                continue;
            };
            for &e in &node.whole {
                self.expand(e, None, out);
            }
            for step in &at.path {
                let Some(child) = node.children.get(step) else { break };
                node = child;
                for &e in &node.whole {
                    self.expand(e, None, out);
                }
            }
        }
    }

    /// The readers of any cell of a Grid in `area`: single cells, ranges
    /// that meet it, and readers inside its cells. Spills use it, since a
    /// spilled value isn't stored in the cells it is drawn over (R84).
    pub(crate) fn dependents_in_area(&self, container: &Address, area: &Rect, out: &mut Vec<Id>) {
        let Some(readers) = self.links.get(&container.root) else {
            return;
        };
        let mut hits = Vec::new();
        for reader in readers.keys() {
            let Some(mut node) = self.sections.get(&(container.root, *reader)) else {
                continue;
            };
            let mut reached = true;
            for step in &container.path {
                match node.children.get(step) {
                    Some(child) => node = child,
                    None => {
                        reached = false;
                        break;
                    }
                }
            }
            if !reached {
                continue;
            }
            hits.clear();
            node.meeting(Lane::Cell, area, &mut hits);
            for &e in &hits {
                self.expand(e, Some(area), out);
            }
            hits.clear();
            node.inside(Lane::Cell, area, &mut hits);
            for &e in &hits {
                self.expand(e, None, out);
            }
        }
    }

    /// Everything the graph holds about one block (or named item), as
    /// text: the sections it reads or is read in, and its readers. For tests
    /// that a change elsewhere leaves it as it was.
    #[cfg(test)]
    pub(crate) fn print_of(&self, root: crate::address::Root) -> String {
        let mut keys: Vec<_> = self
            .sections
            .keys()
            .filter(|(a, b)| *a == root || *b == root)
            .copied()
            .collect();
        keys.sort_by_key(|k| format!("{k:?}"));
        let mut out = String::new();
        for key in keys {
            out.push_str(&format!("{key:?} {:?}\n", self.sections[&key]));
        }
        for (who, id) in &self.ids {
            if who.address().root == root {
                out.push_str(&format!("{id} {who:?} group {}\n", self.of[*id as usize]));
            }
        }
        out
    }

    #[cfg(any(test, feature = "bench"))]
    /// How the graph is made up, for the scaling runner: readers, groups,
    /// grouped readers, block links and bytes of the sections.
    pub(crate) fn summary(&self) -> (usize, usize, usize, usize, usize) {
        let groups = self.groups.iter().flatten().count();
        let grouped = self.of.iter().filter(|&&g| g != super::NONE).count();
        let links = self.links.values().map(std::collections::BTreeMap::len).sum();
        let bytes = self.sections.values().map(section::Level::bytes).sum::<usize>()
            + self
                .groups
                .iter()
                .flatten()
                .map(|g| g.ids.capacity() * 4 + 128)
                .sum::<usize>()
            + self.who.capacity() * 48;
        (self.ids.len(), groups, grouped, links, bytes)
    }
}
