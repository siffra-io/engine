//! Every kind the code declares, with the name `SPEC.md` uses for it. The drift
//! check (P4, `tests/p4_drift.rs`) compares these lists with `SPEC.md`.
//!
//! Each list is written out by hand: P4 allows no `macro_rules!`, so no type
//! is declared out of the check's sight.

/// R20: the value kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueKind {
    /// No value: an empty cell or slot.
    Empty,
    /// One text, number, boolean, date, time or duration (see [`LiteralKind`]).
    Literal,
    /// An error value such as `#DIV/0!` (see [`ErrorKind`]).
    Error,
    /// Named keys, each holding a value: a block's properties.
    Object,
    /// An ordered list of values, one per item.
    List,
    /// A rectangle of values without names, rows by columns.
    Array,
    /// Rows of records under named fields.
    Table,
    /// Cells addressed by column letter and row number.
    Grid,
    /// R181: a function value, only while a formula is worked out.
    Function,
}

impl ValueKind {
    /// Every kind a stored value can have (R20), in declaration order. A
    /// function value (R181) is never stored, so it isn't one of them.
    pub const ALL: &'static [ValueKind] = &[
        ValueKind::Empty,
        ValueKind::Literal,
        ValueKind::Error,
        ValueKind::Object,
        ValueKind::List,
        ValueKind::Array,
        ValueKind::Table,
        ValueKind::Grid,
    ];

    /// The name `SPEC.md` uses for this kind.
    pub const fn model_name(self) -> &'static str {
        match self {
            ValueKind::Empty => "Empty",
            ValueKind::Literal => "Literal",
            ValueKind::Error => "Error",
            ValueKind::Object => "Object",
            ValueKind::List => "List",
            ValueKind::Array => "Array",
            ValueKind::Table => "Table",
            ValueKind::Grid => "Grid",
            ValueKind::Function => "Function",
        }
    }
}

/// R20: the kinds a Literal can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LiteralKind {
    /// Text.
    Text,
    /// A 64-bit floating-point number.
    Number,
    /// `TRUE` or `FALSE`.
    Boolean,
    /// A calendar date with no time zone (R88).
    Date,
    /// A time of day with no time zone (R88).
    Time,
    /// A date and a time of day with no time zone (R88).
    DateTime,
    /// A length of time (R88).
    Duration,
}

impl LiteralKind {
    /// Every variant, in declaration order.
    pub const ALL: &'static [LiteralKind] = &[
        LiteralKind::Text,
        LiteralKind::Number,
        LiteralKind::Boolean,
        LiteralKind::Date,
        LiteralKind::Time,
        LiteralKind::DateTime,
        LiteralKind::Duration,
    ];

    /// The name `SPEC.md` uses for this kind.
    pub const fn model_name(self) -> &'static str {
        match self {
            LiteralKind::Text => "text",
            LiteralKind::Number => "number",
            LiteralKind::Boolean => "boolean",
            LiteralKind::Date => "date",
            LiteralKind::Time => "time",
            LiteralKind::DateTime => "datetime",
            LiteralKind::Duration => "duration",
        }
    }
}

/// R89: the error kinds an Error value can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// `#NULL!`: two ranges that don't meet.
    Null,
    /// `#DIV/0!`: a division by zero.
    Div0,
    /// `#VALUE!`: a value of the wrong kind.
    Value,
    /// `#REF!`: a reference to something that is gone.
    Ref,
    /// `#NAME?`: a name nothing answers to.
    Name,
    /// `#NUM!`: a number out of range or a calculation that can't finish.
    Num,
    /// `#N/A`: no value is available, such as a lookup that finds nothing.
    NotAvailable,
    /// `#SPILL!`: a result that can't spill into its area.
    Spill,
    /// `#CALC!`: a calculation the engine can't carry out, such as an empty result.
    Calc,
    /// `#CYCLE!`: a formula that depends on itself.
    Cycle,
}

