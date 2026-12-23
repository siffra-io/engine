//! R108: "new #k". An operation refers to what an earlier adding operation of
//! the same transaction made by that operation's index. The engine puts the
//! real id in before the operation runs, so "add a block and fill it" is one
//! transaction and one undo step (R100).
//!
//! A "new #k" id is the index with the top bit set. Real ids are counted from
//! 0 or 1 and one add makes one, so they never reach it.

use crate::address::{Address, Root};
use crate::comments::CommentId;
use crate::document::{BlockId, SheetId};
use crate::error::EngineError;
use crate::names::{NameId, Named};
use crate::new_ids_in_values::{in_object, in_slot, in_value};
use crate::slot::{StyleId, ValidationId};
use crate::styles::NamedStyleId;
use crate::transaction::{Made, Operation};

const TOP_32: u32 = 1 << 31;
const TOP_64: u64 = 1 << 63;

/// An id an add makes, which an operation may give as "new #k" (R108).
pub(crate) trait NewId: Copy {
    fn index(self) -> Option<usize>;
    fn made(made: Made) -> Option<Self>;
}

impl NewId for BlockId {
    fn index(self) -> Option<usize> {
        (self.0 & TOP_64 != 0).then_some((self.0 & !TOP_64) as usize)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::Block(id) => Some(id),
            _ => None,
        }
    }
}

impl BlockId {
    /// "new #k": the block that operation `k` of the same transaction adds.
    pub const fn made_by(operation: usize) -> BlockId {
        BlockId(TOP_64 | operation as u64)
    }
}

impl NewId for NameId {
    fn index(self) -> Option<usize> {
        index_32(self.0)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::Name(id) => Some(id),
            _ => None,
        }
    }
}

impl NewId for SheetId {
    fn index(self) -> Option<usize> {
        index_32(self.0)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::Sheet(id) => Some(id),
            _ => None,
        }
    }
}

impl NewId for CommentId {
    fn index(self) -> Option<usize> {
        index_32(self.0)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::Comment(id) => Some(id),
            _ => None,
        }
    }
}

impl NewId for StyleId {
    fn index(self) -> Option<usize> {
        index_32(self.0)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::Style(id) => Some(id),
            _ => None,
        }
    }
}

impl NewId for NamedStyleId {
    fn index(self) -> Option<usize> {
        index_32(self.0)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::NamedStyle(id) => Some(id),
            _ => None,
        }
    }
}

impl NamedStyleId {
    /// "new #k": the named style that operation `k` adds.
    pub const fn made_by(operation: usize) -> NamedStyleId {
        NamedStyleId(TOP_32 | operation as u32)
    }
}

impl NewId for ValidationId {
    fn index(self) -> Option<usize> {
        index_32(self.0)
    }
    fn made(made: Made) -> Option<Self> {
        match made {
            Made::Validation(id) => Some(id),
            _ => None,
        }
    }
}

fn index_32(id: u32) -> Option<usize> {
    (id & TOP_32 != 0).then_some((id & !TOP_32) as usize)
}

const fn tag_32(operation: usize) -> u32 {
    TOP_32 | operation as u32
}

impl NameId {
    /// "new #k": the named item that operation `k` adds.
    pub const fn made_by(operation: usize) -> NameId {
        NameId(tag_32(operation))
    }
}

impl SheetId {
    /// "new #k": the sheet that operation `k` adds.
    pub const fn made_by(operation: usize) -> SheetId {
        SheetId(tag_32(operation))
    }
}

impl CommentId {
    /// "new #k": the comment that operation `k` adds.
    pub const fn made_by(operation: usize) -> CommentId {
        CommentId(tag_32(operation))
    }
}

impl StyleId {
    /// "new #k": the look that operation `k` adds (or finds, R60).
    pub const fn made_by(operation: usize) -> StyleId {
        StyleId(tag_32(operation))
    }
}

impl ValidationId {
    /// "new #k": the validation object that operation `k` adds (or finds).
    pub const fn made_by(operation: usize) -> ValidationId {
        ValidationId(tag_32(operation))
    }
}

/// What the operations before this one made, by operation index (`None` for
/// one that adds nothing).
pub(crate) type Before<'a> = &'a [Option<Made>];

