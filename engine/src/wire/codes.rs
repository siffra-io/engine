//! R110–R113: the numbers the language gives its message kinds, questions,
//! value kinds, steps, operations and statuses. Each list is written out by
//! hand (P4 allows no `macro_rules!`), and the drift check compares the
//! names with `SPEC.md`.

use crate::error::{EngineError, Question};
use crate::kinds::{CommandKind, EngineErrorKind, ErrorKind};

/// R110: the message kinds. A request's kind is its number; its answer's is
/// the number plus `ANSWER`. The engine sends only answers, each to one
/// request (no pushes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageKind {
    /// Ask questions about the document (R112).
    Ask,
    /// Apply a transaction.
    Apply,
    /// Undo the last step.
    Undo,
    /// Redo the last undone step.
    Redo,
    /// Open a `.grid` file.
    Open,
    /// Save the document as a `.grid` file.
    Save,
    /// Set the recalculation slice length.
    SetBudget,
    /// Recalculate volatile formulas.
    RecalcVolatile,
    /// Run the next recalculation slice.
    Continue,
    /// Let a held recalculation run on.
    KeepGoing,
    /// Stop a running or held recalculation.
    Stop,
    /// Set who is asking (R221).
    SetAccess,
}

/// The bit an answer's kind adds to its request's (R110).
pub const ANSWER: u16 = 0x8000;

/// The kind of the answer to a message whose kind doesn't read.
pub const UNREADABLE: u16 = ANSWER;

impl MessageKind {
    /// Every message kind, in declaration order.
    pub const ALL: &'static [MessageKind] = &[
        MessageKind::Ask,
        MessageKind::Apply,
        MessageKind::Undo,
        MessageKind::Redo,
        MessageKind::Open,
        MessageKind::Save,
        MessageKind::SetBudget,
        MessageKind::RecalcVolatile,
        MessageKind::Continue,
        MessageKind::KeepGoing,
        MessageKind::Stop,
        MessageKind::SetAccess,
    ];

    /// The request's number in the header (R110).
    pub const fn number(self) -> u16 {
        match self {
            MessageKind::Ask => 1,
            MessageKind::Apply => 2,
            MessageKind::Undo => 3,
            MessageKind::Redo => 4,
            MessageKind::Open => 5,
            MessageKind::Save => 6,
            MessageKind::SetBudget => 7,
            MessageKind::RecalcVolatile => 8,
            MessageKind::Continue => 9,
            MessageKind::KeepGoing => 10,
            MessageKind::Stop => 11,
            MessageKind::SetAccess => 12,
        }
    }

    /// The message kind a header number stands for.
    pub fn from_number(number: u16) -> Option<MessageKind> {
        MessageKind::ALL.iter().copied().find(|kind| kind.number() == number)
    }

    /// The name `SPEC.md` uses for this kind.
    pub const fn model_name(self) -> &'static str {
        match self {
            MessageKind::Ask => "ask",
            MessageKind::Apply => "apply",
            MessageKind::Undo => "undo",
            MessageKind::Redo => "redo",
            MessageKind::Open => "open",
            MessageKind::Save => "save",
            MessageKind::SetBudget => "set_budget",
            MessageKind::RecalcVolatile => "recalc_volatile",
            MessageKind::Continue => "continue",
            MessageKind::KeepGoing => "keep_going",
            MessageKind::Stop => "stop",
            MessageKind::SetAccess => "set_access",
        }
    }
}

/// R112: the six questions. Anything new is a seventh, not a change to these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuestionKind {
    /// The document's sheets, blocks and names.
    Outline,
    /// The cells in a block's visible rectangle.
    Window,
    /// Everything about one cell: value, formula, style, rule and flags.
    CellInfo,
    /// What a reference's text points at.
    Resolve,
    /// The value of a formula, worked out without storing it.
    Evaluate,
    /// Cells whose text or formula matches.
    Find,
    /// Where a style or validation rule is used.
    Uses,
    /// Where a named style is used.
    NamedStyleUses,
}

