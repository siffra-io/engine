//! R40: addresses. Every slot has a numeric address: where it starts (a block or
//! a named item, by stable id), then a path of steps by id and position.
//!
//! Walking an address through a document, and the display text built from it
//! (R41), live in `reach.rs`.

use std::collections::BTreeMap;

use crate::case::fold;
use crate::document::BlockId;
use crate::names::NameId;
use crate::shared::Text;
use crate::table::FieldId;

/// The numeric address of a slot (R40). Formulas, the dependency graph, undo
/// records and comments all use it. It holds ids and positions only, so
/// renaming a block, a named item or a field never changes it (R11, R43, R50).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address {
    /// Where the address starts.
    pub root: Root,
    /// The steps from the root to the slot.
    pub path: Vec<Step>,
}

/// Where an address starts (R40).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Root {
    /// A block, by its stable id. With no steps, the whole block.
    Block(BlockId),
    /// A named item, by its stable id (R50).
    Name(NameId),
}

/// One step into a value (R40). Positions count from 0 here; display text
/// counts from 1 (R44).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Step {
    /// A property of an Object, by its interned key (R40, R46).
    Key(KeyId),
    /// An item of a List (R44).
    Item(u32),
    /// An element of an Array: row, then column (R44).
    Element(u32, u32),
    /// A cell of a Grid by position: row, then column (R42). Row 0, column 0 is
    /// A1.
    Cell(u32, u32),
    /// A cell of a Table: the field by its stable id, then the row by its
    /// current position (R43).
    Field(FieldId, u32),
}

impl Address {
    /// A whole block.
    pub fn block(id: BlockId) -> Address {
        Address {
            root: Root::Block(id),
            path: Vec::new(),
        }
    }

    /// A whole named item (R50).
    pub fn name(id: NameId) -> Address {
        Address {
            root: Root::Name(id),
            path: Vec::new(),
        }
    }

    /// This address with one more step.
    pub fn then(mut self, step: Step) -> Address {
        self.path.push(step);
        self
    }

    /// R45: an address covers itself and everything inside the value it points
    /// at. A reference to a whole Object, List, Array or Table depends on every
    /// address it covers.
    pub fn covers(&self, other: &Address) -> bool {
        self.root == other.root && other.path.starts_with(&self.path)
    }
}

/// A stored reference: a slot address (R40, R50), or for a range the address
/// of the value it is a range of and which part, and whether the Grid
/// rows or columns it pointed into were deleted. A deleted reference is kept
/// as it is, and reading it answers `deleted_reference` (R42).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reference {
    /// The slot or the range's first slot.
    pub target: Address,
    /// A range's part, with fixed positions only (R50).
    pub range: Option<crate::formula::RangePart>,
    /// Whether what it pointed at was deleted (R42).
    pub deleted: bool,
}

impl Reference {
    /// A live reference to one slot.
    pub fn new(target: Address) -> Reference {
        Reference {
            target,
            range: None,
            deleted: false,
        }
    }
}

/// An interned Object key (R40). The same key, compared without case, always
/// has the same id in one document, so a key that is removed and added again
/// keeps its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId(pub u32);

/// The document's key table (R40). It only grows: an id, once given, always
/// means the same key.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    ids: BTreeMap<String, KeyId>,
    folded: Vec<Text>,
    /// Each key as it was first spelled (R27).
    spellings: Vec<Text>,
}

impl Keys {
    /// The id of a key, if it has one. Keys compare without case (R27).
    pub fn id(&self, key: &str) -> Option<KeyId> {
        self.ids.get(&fold(key)).copied()
    }

    /// The key an id stands for, case-folded (R87). An Object spells it its
    /// own way (R27); this is only for finding it.
    pub fn key(&self, id: KeyId) -> Option<&str> {
        self.folded.get(id.0 as usize).map(|key| &**key)
    }

    /// The key an id stands for, as it was first spelled (R27): what a key
    /// written by its id alone is added as.
    pub fn spelling(&self, id: KeyId) -> Option<&str> {
        self.spellings.get(id.0 as usize).map(|key| &**key)
    }

    /// The id of a key, given one now if it has none.
    pub(crate) fn intern(&mut self, key: &str) -> KeyId {
        let folded = fold(key);
        if let Some(&id) = self.ids.get(&folded) {
            return id;
        }
        let id = KeyId(self.folded.len() as u32);
        self.spellings.push(Text::from(key));
        self.folded.push(Text::from(folded.as_str()));
        self.ids.insert(folded, id);
        id
    }
}

/// The column letters for a column position: 0 is `A`, 26 is `AA` (R41).
pub(crate) fn column_letters(column: u32) -> String {
    let mut letters = Vec::new();
    let mut n = column as u64 + 1;
    while n > 0 {
        let rest = (n - 1) % 26;
        letters.push(b'A' + rest as u8);
        n = (n - 1) / 26;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}

/// The column position for column letters, if they are capital letters. Cell
/// references are uppercase only (R13). Any number of letters reads: a result
/// past the grid's columns (`ZZZZ`) is for the caller to refuse with
/// `out_of_range` (R90), and one too large to count is `u32::MAX`.
pub(crate) fn column_position(letters: &str) -> Option<u32> {
    if letters.is_empty() || !letters.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let number = letters
        .bytes()
        .try_fold(0u32, |n, b| n.checked_mul(26)?.checked_add(u32::from(b - b'A' + 1)));
    Some(number.map_or(u32::MAX, |n| n - 1))
}
