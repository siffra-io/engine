//! Entries under sections (R135): plain readers' entries, and adding or
//! taking out one entry while keeping the block graph's count.

use crate::address::Root;

use super::section::Level;
use super::{Filing, Graph, Id, PLAIN};

impl Graph {
    pub(super) fn reader_root(&self, id: Id) -> Root {
        self.who[id as usize].as_ref().expect("a reader").address().root
    }

    pub(super) fn file_plain(&mut self, id: Id, filings: &[Filing]) {
        let reader = self.reader_root(id);
        for spot in filings {
            match spot {
                Filing::Name(name) => {
                    self.names.entry(name.clone()).or_default().insert(id);
                }
                _ => self.put(spot, reader, id | PLAIN, true),
            }
        }
    }

    pub(super) fn unfile_plain(&mut self, id: Id, filings: &[Filing]) {
        let reader = self.reader_root(id);
        for spot in filings {
            match spot {
                Filing::Name(name) => {
                    if let Some(set) = self.names.get_mut(name) {
                        set.remove(&id);
                        if set.is_empty() {
                            self.names.remove(name);
                        }
                    }
                }
                _ => self.put(spot, reader, id | PLAIN, false),
            }
        }
    }

    /// Adds or takes out one entry under a spot, and keeps the block graph's
    /// count.
    pub(super) fn put(&mut self, spot: &Filing, reader: Root, entry: u32, add: bool) {
        let (Filing::Whole(at) | Filing::Area(at, ..)) = spot else {
            return;
        };
        let key = (at.root, reader);
        if add {
            let mut node = self.sections.entry(key).or_default();
            for step in &at.path {
                node = node.children.entry(*step).or_default();
            }
            match spot {
                Filing::Area(_, lane, rect) => node.add_area(*lane, rect, entry),
                _ => node.whole.push(entry),
            }
            *self.links.entry(at.root).or_default().entry(reader).or_default() += 1;
            return;
        }
        let Some(mut node) = self.sections.get_mut(&key) else {
            return;
        };
        for step in &at.path {
            let Some(child) = node.children.get_mut(step) else {
                return;
            };
            node = child;
        }
        match spot {
            Filing::Area(_, lane, rect) => node.remove_area(*lane, rect, entry),
            _ => node.remove_whole(entry),
        }
        // Prune what is left empty, deepest first.
        for depth in (0..at.path.len()).rev() {
            let Some(mut parent) = self.sections.get_mut(&key) else {
                break;
            };
            for step in &at.path[..depth] {
                parent = parent.children.get_mut(step).expect("on the path");
            }
            let step = at.path[depth];
            if parent.children.get(&step).is_some_and(Level::is_empty) {
                parent.children.remove(&step);
            } else {
                break;
            }
        }
        if self.sections.get(&key).is_some_and(Level::is_empty) {
            self.sections.remove(&key);
        }
        if let Some(readers) = self.links.get_mut(&at.root)
            && let Some(count) = readers.get_mut(&reader)
        {
            *count -= 1;
            if *count == 0 {
                readers.remove(&reader);
                if readers.is_empty() {
                    self.links.remove(&at.root);
                }
            }
        }
    }
}
