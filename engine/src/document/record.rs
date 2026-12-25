//! R100–R107: change records, and applying them backwards (undo) and
//! forwards (redo).
//!
//! While a transaction runs, every stored change is written down in order, as
//! an entry with its before and after: slot records, blocks, named items,
//! sheets, comments, looks and validation objects added, names held
//! unresolved, line shifts with what a delete took out (R101), and changes to
//! a Table's rows (R240). Changes
//! that follow from another one are entries too: references bound when a name
//! is taken (R55) and references shifted by lines (R42). Results are never in
//! a record (R33): they are recalculated.
//!
//! The entries are replayed raw: nothing is bound, shifted or checked again,
//! since every follow-on change has its own entry. Before each entry the
//! engine checks the document holds the side it starts from (R104).

use std::collections::BTreeSet;

use crate::address::{Address, Root};
use crate::comments::{Comment, CommentId};
use crate::document::{Block, BlockId, Document, Sheet, SheetId};
use crate::error::EngineError;
use crate::field_formulas::FieldFormulaEntry;
use crate::graph::Rect;
use crate::grid::Removed;
use crate::lines::{Axis, LineShift};
use crate::named_styles::NamedStyle;
use crate::names::{NameId, NamedItem};
use crate::object::Object;
use crate::same::{same_comment, same_named, same_option, same_slot};
use crate::shared::Text;
use crate::slot::{Slot, StyleId, ValidationId};
use crate::styles::{Look, NamedStyleId};
use crate::table_rows::RowsEntry;

/// A sealed change record (R102): the before and after of everything one
/// transaction changed (R101). The app stores it and hands it back to `undo`
/// or `redo`, but never reads inside it. The wire format gives it bytes.
#[derive(Clone, Debug)]
pub struct Record {
    pub(crate) entries: Vec<Entry>,
}

impl Record {
    /// True when the transaction changed nothing stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One stored change, with both sides (R101). `None` is "not there".
#[derive(Clone, Debug)]
pub(crate) enum Entry {
    /// A slot record (R31) at a block or named item address. `key` is the
    /// place and spelling of an Object key the slot sits under (R27), so a
    /// removed key goes back where it was.
    Slot {
        at: Address,
        key: Option<(usize, Text)>,
        before: Option<Slot>,
        after: Option<Slot>,
    },
    /// A whole block, added or removed.
    Block {
        id: BlockId,
        before: Option<Block>,
        after: Option<Block>,
    },
    /// A whole named item (R50).
    Named {
        id: NameId,
        before: Option<NamedItem>,
        after: Option<NamedItem>,
    },
    /// A sheet, at its place in the list (R10).
    Sheet {
        id: SheetId,
        position: usize,
        before: Option<Sheet>,
        after: Option<Sheet>,
    },
    /// A whole comment (R67).
    Comment {
        id: CommentId,
        before: Option<Comment>,
        after: Option<Comment>,
    },
    /// A named style (R225), whole.
    NamedStyle {
        id: NamedStyleId,
        before: Option<NamedStyle>,
        after: Option<NamedStyle>,
    },
    /// The workbook's settings (R224), whole.
    Settings { before: Object, after: Object },
    /// A look added to the style dictionary (R60, R105).
    Look {
        id: StyleId,
        before: Option<Look>,
        after: Option<Look>,
    },
    /// A validation object added, or bound to a name (R65, R105).
    Validation {
        id: ValidationId,
        before: Option<Object>,
        after: Option<Object>,
    },
    /// A name some formula holds unresolved (R55), case-folded.
    Unresolved { name: String, before: bool, after: bool },
    /// Lines of a block's Grid inserted or deleted (R42), with what a delete
    /// took out. The references it moved are entries of their own.
    Lines {
        block: BlockId,
        axis: Axis,
        shift: LineShift,
        removed: Removed,
    },
    /// A row's or column's style id or size of a block's Grid (R62, R64).
    /// A Table's or Array's are in the slot that holds it.
    LineLook {
        block: BlockId,
        axis: Axis,
        line: u32,
        size: bool,
        before: Option<u32>,
        after: Option<u32>,
    },
    /// A row's or column's validation id of a block's Grid (R146). A
    /// Table's field validation is in the slot that holds the Table.
    LineValidation {
        block: BlockId,
        axis: Axis,
        line: u32,
        before: Option<u32>,
        after: Option<u32>,
    },
    /// Rows of a Table added or removed, put in another order or filtered
    /// (R240), without the rest of the Table.
    Rows(RowsEntry),
    /// A calculated field's formula set, changed, rewritten or removed
    /// (R239).
    FieldFormula(FieldFormulaEntry),
}

/// What a transaction, an undo or a redo changed (R107): what the page reads
/// again.
#[derive(Clone, Debug, Default)]
pub struct Changed {
    /// Every block touched.
    pub blocks: BTreeSet<BlockId>,
    /// Rectangles of Grid cells whose record or result changed, by the
    /// address of the Grid (a block's `data`). Recalculation and spill areas
    /// (before and after) are included.
    pub cells: Vec<(Address, Rect)>,
    /// Every other slot whose record or result changed: property paths, and
    /// named items by their address (R40).
    pub properties: BTreeSet<Address>,
    /// Sheets added, renamed or removed.
    pub sheets: BTreeSet<SheetId>,
    /// Comments added, changed or removed.
    pub comments: BTreeSet<CommentId>,
    /// R224: the workbook's settings changed.
    pub settings: bool,
    /// R227: a named style was added, changed or removed.
    pub named_styles: bool,
    /// True when recalculation finished; false when it paused (R186).
    pub done: bool,
    /// R187: the formula the guard holds, and how many milliseconds it ran.
    pub held: Option<(Address, f64)>,
}

/// Writing the journal while a transaction runs.
impl Document {
    pub(crate) fn journal_len(&self) -> Option<usize> {
        self.journal.as_ref().map(Vec::len)
    }