impl ErrorKind {
    /// Every variant, in declaration order.
    pub const ALL: &'static [ErrorKind] = &[
        ErrorKind::Null,
        ErrorKind::Div0,
        ErrorKind::Value,
        ErrorKind::Ref,
        ErrorKind::Name,
        ErrorKind::Num,
        ErrorKind::NotAvailable,
        ErrorKind::Spill,
        ErrorKind::Calc,
        ErrorKind::Cycle,
    ];

    /// The name `SPEC.md` uses for this kind.
    pub const fn model_name(self) -> &'static str {
        match self {
            ErrorKind::Null => "#NULL!",
            ErrorKind::Div0 => "#DIV/0!",
            ErrorKind::Value => "#VALUE!",
            ErrorKind::Ref => "#REF!",
            ErrorKind::Name => "#NAME?",
            ErrorKind::Num => "#NUM!",
            ErrorKind::NotAvailable => "#N/A",
            ErrorKind::Spill => "#SPILL!",
            ErrorKind::Calc => "#CALC!",
            ErrorKind::Cycle => "#CYCLE!",
        }
    }
}

/// R89: the engine error kinds a request can be answered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineErrorKind {
    /// The engine doesn't do this yet.
    NotBuilt,
    /// No rule covers this case yet (P2).
    Unspecified,
    /// The name is already used in its scope.
    NameTaken,
    /// The text can't be a block name (R13).
    InvalidBlockName,
    /// The text can't be a name, key or field name.
    InvalidName,
    /// The value doesn't have the shape the request needs.
    InvalidShape,
    /// The text or steps don't make a reference.
    InvalidReference,
    /// The block has no name, so it has no display text (R41).
    UnnamedBlock,
    /// No block has this id or name.
    MissingBlock,
    /// No sheet has this id or name.
    MissingSheet,
    /// The Table has no such field.
    MissingField,
    /// The block has no such property.
    MissingProperty,
    /// A Grid can't be created here.
    GridNotAllowed,
    /// Blocks would nest deeper than the limit.
    TooDeep,
    /// A position or size is outside what the value allows.
    OutOfRange,
    /// The change would make a cycle (R50).
    Cycle,
    /// The reference points at something that was deleted (R42).
    DeletedReference,
    /// The number format code doesn't read (R61).
    InvalidFormat,
    /// No style has this id (R60).
    MissingStyle,
    /// No validation rule has this id (R65).
    MissingValidation,
    /// No comment has this id (R67).
    MissingComment,
    /// The formula text doesn't read (R55).
    InvalidFormula,
    /// An undo or redo record doesn't fit the document (R104).
    RecordMismatch,
    /// The work ran past its time limit (R90).
    Timeout,
    /// A same-row reference such as `[@Start]` used outside a Table.
    OutsideTable,
    /// A recalculation ran past its time guard and is held (R187).
    Held,
    /// The bytes are not a `.grid` file.
    NotAGridFile,
    /// The `.grid` file is damaged.
    DamagedFile,
    /// The `.grid` file needs a newer engine.
    NewerFile,
    /// The block is locked.
    BlockLocked,
    /// The sheet is locked.
    SheetLocked,
    /// Only the workbook's owner may do this.
    OwnerOnly,
    /// No named style has this id.
    MissingNamedStyle,
    /// The cell belongs to a calculated field: its content is the field's
    /// formula.
    CalculatedField,
    /// `PREVIOUS` and `NEXT` take one `[@Field]` and how many rows.
    InvalidNeighbour,
}

