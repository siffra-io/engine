//! R100, R101: the one entry point that changes the document. A transaction
//! is a list of operations (SPEC.md "Commands"), applied in order, all or
//! nothing. The answer is the changed list and a sealed change record.
//!
//! Settings are not operations: the time budget (`Document::set_budget`) and
//! recalculating volatile functions now (`Document::recalc_volatile`) are
//! commands of their own, never in a transaction or a record (R106).

use crate::address::Address;
use crate::comments::CommentId;
use crate::document::{BlockId, SheetId};
use crate::fill::FillTo;
use crate::fill_series::FillMode;
use crate::kinds::CommandKind;
use crate::lines::Axis;
use crate::names::{NameId, Named};
use crate::object::Object;
use crate::record::{Changed, Record};
use crate::slot::{Slot, StyleId, ValidationId};
use crate::styles::{LookParts, NamedStyleId};
use crate::table::FieldId;
use crate::value::Value;

/// One person's action (R100): operations applied in order, all or nothing.
#[derive(Clone, Debug, Default)]
pub struct Transaction {
    pub operations: Vec<Operation>,
}

impl Transaction {
    pub fn new(operations: Vec<Operation>) -> Transaction {
        Transaction { operations }
    }
}

/// One operation of a transaction (R100). Each is in SPEC.md's command list
/// (P4).
#[derive(Clone, Debug)]
pub enum Operation {
    /// Sets a slot's input to a value. Its style and validation stay (R31).
    SetValue {
        at: Address,
        value: Value,
    },
    /// Sets a slot's input to formula text, compiled for the slot (R55). Its
    /// style and validation stay.
    SetFormula {
        at: Address,
        text: String,
    },
    /// Sets a property's whole record (R31). The address ends in a key.
    SetProperty {
        at: Address,
        slot: Slot,
    },
    /// Removes a property with its whole record (R31).
    RemoveProperty {
        at: Address,
    },
    /// Sets or clears a slot's style id (R60).
    SetStyle {
        at: Address,
        style: Option<StyleId>,
    },
    /// Sets or clears a slot's validation id (R65).
    SetValidation {
        at: Address,
        validation: Option<ValidationId>,
    },
    /// Adds an empty block. The answer lists its id.
    AddBlock,
    /// Names or renames a block (R11–R13).
    RenameBlock {
        block: BlockId,
        name: String,
    },
    /// Moves a block: sets the input of its `_layout` (R15).
    MoveBlock {
        block: BlockId,
        layout: Value,
    },
    RemoveBlock {
        block: BlockId,
    },
    /// Duplicates a block under a new name, at `layout` (R138). The answer
    /// lists the copy's id.
    CopyBlock {
        block: BlockId,
        name: String,
        layout: Value,
    },
    /// Duplicates several blocks in one step (R203). The answer lists the
    /// copies' ids in the order given.
    CopyBlocks {
        copies: Vec<BlockCopy>,
    },
    /// Adds a named item (R50). The answer lists its id.
    AddName {
        name: String,
        content: Named,
    },
    /// Changes what a named item holds (R50).
    ChangeName {
        name: NameId,
        content: Named,
    },
    RenameName {
        name: NameId,
        to: String,
    },
    RemoveName {
        name: NameId,
    },
    /// Adds a sheet (R10). The answer lists its id.
    AddSheet {
        name: String,
    },
    RenameSheet {
        sheet: SheetId,
        name: String,
    },
    RemoveSheet {
        sheet: SheetId,
    },
    /// R217: hides or shows a sheet.
    SetSheetHidden {
        sheet: SheetId,
        hidden: bool,
    },
    /// R217: sets a sheet's tab colour, or takes it away.
    SetSheetColor {
        sheet: SheetId,
        color: Option<String>,
    },
    /// R222: locks or unlocks a sheet.
    SetSheetLocked {
        sheet: SheetId,
        locked: bool,
    },
    /// R225: adds a named style. The answer lists its id.
    AddNamedStyle {
        name: String,
        look: StyleId,
    },
    /// R225: a named style's name and look, both given.
    SetNamedStyle {
        style: NamedStyleId,
        name: String,
        look: StyleId,
    },
    /// R226: marks a named style removed; looks based on it stay.
    RemoveNamedStyle {
        style: NamedStyleId,
    },
    /// R224: puts this Object in place of the workbook's settings.
    SetSettings {
        object: Object,
    },
    /// R217: moves a sheet to a place in the tab order, from 0.
    MoveSheet {
        sheet: SheetId,
        to: usize,
    },
    /// Starts a comment with its first message (R67). The answer lists its id.
    AddComment {
        anchor: Address,
        message: Object,
    },
    AddMessage {
        comment: CommentId,
        message: Object,
    },
    RemoveComment {
        comment: CommentId,
    },
    /// R184: puts this Object in place of a comment's, keeping its
    /// id and anchor.
    SetComment {
        comment: CommentId,
        object: Object,
    },
    /// Inserts blank rows or columns into a block's Grid (R42).
    InsertLines {
        block: BlockId,
        axis: Axis,
        at: u32,
        count: u32,
    },
    /// Deletes rows or columns of a block's Grid (R42).
    DeleteLines {
        block: BlockId,
        axis: Axis,
        at: u32,
        count: u32,
    },
    /// Inserts rows into the Table at `table`, before position `at` (R73).
    /// Each row has one slot per field, in field order (R25).
    InsertRows {
        table: Address,
        at: usize,
        rows: Vec<Vec<Slot>>,
    },
    DeleteRows {
        table: Address,
        at: usize,
        count: usize,
    },
    /// Sorts a Table's rows by one field (R73).
    SortRows {
        table: Address,
        field: FieldId,
        descending: bool,
    },
    /// Puts a Table's rows in a new order (R73).
    ReorderRows {
        table: Address,
        order: Vec<usize>,
    },
    /// R140: inserts an empty field named `name` before position `at`
    /// (from 0; the field count puts it last). Answers its id.
    InsertField {
        table: Address,
        at: usize,
        name: String,
    },
    /// R140: deletes fields, each with its cells, style and width.
    DeleteFields {
        table: Address,
        fields: Vec<FieldId>,
    },
    /// R140: renames a field (R25).
    RenameField {
        table: Address,
        field: FieldId,
        name: String,
    },
    /// R140: moves a field to position `to` (from 0).
    MoveField {
        table: Address,
        field: FieldId,
        to: usize,
    },
    /// Inserts items into the List at `list`, before position `at` (from 0;
    /// the item count puts them last). References to items stay by position
    /// (R44): none is rewritten.
    InsertItems {
        list: Address,
        at: usize,
        items: Vec<Slot>,
    },
    /// Deletes `count` items of the List at `list`, from position `at`
    /// (from 0). Later items move up (R26).
    DeleteItems {
        list: Address,
        at: usize,
        count: usize,
    },
    /// Copies the cells of a Grid rectangle, records whole (R31), to a Grid
    /// at a top-left cell, for paste inside the app. Formulas keep their
    /// relative references as offsets, so they move the way Excel's do
    /// (R55). Blank source cells clear the cells they land on.
    CopyCells {
        from: BlockId,
        rows: (u32, u32),
        columns: (u32, u32),
        to: BlockId,
        at: (u32, u32),
    },
    /// Sets or clears a row's or column's style (R62) of the Grid, Table or
    /// Array at `at`. A Table's columns are its fields, by position.
    SetLineStyle {
        at: Address,
        axis: Axis,
        line: u32,
        style: Option<StyleId>,
    },
    /// Sets or clears a row's height or a column's width, in 4 px units
    /// (R64), of the Grid or Table at `at`. A Table's columns are its fields,
    /// by position.
    SetLineSize {
        at: Address,
        axis: Axis,
        line: u32,
        size: Option<u32>,
    },
    /// Sets or clears the validation (R65) of a Grid's row or column, or of
    /// a Table's field, by position, at `at` (R146). Every cell under it is
    /// checked against it, unless the cell has its own.
    SetLineValidation {
        at: Address,
        axis: Axis,
        line: u32,
        validation: Option<ValidationId>,
    },
    /// R154: moves a rectangle of cells, as cut and paste does: they land
    /// as `CopyCells` puts them (R149), the source is left blank, and every
    /// reference to them follows.
    MoveCells {
        from: BlockId,
        rows: (u32, u32),
        columns: (u32, u32),
        to: BlockId,
        at: (u32, u32),
    },
    /// R204: continues a rectangle of a block's cells over `count` rows or
    /// columns next to it, as a drag of the fill handle does. Positions
    /// count from 0, as `CopyCells` takes them.
    Fill {
        block: BlockId,
        rows: (u32, u32),
        columns: (u32, u32),
        to: FillTo,
        count: u32,
        mode: FillMode,
    },
    /// R155: puts these filters in place of the Table's at `table`, in
    /// one step. Hiding rows changes no formula's answer.
    SetFilters {
        table: Address,
        filters: Vec<crate::filters::RowFilter>,
    },
    /// R239: gives the field this formula, whose text every cell under it
    /// then has, or with no text takes its formula away.
    SetFieldFormula {
        table: Address,
        field: FieldId,
        text: Option<String>,
    },
    /// R159: renames the key at `at` in place; formulas, Names and
    /// validation rules that read it follow.
    RenameProperty {
        at: Address,
        name: String,
    },
    /// Adds a look to the style dictionary (R60). The answer lists its id.
    AddStyle {
        look: LookParts,
    },
    /// Adds a validation object (R65). The answer lists its id.
    AddValidation {
        object: Object,
    },
}