impl QuestionKind {
    /// Every question, in declaration order.
    pub const ALL: &'static [QuestionKind] = &[
        QuestionKind::Outline,
        QuestionKind::Window,
        QuestionKind::CellInfo,
        QuestionKind::Resolve,
        QuestionKind::Evaluate,
        QuestionKind::Find,
        QuestionKind::Uses,
        QuestionKind::NamedStyleUses,
    ];

    /// The question's part byte in its section (R110, R112).
    pub const fn number(self) -> u8 {
        match self {
            QuestionKind::Outline => 1,
            QuestionKind::Window => 2,
            QuestionKind::CellInfo => 3,
            QuestionKind::Resolve => 4,
            QuestionKind::Evaluate => 5,
            QuestionKind::Find => 6,
            QuestionKind::Uses => 7,
            QuestionKind::NamedStyleUses => 8,
        }
    }

    /// The question a part byte stands for.
    pub fn from_number(number: u8) -> Option<QuestionKind> {
        QuestionKind::ALL.iter().copied().find(|kind| kind.number() == number)
    }

    /// The name the spec uses for this question.
    pub const fn model_name(self) -> &'static str {
        match self {
            QuestionKind::Outline => "outline",
            QuestionKind::Window => "window",
            QuestionKind::CellInfo => "cell_info",
            QuestionKind::Resolve => "resolve",
            QuestionKind::Evaluate => "evaluate",
            QuestionKind::Find => "find",
            QuestionKind::Uses => "uses",
            QuestionKind::NamedStyleUses => "named_style_uses",
        }
    }
}

/// R111: a value's kind byte.
pub mod kind {
    /// Nothing.
    pub const EMPTY: u8 = 0;
    /// A number: 8 bytes.
    pub const NUMBER: u8 = 1;
    /// Text.
    pub const TEXT: u8 = 2;
    /// A boolean: 1 byte.
    pub const BOOLEAN: u8 = 3;
    /// A date.
    pub const DATE: u8 = 4;
    /// A time of day.
    pub const TIME: u8 = 5;
    /// A date and time.
    pub const DATETIME: u8 = 6;
    /// A duration.
    pub const DURATION: u8 = 7;
    /// An error value.
    pub const ERROR: u8 = 8;
    /// An Object.
    pub const OBJECT: u8 = 9;
    /// A List.
    pub const LIST: u8 = 10;
    /// An Array.
    pub const ARRAY: u8 = 11;
    /// A Table.
    pub const TABLE: u8 = 12;
    /// Write-only: an empty Grid, as a block's `data` only (R111).
    pub const EMPTY_GRID: u8 = 13;
    /// A formula, as its text, inside a value or as a slot (R111).
    pub const FORMULA: u8 = 14;
    /// A Table with calculated fields: a Table, then their formulas (R239).
    pub const CALCULATED_TABLE: u8 = 15;
}

/// R111: the flags byte, on every value sent on its own and in a window's
/// flags lane.
pub mod flag {
    /// The value is waiting to be recalculated.
    pub const STALE: u8 = 1;
    /// The value fails its validation rule.
    pub const FAILS_VALIDATION: u8 = 2;
    /// The cell is covered by another cell's spill.
    pub const UNDER_SPILL: u8 = 4;
    /// The cell has a comment.
    pub const HAS_COMMENT: u8 = 8;
    /// The cell holds a formula.
    pub const FORMULA: u8 = 16;
}

/// R111: where a reference starts, and its steps.
pub mod step {
    /// Root: none.
    pub const NO_ROOT: u8 = 0;
    /// Root: a block, by id.
    pub const BLOCK: u8 = 1;
    /// Root: a named item, by id.
    pub const NAME: u8 = 2;
    /// Step: an Object key.
    pub const KEY: u8 = 1;
    /// Step: a List item, by position.
    pub const ITEM: u8 = 2;
    /// Step: an Array element, by row and column.
    pub const ELEMENT: u8 = 3;
    /// Step: a Grid cell, by row and column.
    pub const CELL: u8 = 4;
    /// Step: a Table field and row.
    pub const FIELD: u8 = 5;
}

/// R112: a window's lanes, beyond kinds and values, which always come.
pub mod lane {
    /// Each cell's style id.
    pub const STYLES: u8 = 1;
    /// Each cell's flags byte.
    pub const FLAGS: u8 = 2;
    /// Each cell's validation rule id.
    pub const VALIDATIONS: u8 = 4;
    /// Every lane.
    pub const ALL: u8 = STYLES | FLAGS | VALIDATIONS;
}

/// R112: how `resolve` found the reference.
pub mod resolve {
    /// The reference resolves.
    pub const OK: u8 = 0;
    /// What it names doesn't exist.
    pub const MISSING: u8 = 1;
    /// What it pointed at was deleted.
    pub const DELETED: u8 = 2;
    /// It isn't bound to anything yet.
    pub const NOT_BOUND: u8 = 3;
    /// The text doesn't read as a reference.
    pub const BAD_TEXT: u8 = 4;
    /// What it points at: nothing.
    pub const NOTHING: u8 = 0;
    /// A region of a Grid.
    pub const GRID_REGION: u8 = 1;
    /// A field of a Table.
    pub const TABLE_FIELD: u8 = 2;
    /// A whole Table.
    pub const WHOLE_TABLE: u8 = 3;
    /// Items of a List.
    pub const LIST_ITEMS: u8 = 4;
    /// A region of an Array.
    pub const ARRAY_REGION: u8 = 5;
    /// A block property.
    pub const PROPERTY: u8 = 6;
    /// A named value.
    pub const NAMED_VALUE: u8 = 7;
    /// A whole block.
    pub const BLOCK: u8 = 8;
}