    /// Writes an entry at `index`, before the follow-on changes the step made
    /// after it began.
    pub(crate) fn journal_insert(&mut self, index: usize, entry: Entry) {
        if let Some(journal) = &mut self.journal {
            journal.insert(index.min(journal.len()), entry);
        }
    }

    pub(crate) fn journal_push(&mut self, entry: Entry) {
        if let Some(journal) = &mut self.journal {
            journal.push(entry);
        }
    }

    /// Writes a named style's before and after, when they differ (R225).
    pub(crate) fn journal_named_style(&mut self, id: NamedStyleId, before: Option<NamedStyle>) {
        let after = self.named_styles.get(&id).cloned();
        if before != after {
            self.journal_push(Entry::NamedStyle { id, before, after });
        }
    }

    /// Runs a change to the slot at `at` and writes its before and after.
    pub(crate) fn tracked<R>(
        &mut self,
        at: &Address,
        change: impl FnOnce(&mut Document) -> Result<R, EngineError>,
    ) -> Result<R, EngineError> {
        self.settle_under(at);
        let Some(index) = self.journal_len() else {
            return change(self);
        };
        let before = self.recorded(at);
        let key = self.key_place(at);
        let result = change(self);
        let after = self.recorded(at);
        if !same_option(before.as_ref(), after.as_ref(), same_slot) {
            let key = key.or_else(|| self.key_place(at));
            self.journal_insert(
                index,
                Entry::Slot {
                    at: at.clone(),
                    key,
                    before,
                    after,
                },
            );
        }
        result
    }

    /// Runs a change to a sheet's own state and writes its before and after.
    pub(crate) fn tracked_sheet(
        &mut self,
        id: SheetId,
        change: impl FnOnce(&mut Document) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let position = self.sheets.iter().position(|sheet| sheet.id == id);
        let before = position.map(|at| self.sheets[at].clone());
        change(self)?;
        let position = position.unwrap_or_default();
        let after = Some(self.sheets[position].clone());
        self.journal_push(Entry::Sheet {
            id,
            position,
            before,
            after,
        });
        Ok(())
    }