impl Operation {
    /// The command this operation is (P4).
    pub const fn kind(&self) -> CommandKind {
        match self {
            Operation::SetValue { .. } => CommandKind::SetValue,
            Operation::SetFormula { .. } => CommandKind::SetFormula,
            Operation::SetProperty { .. } => CommandKind::SetProperty,
            Operation::RemoveProperty { .. } => CommandKind::RemoveProperty,
            Operation::SetStyle { .. } => CommandKind::SetStyle,
            Operation::SetValidation { .. } => CommandKind::SetValidation,
            Operation::AddBlock => CommandKind::AddBlock,
            Operation::RenameBlock { .. } => CommandKind::RenameBlock,
            Operation::MoveBlock { .. } => CommandKind::MoveBlock,
            Operation::RemoveBlock { .. } => CommandKind::RemoveBlock,
            Operation::AddName { .. } => CommandKind::AddName,
            Operation::ChangeName { .. } => CommandKind::ChangeName,
            Operation::RenameName { .. } => CommandKind::RenameName,
            Operation::RemoveName { .. } => CommandKind::RemoveName,
            Operation::AddSheet { .. } => CommandKind::AddSheet,
            Operation::RenameSheet { .. } => CommandKind::RenameSheet,
            Operation::RemoveSheet { .. } => CommandKind::RemoveSheet,
            Operation::SetSheetHidden { .. } => CommandKind::SetSheetHidden,
            Operation::SetSheetColor { .. } => CommandKind::SetSheetColor,
            Operation::MoveSheet { .. } => CommandKind::MoveSheet,
            Operation::SetSheetLocked { .. } => CommandKind::SetSheetLocked,
            Operation::AddComment { .. } => CommandKind::AddComment,
            Operation::AddMessage { .. } => CommandKind::AddMessage,
            Operation::RemoveComment { .. } => CommandKind::RemoveComment,
            Operation::InsertLines { .. } => CommandKind::InsertLines,
            Operation::DeleteLines { .. } => CommandKind::DeleteLines,
            Operation::InsertRows { .. } => CommandKind::InsertRows,
            Operation::DeleteRows { .. } => CommandKind::DeleteRows,
            Operation::SortRows { .. } => CommandKind::SortRows,
            Operation::ReorderRows { .. } => CommandKind::ReorderRows,
            Operation::CopyCells { .. } => CommandKind::CopyCells,
            Operation::SetLineStyle { .. } => CommandKind::SetLineStyle,
            Operation::SetLineSize { .. } => CommandKind::SetLineSize,
            Operation::AddStyle { .. } => CommandKind::AddStyle,
            Operation::AddValidation { .. } => CommandKind::AddValidation,
            Operation::CopyBlock { .. } => CommandKind::CopyBlock,
            Operation::InsertField { .. } => CommandKind::InsertField,
            Operation::DeleteFields { .. } => CommandKind::DeleteFields,
            Operation::RenameField { .. } => CommandKind::RenameField,
            Operation::MoveField { .. } => CommandKind::MoveField,
            Operation::InsertItems { .. } => CommandKind::InsertItems,
            Operation::DeleteItems { .. } => CommandKind::DeleteItems,
            Operation::SetLineValidation { .. } => CommandKind::SetLineValidation,
            Operation::SetFilters { .. } => CommandKind::SetFilters,
            Operation::SetFieldFormula { .. } => CommandKind::SetFieldFormula,
            Operation::RenameProperty { .. } => CommandKind::RenameProperty,
            Operation::SetComment { .. } => CommandKind::SetComment,
            Operation::SetSettings { .. } => CommandKind::SetSettings,
            Operation::AddNamedStyle { .. } => CommandKind::AddNamedStyle,
            Operation::SetNamedStyle { .. } => CommandKind::SetNamedStyle,
            Operation::RemoveNamedStyle { .. } => CommandKind::RemoveNamedStyle,
            Operation::CopyBlocks { .. } => CommandKind::CopyBlocks,
            Operation::Fill { .. } => CommandKind::Fill,
            Operation::MoveCells { .. } => CommandKind::MoveCells,
        }
    }
}

/// One block of a `copy_blocks` (R203): the block, and its copy's name and
/// `_layout`, as `copy_block` takes them (R138).
#[derive(Clone, Debug)]
pub struct BlockCopy {
    pub block: BlockId,
    pub name: String,
    pub layout: Value,
}

/// An id an operation made, in the order the operations ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Block(BlockId),
    Name(NameId),
    Sheet(SheetId),
    Comment(CommentId),
    Style(StyleId),
    Validation(ValidationId),
    /// R225: a named style `add_named_style` added.
    NamedStyle(NamedStyleId),
    /// R140: a field `insert_field` added, by its id in its Table.
    Field(FieldId),
}

/// The answer to a transaction (R101).
#[derive(Clone, Debug)]
pub struct Applied {
    /// What the page reads again (R107).
    pub changed: Changed,
    /// The sealed change record, for undo and redo (R102).
    pub record: Record,
    /// The ids the adding operations made, in order.
    pub made: Vec<Made>,
}