impl EngineErrorKind {
    /// Every variant, in declaration order.
    pub const ALL: &'static [EngineErrorKind] = &[
        EngineErrorKind::NotBuilt,
        EngineErrorKind::Unspecified,
        EngineErrorKind::NameTaken,
        EngineErrorKind::InvalidBlockName,
        EngineErrorKind::InvalidName,
        EngineErrorKind::InvalidShape,
        EngineErrorKind::InvalidReference,
        EngineErrorKind::UnnamedBlock,
        EngineErrorKind::MissingBlock,
        EngineErrorKind::MissingSheet,
        EngineErrorKind::MissingField,
        EngineErrorKind::MissingProperty,
        EngineErrorKind::GridNotAllowed,
        EngineErrorKind::TooDeep,
        EngineErrorKind::OutOfRange,
        EngineErrorKind::Cycle,
        EngineErrorKind::DeletedReference,
        EngineErrorKind::InvalidFormat,
        EngineErrorKind::MissingStyle,
        EngineErrorKind::MissingValidation,
        EngineErrorKind::MissingComment,
        EngineErrorKind::InvalidFormula,
        EngineErrorKind::RecordMismatch,
        EngineErrorKind::Timeout,
        EngineErrorKind::OutsideTable,
        EngineErrorKind::Held,
        EngineErrorKind::NotAGridFile,
        EngineErrorKind::DamagedFile,
        EngineErrorKind::NewerFile,
        EngineErrorKind::BlockLocked,
        EngineErrorKind::SheetLocked,
        EngineErrorKind::OwnerOnly,
        EngineErrorKind::MissingNamedStyle,
        EngineErrorKind::CalculatedField,
        EngineErrorKind::InvalidNeighbour,
    ];

    /// The name `SPEC.md` uses for this kind.
    pub const fn model_name(self) -> &'static str {
        match self {
            EngineErrorKind::NotBuilt => "not_built",
            EngineErrorKind::Unspecified => "unspecified",
            EngineErrorKind::NameTaken => "name_taken",
            EngineErrorKind::InvalidBlockName => "invalid_block_name",
            EngineErrorKind::InvalidName => "invalid_name",
            EngineErrorKind::InvalidShape => "invalid_shape",
            EngineErrorKind::InvalidReference => "invalid_reference",
            EngineErrorKind::UnnamedBlock => "unnamed_block",
            EngineErrorKind::MissingBlock => "missing_block",
            EngineErrorKind::MissingSheet => "missing_sheet",
            EngineErrorKind::MissingField => "missing_field",
            EngineErrorKind::MissingProperty => "missing_property",
            EngineErrorKind::GridNotAllowed => "grid_not_allowed",
            EngineErrorKind::TooDeep => "too_deep",
            EngineErrorKind::OutOfRange => "out_of_range",
            EngineErrorKind::Cycle => "cycle",
            EngineErrorKind::DeletedReference => "deleted_reference",
            EngineErrorKind::InvalidFormat => "invalid_format",
            EngineErrorKind::MissingStyle => "missing_style",
            EngineErrorKind::MissingValidation => "missing_validation",
            EngineErrorKind::MissingComment => "missing_comment",
            EngineErrorKind::InvalidFormula => "invalid_formula",
            EngineErrorKind::RecordMismatch => "record_mismatch",
            EngineErrorKind::Timeout => "timeout",
            EngineErrorKind::OutsideTable => "outside_table",
            EngineErrorKind::Held => "held",
            EngineErrorKind::NotAGridFile => "not_a_grid_file",
            EngineErrorKind::DamagedFile => "damaged_file",
            EngineErrorKind::NewerFile => "newer_file",
            EngineErrorKind::BlockLocked => "block_locked",
            EngineErrorKind::SheetLocked => "sheet_locked",
            EngineErrorKind::OwnerOnly => "owner_only",
            EngineErrorKind::MissingNamedStyle => "missing_named_style",
            EngineErrorKind::CalculatedField => "calculated_field",
            EngineErrorKind::InvalidNeighbour => "invalid_neighbour",
        }
    }
}

