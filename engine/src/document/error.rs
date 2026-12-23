//! The errors the engine answers a request with (R89).

use crate::kinds::EngineErrorKind;

/// A request the engine did not carry out (R89).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// A later milestone builds this. Names the part that is missing.
    NotBuilt(&'static str),
    /// No rule covers this case yet (P2). Points at the open question in
    /// `SPEC.md` that asks it.
    Unspecified(Question),
    /// R12, R10, R25: the name is already taken.
    NameTaken,
    /// R11, R13: a block name that can't be used, or a `_name` that isn't text.
    InvalidBlockName,
    /// R10, R25: an empty sheet or field name, or one with a space at the start
    /// or end.
    InvalidName,
    /// R20: a ragged Array, or a Table row of the wrong length.
    InvalidShape,
    /// R41: display text that doesn't read as an address, or a step that
    /// doesn't fit the value it lands on.
    InvalidReference,
    /// R41: display text asked for a block that has no `_name`.
    UnnamedBlock,
    /// No block has this id.
    MissingBlock,
    /// No sheet has this id.
    MissingSheet,
    /// No field has this id.
    MissingField,
    /// R41: the Object has no such key.
    MissingProperty,
    /// R21: a Grid anywhere but a block's `data`.
    GridNotAllowed,
    /// R22, R90: nesting past the depth limit.
    TooDeep,
    /// A position outside a value, or a size past the limits (R90), or an
    /// insert that would push something past a Grid's edge (R42).
    OutOfRange,
    /// R50: named items whose references lead back to themselves.
    Cycle,
    /// R42: a reference into Grid rows or columns that were deleted.
    DeletedReference,
    /// R61: a number format whose shape is wrong.
    InvalidFormat,
    /// R60: a style id the dictionary doesn't have.
    MissingStyle,
    /// R65: a validation id the table doesn't have.
    MissingValidation,
    /// R67: a comment id the document doesn't have.
    MissingComment,
    /// R55: formula text that doesn't parse.
    InvalidFormula,
    /// R104: a change record whose starting side doesn't match the document.
    RecordMismatch,
    /// R90: the time budget ran out before recalculation finished. The work
    /// not done is dropped; the slots not reached stay marked stale.
    Timeout,
    /// R153: `[@Field]` typed in a formula that isn't in a Table, so there is
    /// no row for it to read (the app says it works only inside a Table).
    OutsideTable,
    /// R187: the run waits on a formula the time guard stopped: the
    /// answer says which, and `keep_going` or `stop` goes on.
    Held,
    /// R199: the bytes don't start with a `GRID` header.
    NotAGridFile,
    /// R199: a file whose checksum, framing or contents don't read, or whose
    /// document R10 to R67 would refuse.
    DamagedFile,
    /// R197: a file of a newer major version, or with a must-understand
    /// part this engine doesn't know.
    NewerFile,
    /// R221: a locked block stopped the operation.
    BlockLocked,
    /// R222: a locked sheet stopped the operation.
    SheetLocked,
    /// R221, R222: locking or unlocking asked by someone who isn't the
    /// workbook's owner.
    OwnerOnly,
    /// R225, R226: a named style id the table doesn't have, or a removed
    /// one where a live one is needed.
    MissingNamedStyle,
    /// R239: a write to a calculated cell, whose content is its field's
    /// formula.
    CalculatedField,
    /// R241: `PREVIOUS` or `NEXT` given anything but one `[@Field]` and a
    /// whole number of 1 or more.
    InvalidNeighbour,
}