/// R112: `find`'s options.
pub mod find {
    /// Match upper and lower case exactly.
    pub const MATCH_CASE: u8 = 1;
    /// Match the whole text only.
    pub const WHOLE: u8 = 2;
    /// Look in formulas, not only in values.
    pub const FORMULAS: u8 = 4;
    /// Every option.
    pub const ALL: u8 = MATCH_CASE | WHOLE | FORMULAS;
}

/// R113: what an add made, in the answer to `apply`.
pub mod made {
    /// A block.
    pub const BLOCK: u8 = 1;
    /// A name.
    pub const NAME: u8 = 2;
    /// A sheet.
    pub const SHEET: u8 = 3;
    /// A comment.
    pub const COMMENT: u8 = 4;
    /// A style.
    pub const STYLE: u8 = 5;
    /// A validation rule.
    pub const VALIDATION: u8 = 6;
    /// A Table field.
    pub const FIELD: u8 = 7;
    /// A named style.
    pub const NAMED_STYLE: u8 = 8;
}

/// R113: an operation's byte is its place in SPEC.md's command list, from 1.
pub const OPERATIONS: &[CommandKind] = &[
    CommandKind::SetValue,
    CommandKind::SetFormula,
    CommandKind::SetProperty,
    CommandKind::RemoveProperty,
    CommandKind::SetStyle,
    CommandKind::SetValidation,
    CommandKind::AddBlock,
    CommandKind::RenameBlock,
    CommandKind::MoveBlock,
    CommandKind::RemoveBlock,
    CommandKind::AddName,
    CommandKind::ChangeName,
    CommandKind::RenameName,
    CommandKind::RemoveName,
    CommandKind::AddSheet,
    CommandKind::RenameSheet,
    CommandKind::RemoveSheet,
    CommandKind::AddComment,
    CommandKind::AddMessage,
    CommandKind::RemoveComment,
    CommandKind::InsertLines,
    CommandKind::DeleteLines,
    CommandKind::InsertRows,
    CommandKind::DeleteRows,
    CommandKind::SortRows,
    CommandKind::ReorderRows,
    CommandKind::CopyCells,
    CommandKind::SetLineStyle,
    CommandKind::SetLineSize,
    CommandKind::AddStyle,
    CommandKind::AddValidation,
    CommandKind::CopyBlock,
    CommandKind::InsertField,
    CommandKind::DeleteFields,
    CommandKind::RenameField,
    CommandKind::MoveField,
    CommandKind::InsertItems,
    CommandKind::DeleteItems,
    CommandKind::SetLineValidation,
    CommandKind::MoveCells,
    CommandKind::SetFilters,
    CommandKind::RenameProperty,
    CommandKind::SetComment,
    CommandKind::CopyBlocks,
    CommandKind::Fill,
    CommandKind::SetSheetHidden,
    CommandKind::SetSheetColor,
    CommandKind::MoveSheet,
    CommandKind::SetSheetLocked,
    CommandKind::SetSettings,
    CommandKind::AddNamedStyle,
    CommandKind::SetNamedStyle,
    CommandKind::RemoveNamedStyle,
    CommandKind::SetFieldFormula,
];

/// An operation's byte: its place in [`OPERATIONS`], from 1.
pub fn operation_byte(kind: CommandKind) -> u8 {
    OPERATIONS.iter().position(|&k| k == kind).map_or(0, |at| at as u8 + 1)
}

/// The operation a byte stands for.
pub fn operation_of(byte: u8) -> Option<CommandKind> {
    OPERATIONS.get(usize::from(byte).checked_sub(1)?).copied()
}

/// R110: the status byte: 0 is ok, then each engine error kind (R89) by its
/// place in `EngineErrorKind::ALL`, from 1.
pub const OK: u8 = 0;

/// The status byte for an engine error kind.
pub fn status_byte(kind: EngineErrorKind) -> u8 {
    EngineErrorKind::ALL
        .iter()
        .position(|&k| k == kind)
        .map_or(u8::MAX, |at| at as u8 + 1)
}