/// The commands the engine takes (P4, SPEC.md "Commands"): the three that
/// change the document (`apply`, `undo`, `redo`), the two settings, which are
/// never in a transaction or a record (R106), and the operations a transaction
/// holds (R100).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandKind {
    /// Apply a transaction of operations as one step.
    Apply,
    /// Undo the last applied step.
    Undo,
    /// Redo the last undone step.
    Redo,
    /// Open a `.grid` file.
    Open,
    /// Save the document as a `.grid` file.
    Save,
    /// Set the time budget for each recalculation slice.
    SetBudget,
    /// Recalculate volatile formulas such as `NOW()`.
    RecalcVolatile,
    /// Run the next slice of a recalculation.
    Continue,
    /// Let a held recalculation run on past its time guard.
    KeepGoing,
    /// Stop a running or held recalculation.
    Stop,
    /// Set a cell's or slot's value.
    SetValue,
    /// Set a cell's or slot's formula.
    SetFormula,
    /// Set a block property.
    SetProperty,
    /// Remove a block property.
    RemoveProperty,
    /// Set the style of cells.
    SetStyle,
    /// Set the validation rule of cells.
    SetValidation,
    /// Add a block.
    AddBlock,
    /// Rename a block.
    RenameBlock,
    /// Move a block to another parent or sheet.
    MoveBlock,
    /// Remove a block.
    RemoveBlock,
    /// Add a workbook name.
    AddName,
    /// Change what a workbook name holds.
    ChangeName,
    /// Rename a workbook name.
    RenameName,
    /// Remove a workbook name.
    RemoveName,
    /// Add a sheet.
    AddSheet,
    /// Rename a sheet.
    RenameSheet,
    /// Remove a sheet.
    RemoveSheet,
    /// Add a comment thread to a cell.
    AddComment,
    /// Add a message to a comment thread.
    AddMessage,
    /// Remove a comment thread.
    RemoveComment,
    /// Insert rows or columns into a Grid.
    InsertLines,
    /// Delete rows or columns from a Grid.
    DeleteLines,
    /// Insert rows into a Table.
    InsertRows,
    /// Delete rows from a Table.
    DeleteRows,
    /// Sort a Table's rows.
    SortRows,
    /// Put a Table's rows in a given order.
    ReorderRows,
    /// Copy cells from one place to another.
    CopyCells,
    /// Set the style of whole rows or columns.
    SetLineStyle,
    /// Set the height of rows or the width of columns.
    SetLineSize,
    /// Add a style to the style dictionary.
    AddStyle,
    /// Add a validation rule.
    AddValidation,
    /// Copy a block.
    CopyBlock,
    /// Insert a field into a Table.
    InsertField,
    /// Delete fields from a Table.
    DeleteFields,
    /// Rename a Table field.
    RenameField,
    /// Move a Table field to another position.
    MoveField,
    /// Insert items into a List.
    InsertItems,
    /// Delete items from a List.
    DeleteItems,
    /// Set the validation rule of whole Grid lines or Table fields.
    SetLineValidation,
    /// Move cells; references and rules follow them.
    MoveCells,
    /// Set a Table's filters.
    SetFilters,
    /// Rename a block property; formulas that read it follow.
    RenameProperty,
    /// Set a comment thread's text and state.
    SetComment,
    /// Copy several blocks at once; references between them point at the copies.
    CopyBlocks,
    /// Fill cells by copying or by continuing a series.
    Fill,
    /// Hide or show a sheet.
    SetSheetHidden,
    /// Set a sheet's tab color.
    SetSheetColor,
    /// Move a sheet to another place in the tab order.
    MoveSheet,
    /// Set who is asking: someone who isn't the owner, the owner, or the owner
    /// editing locked parts (R221).
    SetAccess,
    /// Lock or unlock a sheet.
    SetSheetLocked,
    /// Set the workbook's settings.
    SetSettings,
    /// Add a named style.
    AddNamedStyle,
    /// Change a named style.
    SetNamedStyle,
    /// Remove a named style.
    RemoveNamedStyle,
    /// Set, change or remove a Table field's formula.
    SetFieldFormula,
}