impl EngineError {
    /// The engine error kind this error answers with.
    pub const fn kind(self) -> EngineErrorKind {
        match self {
            EngineError::NotBuilt(_) => EngineErrorKind::NotBuilt,
            EngineError::Unspecified(_) => EngineErrorKind::Unspecified,
            EngineError::NameTaken => EngineErrorKind::NameTaken,
            EngineError::InvalidBlockName => EngineErrorKind::InvalidBlockName,
            EngineError::InvalidName => EngineErrorKind::InvalidName,
            EngineError::InvalidShape => EngineErrorKind::InvalidShape,
            EngineError::InvalidReference => EngineErrorKind::InvalidReference,
            EngineError::UnnamedBlock => EngineErrorKind::UnnamedBlock,
            EngineError::MissingBlock => EngineErrorKind::MissingBlock,
            EngineError::MissingSheet => EngineErrorKind::MissingSheet,
            EngineError::MissingField => EngineErrorKind::MissingField,
            EngineError::MissingProperty => EngineErrorKind::MissingProperty,
            EngineError::GridNotAllowed => EngineErrorKind::GridNotAllowed,
            EngineError::TooDeep => EngineErrorKind::TooDeep,
            EngineError::OutOfRange => EngineErrorKind::OutOfRange,
            EngineError::Cycle => EngineErrorKind::Cycle,
            EngineError::DeletedReference => EngineErrorKind::DeletedReference,
            EngineError::InvalidFormat => EngineErrorKind::InvalidFormat,
            EngineError::MissingStyle => EngineErrorKind::MissingStyle,
            EngineError::MissingValidation => EngineErrorKind::MissingValidation,
            EngineError::MissingComment => EngineErrorKind::MissingComment,
            EngineError::InvalidFormula => EngineErrorKind::InvalidFormula,
            EngineError::RecordMismatch => EngineErrorKind::RecordMismatch,
            EngineError::Timeout => EngineErrorKind::Timeout,
            EngineError::OutsideTable => EngineErrorKind::OutsideTable,
            EngineError::Held => EngineErrorKind::Held,
            EngineError::NotAGridFile => EngineErrorKind::NotAGridFile,
            EngineError::DamagedFile => EngineErrorKind::DamagedFile,
            EngineError::NewerFile => EngineErrorKind::NewerFile,
            EngineError::BlockLocked => EngineErrorKind::BlockLocked,
            EngineError::SheetLocked => EngineErrorKind::SheetLocked,
            EngineError::OwnerOnly => EngineErrorKind::OwnerOnly,
            EngineError::MissingNamedStyle => EngineErrorKind::MissingNamedStyle,
            EngineError::CalculatedField => EngineErrorKind::CalculatedField,
            EngineError::InvalidNeighbour => EngineErrorKind::InvalidNeighbour,
        }
    }
}

/// The open questions in `SPEC.md` that code returns `unspecified` for (P2).
/// The drift check makes sure every number here is listed there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// 49: a date, time, datetime or duration joined with `&` as text.
    TemporalArithmetic,
    /// 51: operators on Objects, Tables and Grids.
    Containers,
    /// 53: a spill whose own cells feed it back.
    SpillEdges,
    /// 54: validation objects whose fields don't fit.
    ValidationFit,
    /// 62: copying cells into or out of a Table, an Array or a List.
    CopyBeyondGrids,
    /// 63: a message that doesn't read: a bad header, length, kind, section,
    /// value or reference (step 7).
    Malformed,
    /// 65: a date or time that doesn't fit its 4 bytes (step 7).
    WideDates,
    /// 67: a stored range with relative parts, which the parser never
    /// stores, in the reference shape (step 7).
    RangeShapes,
    /// 72: sorting a Table by a field that holds formulas.
    SortByFormula,
    /// 73: an address that steps into a formula's result.
    IntoFormulaResult,
}

impl Question {
    /// The question's number under "Open questions" in `SPEC.md`.
    pub const fn number(self) -> u32 {
        match self {
            Question::TemporalArithmetic => 49,
            Question::Containers => 51,
            Question::SpillEdges => 53,
            Question::ValidationFit => 54,
            Question::CopyBeyondGrids => 62,
            Question::Malformed => 63,
            Question::WideDates => 65,
            Question::RangeShapes => 67,
            Question::SortByFormula => 72,
            Question::IntoFormulaResult => 73,
        }
    }

    /// Every open question, in declaration order.
    pub const ALL: &'static [Question] = &[
        Question::TemporalArithmetic,
        Question::Containers,
        Question::SpillEdges,
        Question::ValidationFit,
        Question::CopyBeyondGrids,
        Question::Malformed,
        Question::WideDates,
        Question::RangeShapes,
        Question::SortByFormula,
        Question::IntoFormulaResult,
    ];
}

/// Shorthand for an `unspecified` answer.
pub(crate) const fn unspecified<T>(question: Question) -> Result<T, EngineError> {
    Err(EngineError::Unspecified(question))
}