/// The status a byte stands for: ok, an engine error kind, or `None` when it reads as neither.
pub fn status_of(byte: u8) -> Option<Result<(), EngineErrorKind>> {
    if byte == OK {
        return Some(Ok(()));
    }
    EngineErrorKind::ALL.get(usize::from(byte) - 1).map(|&kind| Err(kind))
}

/// R111: an error kind's byte is its place in `ErrorKind::ALL`, from 1, as
/// the page numbers them (`#NULL!` is 1, `#DIV/0!` 2); 0 is free (gate 7).
pub fn error_byte(kind: ErrorKind) -> u8 {
    ErrorKind::ALL
        .iter()
        .position(|&k| k == kind)
        .map_or(0, |at| at as u8 + 1)
}

/// The error kind a byte stands for.
pub fn error_of(byte: u8) -> Option<ErrorKind> {
    ErrorKind::ALL.get(usize::from(byte).checked_sub(1)?).copied()
}

/// R110: writes a status: its byte, and for `unspecified` the open
/// question's number after it (P2), so the page can say which case is open.
pub fn write_status(w: &mut crate::wire::bytes::ByteWriter, status: Result<(), EngineError>) {
    match status {
        Ok(()) => w.u8(OK),
        Err(error) => {
            w.u8(status_byte(error.kind()));
            if let EngineError::Unspecified(question) = error {
                w.u32(question.number());
            }
        }
    }
}

/// Reads a status written by `write_status`. `not_built` comes back without
/// the name of the part, which stays inside the engine.
pub fn read_status(r: &mut crate::wire::bytes::ByteReader<'_>) -> Result<Result<(), EngineError>, EngineError> {
    let kind = match status_of(r.u8()?).ok_or_else(crate::wire::bytes::malformed)? {
        Ok(()) => return Ok(Ok(())),
        Err(kind) => kind,
    };
    let error = match kind {
        EngineErrorKind::Unspecified => {
            let number = r.u32()?;
            let question = Question::ALL
                .iter()
                .find(|q| q.number() == number)
                .ok_or_else(crate::wire::bytes::malformed)?;
            EngineError::Unspecified(*question)
        }
        EngineErrorKind::NotBuilt => EngineError::NotBuilt("elsewhere"),
        EngineErrorKind::NameTaken => EngineError::NameTaken,
        EngineErrorKind::InvalidBlockName => EngineError::InvalidBlockName,
        EngineErrorKind::InvalidName => EngineError::InvalidName,
        EngineErrorKind::InvalidShape => EngineError::InvalidShape,
        EngineErrorKind::InvalidReference => EngineError::InvalidReference,
        EngineErrorKind::UnnamedBlock => EngineError::UnnamedBlock,
        EngineErrorKind::MissingBlock => EngineError::MissingBlock,
        EngineErrorKind::MissingSheet => EngineError::MissingSheet,
        EngineErrorKind::MissingField => EngineError::MissingField,
        EngineErrorKind::MissingProperty => EngineError::MissingProperty,
        EngineErrorKind::GridNotAllowed => EngineError::GridNotAllowed,
        EngineErrorKind::TooDeep => EngineError::TooDeep,
        EngineErrorKind::OutOfRange => EngineError::OutOfRange,
        EngineErrorKind::Cycle => EngineError::Cycle,
        EngineErrorKind::DeletedReference => EngineError::DeletedReference,
        EngineErrorKind::InvalidFormat => EngineError::InvalidFormat,
        EngineErrorKind::MissingStyle => EngineError::MissingStyle,
        EngineErrorKind::MissingValidation => EngineError::MissingValidation,
        EngineErrorKind::MissingComment => EngineError::MissingComment,
        EngineErrorKind::InvalidFormula => EngineError::InvalidFormula,
        EngineErrorKind::RecordMismatch => EngineError::RecordMismatch,
        EngineErrorKind::Timeout => EngineError::Timeout,
        EngineErrorKind::OutsideTable => EngineError::OutsideTable,
        EngineErrorKind::Held => EngineError::Held,
        EngineErrorKind::NotAGridFile => EngineError::NotAGridFile,
        EngineErrorKind::DamagedFile => EngineError::DamagedFile,
        EngineErrorKind::NewerFile => EngineError::NewerFile,
        EngineErrorKind::BlockLocked => EngineError::BlockLocked,
        EngineErrorKind::SheetLocked => EngineError::SheetLocked,
        EngineErrorKind::OwnerOnly => EngineError::OwnerOnly,
        EngineErrorKind::MissingNamedStyle => EngineError::MissingNamedStyle,
        EngineErrorKind::CalculatedField => EngineError::CalculatedField,
        EngineErrorKind::InvalidNeighbour => EngineError::InvalidNeighbour,
    };
    Ok(Err(error))
}
