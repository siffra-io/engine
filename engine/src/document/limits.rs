//! R90: the limits for now.

/// Nesting up to 16 levels deep (R22, R134). A block counts as the first level.
pub(crate) const MAX_DEPTH: usize = 16;

/// A Grid has up to 1,048,576 rows (R90).
pub(crate) const GRID_ROWS: u32 = 1_048_576;

/// A Grid has up to 16,384 columns (R90).
pub(crate) const GRID_COLUMNS: u32 = 16_384;

/// A row height or column width is a whole number of 8 px steps that fits
/// one byte, so up to 255 (2,040 px). A larger one answers `out_of_range`
/// (R219).
pub(crate) const LINE_SIZE_MAX: u32 = 255;

/// R219: a size that fits, or `out_of_range`.
pub(crate) fn line_size(units: Option<u32>) -> Result<Option<u32>, crate::error::EngineError> {
    match units {
        Some(units) if units > LINE_SIZE_MAX => Err(crate::error::EngineError::OutOfRange),
        units => Ok(units),
    }
}

/// A formula's text has up to 8,192 characters (R90). Longer text answers
/// `out_of_range`.
pub(crate) const MAX_FORMULA_CHARS: usize = 8_192;

/// Formula nesting goes up to 64 levels: each group, function call, array
/// literal and unary operator (`-`, `+`, `%`) adds one. Deeper answers
/// `too_deep` (R90, gate 5).
pub(crate) const MAX_FORMULA_DEPTH: usize = 64;

/// An Array has up to 1,048,576 elements in all, and a Grid's rows and columns
/// (R20, R90).
pub(crate) const ARRAY_ELEMENTS: usize = 1_048_576;
