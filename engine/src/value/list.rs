//! R20, R26: List, numbered items in order.

use crate::depth_count::DepthCount;
use crate::error::EngineError;
use crate::slot::{Slot, check_nested};

/// Numbered items in order (R20, R26). Its numbering never skips: removing
/// item 2 makes item 3 the new item 2. Any item may be Empty, and a List can
/// have zero items. Positions here count from 0; display text counts from 1
/// (R44).
#[derive(Clone)]
pub struct List {
    items: Vec<Slot>,
    /// The items by depth, so a change never recounts.
    depths: DepthCount,
    depth: usize,
}

/// Written out by hand so the depth counts stay out of it: they are worked
/// out from the items, and descriptions (golden files) name only what is
/// stored.
impl std::fmt::Debug for List {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("List")
            .field("items", &self.items)
            .field("depth", &self.depth)
            .finish()
    }
}

impl Default for List {
    fn default() -> List {
        List::new()
    }
}

impl List {
    /// An empty List.
    pub fn new() -> List {
        List {
            items: Vec::new(),
            depths: DepthCount::default(),
            depth: 1,
        }
    }

    /// A List of these items, in order. Refuses an item a List can't hold (R26) or one that nests too deep.
    pub fn from_slots(slots: impl IntoIterator<Item = Slot>) -> Result<List, EngineError> {
        let mut list = List::new();
        for slot in slots {
            list.push(slot)?;
        }
        Ok(list)
    }

    /// Adds an item at the end, with the same checks as `from_slots`.
    pub fn push(&mut self, slot: Slot) -> Result<(), EngineError> {
        check_item(&slot)?;
        self.depths.add(slot.depth());
        self.depth = self.depths.depth();
        self.items.push(slot);
        Ok(())
    }

    /// Puts an item before position `index` (the length puts it last).
    pub(crate) fn insert(&mut self, index: usize, slot: Slot) -> Result<(), EngineError> {
        check_item(&slot)?;
        if index > self.items.len() {
            return Err(EngineError::OutOfRange);
        }
        self.depths.add(slot.depth());
        self.depth = self.depths.depth();
        self.items.insert(index, slot);
        Ok(())
    }

    /// Replaces an item and hands back the old record (R31).
    pub fn set(&mut self, index: usize, slot: Slot) -> Result<Slot, EngineError> {
        check_item(&slot)?;
        let Some(item) = self.items.get_mut(index) else {
            return Err(EngineError::OutOfRange);
        };
        self.depths.add(slot.depth());
        let old = std::mem::replace(item, slot);
        self.depths.remove(old.depth());
        self.depth = self.depths.depth();
        Ok(old)
    }

    /// Removes an item and hands back its whole record (R31). Later items move
    /// up, so the list keeps no gap.
    pub fn remove(&mut self, index: usize) -> Option<Slot> {
        if index >= self.items.len() {
            return None;
        }
        let old = self.items.remove(index);
        self.depths.remove(old.depth());
        self.depth = self.depths.depth();
        Some(old)
    }

    /// The item at `index`, from 0.
    pub fn get(&self, index: usize) -> Option<&Slot> {
        self.items.get(index)
    }

    /// The items in order.
    pub fn iter(&self) -> impl Iterator<Item = &Slot> {
        self.items.iter()
    }

    /// How many items the List holds.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when the List holds no items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How deep the List nests: 1 for a List of plain values (R134).
    pub fn depth(&self) -> usize {
        self.depth
    }
}

/// R26: any item may be Empty, typed or returned; only
/// nesting is checked.
fn check_item(slot: &Slot) -> Result<(), EngineError> {
    check_nested(slot)
}
