//! R238: the host's formatter. The engine has no number formatter of its
//! own: where a function needs a value written as a cell shows it (TEXT,
//! FIXED), it asks its host, the way it asks for the clock, and the host
//! answers with the formatter cells are drawn with. The formatter is handed
//! to the engine when it is made; nothing here is global (R131).

/// The value to write. Dates and times are the engine's own numbers (R88):
/// days since 1970-01-01, milliseconds since midnight, milliseconds since
/// 1970-01-01, and milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FormatValue<'a> {
    Number(f64),
    Date(f64),
    Time(f64),
    DateTime(f64),
    Duration(f64),
    Text(&'a str),
}

// Only the wasm entry has a host to ask today; a native host comes with the
// desktop app.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
impl FormatValue<'_> {
    /// The kind's number in the import (`env.format`).
    pub(crate) fn kind(&self) -> u32 {
        match self {
            FormatValue::Number(_) => 0,
            FormatValue::Date(_) => 1,
            FormatValue::Time(_) => 2,
            FormatValue::DateTime(_) => 3,
            FormatValue::Duration(_) => 4,
            FormatValue::Text(_) => 5,
        }
    }

    /// The number the kind carries; 0 for Text.
    pub(crate) fn number(&self) -> f64 {
        match *self {
            FormatValue::Number(n)
            | FormatValue::Date(n)
            | FormatValue::Time(n)
            | FormatValue::DateTime(n)
            | FormatValue::Duration(n) => n,
            FormatValue::Text(_) => 0.0,
        }
    }
}

/// One question to the host: this value, in this format code. An empty code
/// is Automatic, what a cell with no format shows. `now` is the
/// recalculation's local wall clock in milliseconds, for a cell
/// format that reads it; NaN when the app sent none.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) struct FormatAsk<'a> {
    pub(crate) code: &'a str,
    pub(crate) value: FormatValue<'a>,
    /// The code is the format of the cell the value was read from (TEXT
    /// with no format): where the cell would ignore it, so does the host.
    pub(crate) cell: bool,
    pub(crate) now: f64,
}

/// The host's formatter: the text, or `None` when the code is not a format
/// code.
pub(crate) type Formatter = fn(&FormatAsk<'_>) -> Option<String>;