impl CommandKind {
    /// Every command.
    pub const ALL: &'static [CommandKind] = &[
        CommandKind::Apply,
        CommandKind::Undo,
        CommandKind::Redo,
        CommandKind::Open,
        CommandKind::Save,
        CommandKind::SetBudget,
        CommandKind::RecalcVolatile,
        CommandKind::Continue,
        CommandKind::KeepGoing,
        CommandKind::Stop,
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
        CommandKind::SetAccess,
        CommandKind::SetSheetLocked,
        CommandKind::SetSettings,
        CommandKind::AddNamedStyle,
        CommandKind::SetNamedStyle,
        CommandKind::RemoveNamedStyle,
        CommandKind::SetFieldFormula,
    ];

    /// The name `SPEC.md` uses for this command.
    pub const fn model_name(self) -> &'static str {
        match self {
            CommandKind::Apply => "apply",
            CommandKind::Undo => "undo",
            CommandKind::Redo => "redo",
            CommandKind::Open => "open",
            CommandKind::Save => "save",
            CommandKind::SetBudget => "set_budget",
            CommandKind::RecalcVolatile => "recalc_volatile",
            CommandKind::Continue => "continue",
            CommandKind::KeepGoing => "keep_going",
            CommandKind::Stop => "stop",
            CommandKind::SetValue => "set_value",
            CommandKind::SetFormula => "set_formula",
            CommandKind::SetProperty => "set_property",
            CommandKind::RemoveProperty => "remove_property",
            CommandKind::SetStyle => "set_style",
            CommandKind::SetValidation => "set_validation",
            CommandKind::AddBlock => "add_block",
            CommandKind::RenameBlock => "rename_block",
            CommandKind::MoveBlock => "move_block",
            CommandKind::RemoveBlock => "remove_block",
            CommandKind::AddName => "add_name",
            CommandKind::ChangeName => "change_name",
            CommandKind::RenameName => "rename_name",
            CommandKind::RemoveName => "remove_name",
            CommandKind::AddSheet => "add_sheet",
            CommandKind::RenameSheet => "rename_sheet",
            CommandKind::RemoveSheet => "remove_sheet",
            CommandKind::AddComment => "add_comment",
            CommandKind::AddMessage => "add_message",
            CommandKind::RemoveComment => "remove_comment",
            CommandKind::InsertLines => "insert_lines",
            CommandKind::DeleteLines => "delete_lines",
            CommandKind::InsertRows => "insert_rows",
            CommandKind::DeleteRows => "delete_rows",
            CommandKind::SortRows => "sort_rows",
            CommandKind::ReorderRows => "reorder_rows",
            CommandKind::CopyCells => "copy_cells",
            CommandKind::SetLineStyle => "set_line_style",
            CommandKind::SetLineSize => "set_line_size",
            CommandKind::AddStyle => "add_style",
            CommandKind::AddValidation => "add_validation",
            CommandKind::CopyBlock => "copy_block",
            CommandKind::InsertField => "insert_field",
            CommandKind::DeleteFields => "delete_fields",
            CommandKind::RenameField => "rename_field",
            CommandKind::MoveField => "move_field",
            CommandKind::InsertItems => "insert_items",
            CommandKind::DeleteItems => "delete_items",
            CommandKind::SetLineValidation => "set_line_validation",
            CommandKind::MoveCells => "move_cells",
            CommandKind::SetFilters => "set_filters",
            CommandKind::RenameProperty => "rename_property",
            CommandKind::SetComment => "set_comment",
            CommandKind::CopyBlocks => "copy_blocks",
            CommandKind::Fill => "fill",
            CommandKind::SetSheetHidden => "set_sheet_hidden",
            CommandKind::SetSheetColor => "set_sheet_color",
            CommandKind::MoveSheet => "move_sheet",
            CommandKind::SetAccess => "set_access",
            CommandKind::SetSheetLocked => "set_sheet_locked",
            CommandKind::SetSettings => "set_settings",
            CommandKind::AddNamedStyle => "add_named_style",
            CommandKind::SetNamedStyle => "set_named_style",
            CommandKind::RemoveNamedStyle => "remove_named_style",
            CommandKind::SetFieldFormula => "set_field_formula",
        }
    }
}
