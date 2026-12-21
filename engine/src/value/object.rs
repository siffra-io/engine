//! R20, R27: Object, text keys to slots.

use crate::error::EngineError;
use crate::names::check_key;
use crate::shared::Text;
use crate::slot::{Slot, check_nested};

/// Text keys to slots (R20). Keys use letters, digits and `_`, and can't start
/// with a digit. They keep the order they were added in, and ignore case: a key
/// in another spelling is the same key, and keeps its first spelling (R27). An
/// Object is one level deep plus its deepest content (R90).
#[derive(Clone, Debug)]
pub struct Object {
    entries: Vec<(Text, Slot)>,
    depth: usize,
}

/// The same as `Object::new()`: an empty Object is one level deep (R90).
impl Default for Object {
    fn default() -> Object {
        Object::new()
    }
}

impl Object {
    pub fn new() -> Object {
        Object {
            entries: Vec::new(),
            depth: 1,
        }
    }

    /// Sets a property and hands back the old record (R31). A key that isn't
    /// plain answers `invalid_name` (R20), a Grid `grid_not_allowed` (R21), and
    /// a slot past the depth limit `too_deep` (R22, R90). A key in another
    /// spelling writes to the existing key, which keeps its spelling (R27).
    pub fn set(&mut self, key: &str, slot: Slot) -> Result<Option<Slot>, EngineError> {
        check_nested(&slot)?;
        self.insert(key, slot)
    }

    /// Sets a property without the Grid check. Only a block uses this, for its
    /// `data` property (R21).
    pub(crate) fn insert(&mut self, key: &str, slot: Slot) -> Result<Option<Slot>, EngineError> {
        check_key(key)?;
        let depth = slot.depth() + 1;
        let old = match self.position(key) {
            Some(at) => Some(std::mem::replace(&mut self.entries[at].1, slot)),
            None => {
                self.entries.push((Text::from(key), slot));
                None
            }
        };
        if old.is_some() {
            self.recount_depth();
        } else {
            self.depth = self.depth.max(depth);
        }
        Ok(old)
    }

    /// Reads a property. Keys ignore case (R27).
    pub fn get(&self, key: &str) -> Option<&Slot> {
        self.position(key).map(|at| &self.entries[at].1)
    }

    /// Removes a property and hands back its whole record (R31). Keys ignore
    /// case (R27).
    pub fn remove(&mut self, key: &str) -> Option<Slot> {
        let at = self.position(key)?;
        let (_, old) = self.entries.remove(at);
        self.recount_depth();
        Some(old)
    }

    /// Changes a property's record in place, then recounts the depth (R90).
    /// `None` when the Object doesn't have the key.
    pub(crate) fn update<R>(&mut self, key: &str, change: impl FnOnce(&mut Slot) -> R) -> Option<R> {
        let at = self.position(key)?;
        let result = change(&mut self.entries[at].1);
        self.recount_depth();
        Some(result)
    }

    /// Where a key sits among the keys and how this Object spells it (R27),
    /// if it has it. An undo record keeps both, so a key removed and put back
    /// returns to its place with its spelling (step 8).
    pub(crate) fn place(&self, key: &str) -> Option<(usize, Text)> {
        self.position(key).map(|at| (at, self.entries[at].0.clone()))
    }

    /// Puts a key back at its place with its spelling, as an undo record
    /// held it (step 8). The record was made from a valid document, so
    /// nothing is checked here.
    pub(crate) fn insert_at(&mut self, at: usize, key: &Text, slot: Slot) {
        let at = at.min(self.entries.len());
        self.entries.insert(at, (key.clone(), slot));
        self.recount_depth();
    }

    /// The key as this Object spells it (R27), if it has it.
    pub fn spelling(&self, key: &str) -> Option<&str> {
        self.position(key).map(|at| &*self.entries[at].0)
    }

    /// The keys with their slots, in the order they were added (R27).
    pub fn entries(&self) -> impl Iterator<Item = (&str, &Slot)> {
        self.entries.iter().map(|(key, slot)| (&**key, slot))
    }

    /// The keys, in the order they were added (R27).
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(key, _)| &**key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Where a key sits, ignoring case (R27). A linear scan: blocks and typed
    /// Objects are small, and an index waits for a measured need.
    fn position(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(existing, _)| same_key(existing, key))
    }

    fn recount_depth(&mut self) {
        self.depth = 1 + self.entries.iter().map(|(_, slot)| slot.depth()).max().unwrap_or(0);
    }
}

/// Keys compare without case (R27, R87).
pub(crate) fn same_key(a: &str, b: &str) -> bool {
    crate::case::same(a, b)
}