/// Puts real ids in for every "new #k" in an operation (R108). One that
/// doesn't point at an earlier add of its kind answers `invalid_reference`.
pub(crate) fn resolve(operation: &mut Operation, made: Before) -> Result<(), EngineError> {
    match operation {
        Operation::SetValue { at, value } => {
            address(at, made)?;
            in_value(value, made)
        }
        Operation::SetFormula { at, .. } | Operation::RemoveProperty { at } => address(at, made),
        Operation::SetProperty { at, slot } => {
            address(at, made)?;
            in_slot(slot, made)
        }
        Operation::SetStyle { at, style } => {
            address(at, made)?;
            option(style, made)
        }
        Operation::SetValidation { at, validation } => {
            address(at, made)?;
            option(validation, made)
        }
        Operation::AddBlock | Operation::AddSheet { .. } => Ok(()),
        Operation::RenameBlock { block, .. }
        | Operation::RemoveBlock { block }
        | Operation::InsertLines { block, .. }
        | Operation::DeleteLines { block, .. }
        | Operation::Fill { block, .. } => id(block, made),
        Operation::MoveBlock { block, layout } | Operation::CopyBlock { block, layout, .. } => {
            id(block, made)?;
            in_value(layout, made)
        }
        Operation::CopyBlocks { copies } => copies.iter_mut().try_for_each(|copy| {
            id(&mut copy.block, made)?;
            in_value(&mut copy.layout, made)
        }),
        Operation::AddName { content, .. } => named(content, made),
        Operation::ChangeName { name, content } => {
            id(name, made)?;
            named(content, made)
        }
        Operation::RenameName { name, .. } | Operation::RemoveName { name } => id(name, made),
        Operation::RenameSheet { sheet, .. }
        | Operation::RemoveSheet { sheet }
        | Operation::SetSheetHidden { sheet, .. }
        | Operation::SetSheetColor { sheet, .. }
        | Operation::SetSheetLocked { sheet, .. }
        | Operation::MoveSheet { sheet, .. } => id(sheet, made),
        Operation::AddComment { anchor, message } => {
            address(anchor, made)?;
            in_object(message, made)
        }
        Operation::AddMessage { comment, message } => {
            id(comment, made)?;
            in_object(message, made)
        }
        Operation::RemoveComment { comment } => id(comment, made),
        Operation::SetComment { comment, object } => {
            id(comment, made)?;
            in_object(object, made)
        }
        Operation::SetSettings { object } => in_object(object, made),
        Operation::InsertRows { table, rows, .. } => {
            address(table, made)?;
            rows.iter_mut().flatten().try_for_each(|slot| in_slot(slot, made))
        }
        Operation::InsertItems { list, items, .. } => {
            address(list, made)?;
            items.iter_mut().try_for_each(|slot| in_slot(slot, made))
        }
        Operation::DeleteItems { list, .. } => address(list, made),
        Operation::DeleteRows { table, .. }
        | Operation::SortRows { table, .. }
        | Operation::ReorderRows { table, .. }
        | Operation::InsertField { table, .. }
        | Operation::DeleteFields { table, .. }
        | Operation::RenameField { table, .. }
        | Operation::MoveField { table, .. }
        | Operation::SetFilters { table, .. }
        | Operation::SetFieldFormula { table, .. }
        | Operation::RenameProperty { at: table, .. } => address(table, made),
        Operation::CopyCells { from, to, .. } | Operation::MoveCells { from, to, .. } => {
            id(from, made)?;
            id(to, made)
        }
        Operation::AddStyle { look } => option(&mut look.based_on, made),
        Operation::AddNamedStyle { look, .. } => id(look, made),
        Operation::SetNamedStyle { style, look, .. } => {
            id(style, made)?;
            id(look, made)
        }
        Operation::RemoveNamedStyle { style } => id(style, made),
        Operation::AddValidation { object } => in_object(object, made),
        Operation::SetLineStyle { at, style, .. } => {
            address(at, made)?;
            option(style, made)
        }
        Operation::SetLineSize { at, .. } => address(at, made),
        Operation::SetLineValidation { at, validation, .. } => {
            address(at, made)?;
            option(validation, made)
        }
    }
}

pub(crate) fn id<T: NewId>(id: &mut T, made: Before) -> Result<(), EngineError> {
    if let Some(index) = id.index() {
        *id = made
            .get(index)
            .copied()
            .flatten()
            .and_then(T::made)
            .ok_or(EngineError::InvalidReference)?;
    }
    Ok(())
}

pub(crate) fn option<T: NewId>(value: &mut Option<T>, made: Before) -> Result<(), EngineError> {
    value.as_mut().map_or(Ok(()), |value| id(value, made))
}

fn address(at: &mut Address, made: Before) -> Result<(), EngineError> {
    match &mut at.root {
        Root::Block(block) => id(block, made),
        Root::Name(name) => id(name, made),
    }
}

fn named(content: &mut Named, made: Before) -> Result<(), EngineError> {
    match content {
        Named::Value(slot) => in_slot(slot, made),
        Named::Reference(reference) => address(&mut reference.target, made),
    }
}

/// R108 (gate 8): "new #k" means something only inside `apply`. An address
/// with one anywhere else answers `invalid_reference`. Calls that answer
/// `Option` (`Document::block`, `named_item`, `comment`, a style or
/// validation lookup) find nothing under it, like any id not given.
pub(crate) fn outside(at: &Address) -> Result<(), EngineError> {
    let fresh = match at.root {
        Root::Block(block) => block.index().is_some(),
        Root::Name(name) => name.index().is_some(),
    };
    if fresh {
        Err(EngineError::InvalidReference)
    } else {
        Ok(())
    }
}