    /// Runs a change to a named item and writes its before and after.
    pub(crate) fn tracked_named<R>(
        &mut self,
        id: NameId,
        change: impl FnOnce(&mut Document) -> Result<R, EngineError>,
    ) -> Result<R, EngineError> {
        let Some(index) = self.journal_len() else {
            return change(self);
        };
        let before = self.names.get(&id).cloned();
        let result = change(self);
        let after = self.names.get(&id).cloned();
        self.drop_own_changes(index, Root::Name(id));
        if !same_option(before.as_ref(), after.as_ref(), same_named) {
            self.journal_insert(index, Entry::Named { id, before, after });
        }
        result
    }

    /// Takes out what a step wrote after `index` about the inside of
    /// `root`, whose own entry holds all of it as the step left it (R101): a
    /// new name binds the formulas that wait for it, and the item that takes
    /// the name can hold one itself (R55). Written twice, an undo would look
    /// for the item as it was in between (R104).
    fn drop_own_changes(&mut self, index: usize, root: Root) {
        let Some(journal) = &mut self.journal else { return };
        let later = journal.split_off(index.min(journal.len()));
        journal.extend(later.into_iter().filter(|entry| match entry {
            Entry::Slot { at, .. }
            | Entry::Rows(RowsEntry { at, .. })
            | Entry::FieldFormula(FieldFormulaEntry { at, .. }) => at.root != root,
            _ => true,
        }));
    }

    /// Runs a change to a comment and writes its before and after.
    pub(crate) fn tracked_comment<R>(
        &mut self,
        id: CommentId,
        change: impl FnOnce(&mut Document) -> Result<R, EngineError>,
    ) -> Result<R, EngineError> {
        let Some(index) = self.journal_len() else {
            return change(self);
        };
        let before = self.comments.get(&id).cloned();
        let result = change(self);
        let after = self.comments.get(&id).cloned();
        if !same_option(before.as_ref(), after.as_ref(), same_comment) {
            self.journal_insert(index, Entry::Comment { id, before, after });
        }
        result
    }

    /// Runs a change that adds a block, named item, comment or sheet, whose
    /// id is known only after, and writes it as added before the follow-on
    /// changes (bindings, R55).
    pub(crate) fn tracked_add<R>(
        &mut self,
        change: impl FnOnce(&mut Document) -> Result<R, EngineError>,
        entry: impl FnOnce(&Document, &R) -> Option<Entry>,
    ) -> Result<R, EngineError> {
        let index = self.journal_len();
        let result = change(self)?;
        if let Some(index) = index
            && let Some(made) = entry(self, &result)
        {
            if let Entry::Named { id, .. } = made {
                self.drop_own_changes(index, Root::Name(id));
            }
            self.journal_insert(index, made);
        }
        Ok(result)
    }

    /// `tracked_add` for a change that adds several blocks (R203): each is
    /// written as made, in order, before the follow-on changes.
    pub(crate) fn tracked_adds(
        &mut self,
        change: impl FnOnce(&mut Document) -> Result<Vec<BlockId>, EngineError>,
    ) -> Result<Vec<BlockId>, EngineError> {
        let index = self.journal_len();
        let ids = change(self)?;
        if let Some(index) = index {
            for (offset, id) in ids.iter().enumerate() {
                let entry = Entry::Block {
                    id: *id,
                    before: None,
                    after: self.blocks.get(id).cloned(),
                };
                self.journal_insert(index + offset, entry);
            }
        }
        Ok(ids)
    }

    /// R55: a formula holds a name nothing holds yet.
    pub(crate) fn note_unresolved(&mut self, folded: String) {
        if !self.unresolved.contains(&folded) {
            self.journal_push(Entry::Unresolved {
                name: folded.clone(),
                before: false,
                after: true,
            });
            self.unresolved.insert(folded);
        }
    }

    /// R55: a name was taken, so nothing holds it unresolved any more.
    pub(crate) fn forget_unresolved(&mut self, folded: &str) -> bool {
        let had = self.unresolved.remove(folded);
        if had {
            self.journal_push(Entry::Unresolved {
                name: folded.to_string(),
                before: true,
                after: false,
            });
        }
        had
    }
}
