//! Same answers: each formula's result in the engine against the last
//! result Excel saved, and when they differ, why.

use siffra_engine::ErrorKind;

use crate::read::Plain;
use crate::wire::{Drawn, Why};

include!(concat!(env!("OUT_DIR"), "/not_built.rs"));

/// Excel's serial for 1970-01-01 (days since 1899-12-30).
const EPOCH_SERIAL: f64 = 25_569.0;
const DAY_MS: f64 = 86_400_000.0;

/// Why a formula's result differs from Excel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cause {
    /// It reads a cell whose result already differs.
    Follows,
    /// It calls a function the engine hasn't built yet (R59a).
    NotBuilt,
    /// It calls a function Grid doesn't have: `#NAME?`.
    NoSuchFunction,
    /// It calls NOW, TODAY or RAND: the answer is meant to change.
    Volatile,
    /// An Excel habit the importer doesn't rewrite yet (step 2).
    Rewrite(&'static str),
    /// A rule where Grid knowingly differs from Excel.
    GridRule(&'static str),
    /// Excel's own file was already wrong: its saved value is out of date.
    Stale,
    /// Everything else: the importer is the first suspect.
    Importer,
}

impl Cause {
    pub fn label(self) -> String {
        match self {
            Cause::Follows => "follows a cell that differs".into(),
            Cause::NotBuilt => "function not built".into(),
            Cause::NoSuchFunction => "function Grid doesn't have".into(),
            Cause::Volatile => "volatile (NOW, TODAY, RAND)".into(),
            Cause::Rewrite(what) => format!("missing rewrite: {what}"),
            Cause::GridRule(what) => format!("Grid rule: {what}"),
            Cause::Stale => "Excel's saved value is out of date (the formula is #REF!)".into(),
            Cause::Importer => "importer".into(),
        }
    }
}

/// Excel's text for an engine error kind.
pub fn error_text(kind: ErrorKind) -> &'static str {
    match kind {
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

/// The engine's error kind for Excel's error text.
pub fn error_kind(text: &str) -> ErrorKind {
    match text {
        "#NULL!" => ErrorKind::Null,
        "#DIV/0!" => ErrorKind::Div0,
        "#VALUE!" => ErrorKind::Value,
        "#REF!" => ErrorKind::Ref,
        "#NAME?" => ErrorKind::Name,
        "#NUM!" => ErrorKind::Num,
        "#SPILL!" => ErrorKind::Spill,
        "#CALC!" => ErrorKind::Calc,
        // `#N/A`, and `#GETTING_DATA`, which only means "not here yet".
        _ => ErrorKind::NotAvailable,
    }
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// The engine's value as an Excel serial, where it is a number of any kind.
fn serial(drawn: &Drawn) -> Option<f64> {
    match drawn {
        Drawn::Number(n) => Some(*n),
        Drawn::Date(days) => Some(days + EPOCH_SERIAL),
        Drawn::Time(ms) => Some(ms / DAY_MS),
        Drawn::DateTime(ms) => Some(ms / DAY_MS + EPOCH_SERIAL),
        Drawn::Duration(ms) => Some(ms / DAY_MS),
        _ => None,
    }
}

/// Whether the engine's result is the one Excel saved. No saved value
/// matches an empty result or empty text.
pub fn same(excel: Option<&Plain>, grid: &Drawn) -> bool {
    match (excel, grid) {
        (None, Drawn::Empty) => true,
        (None, Drawn::Text(t)) => t.is_empty(),
        (None, _) => false,
        (Some(Plain::Number(a) | Plain::Serial(a) | Plain::Duration(a)), drawn) => {
            serial(drawn).is_some_and(|b| close(*a, b))
        }
        (Some(Plain::Text(a)), Drawn::Text(b)) => a == b,
        (Some(Plain::Boolean(a)), Drawn::Boolean(b)) => a == b,
        (Some(Plain::Error(a)), Drawn::Error(b)) => error_kind(a) == *b,
        _ => false,
    }
}

/// The words in formula text that call a function, in capitals, outside
/// strings.
pub fn calls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut in_string = false;
    for c in text.chars() {
        if c == '"' {
            in_string = !in_string;
            word.clear();
            continue;
        }
        if in_string {
            continue;
        }
        if c.is_alphanumeric() || c == '.' || c == '_' {
            word.push(c);
        } else {
            if c == '(' && !word.is_empty() {
                out.push(word.to_ascii_uppercase());
            }
            word.clear();
        }
    }
    out
}

/// The words in formula text that aren't calls, references or numbers:
/// candidates for defined names.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut in_string = false;
    let mut flush = |word: &mut String, next: Option<char>| {
        if !word.is_empty()
            && next != Some('(')
            && next != Some('!')
            && word.starts_with(|c: char| c.is_alphabetic() || c == '_')
        {
            out.push(std::mem::take(word));
        }
        word.clear();
    };
    for c in text.chars() {
        if c == '"' {
            in_string = !in_string;
            word.clear();
            continue;
        }
        if in_string {
            continue;
        }
        if c.is_alphanumeric() || c == '.' || c == '_' || c == '\\' {
            word.push(c);
        } else {
            flush(&mut word, Some(c));
        }
    }
    flush(&mut word, None);
    out
}

/// The cause found in the formula itself, for a result that differs and
/// reads no cell that differs.
pub fn own_cause(
    text: &str,
    excel: Option<&Plain>,
    grid: &Drawn,
    names: &[String],
    volatile_names: &[String],
    why: Option<&Why>,
) -> Cause {
    if matches!(excel, Some(Plain::Number(n) | Plain::Serial(n)) if *n == 0.0) {
        if *grid == Drawn::Empty {
            return Cause::GridRule("an empty cell stays empty (Excel shows 0)");
        }
        if matches!(grid, Drawn::Number(n) if n.abs() < 1e-6) {
            return Cause::GridRule("Excel rounds a tiny difference to 0");
        }
    }
    let called = calls(text);
    if called.iter().any(|c| NOT_BUILT.contains(&c.as_str())) {
        return Cause::NotBuilt;
    }
    if called.iter().any(|c| !KNOWN.contains(&c.as_str())) {
        return Cause::NoSuchFunction;
    }
    if called.iter().any(|c| {
        matches!(
            c.as_str(),
            "NOW" | "TODAY" | "RAND" | "RANDBETWEEN" | "RANDARRAY"
        )
    }) {
        return Cause::Volatile;
    }
    if words(text)
        .iter()
        .any(|w| volatile_names.iter().any(|n| n.eq_ignore_ascii_case(w)))
    {
        return Cause::Volatile;
    }
    if words(text)
        .iter()
        .any(|w| names.iter().any(|n| n.eq_ignore_ascii_case(w)))
    {
        return Cause::Rewrite("defined name");
    }
    let excel_error = matches!(excel, Some(Plain::Error(_)));
    if text.contains("#REF!") && (!excel_error || matches!(grid, Drawn::Error(ErrorKind::Ref))) {
        return Cause::Stale;
    }
    // The engine says why (R141).
    if let Some(why) = why {
        let function = why.function.as_deref().unwrap_or_default();
        return match why.code.as_str() {
            "expected_number"
                if matches!(
                    function,
                    "SUM"
                        | "AVERAGE"
                        | "MIN"
                        | "MAX"
                        | "PRODUCT"
                        | "SUMSQ"
                        | "SUMIF"
                        | "SUMIFS"
                        | "SUMPRODUCT"
                ) =>
            {
                Cause::GridRule("text or TRUE/FALSE in a range a function adds up")
            }
            "expected_number" => Cause::GridRule("text given where a number is expected (R136)"),
            "expected_date" => Cause::GridRule("a plain number given where a date is expected"),
            "expected_text" => Cause::GridRule("a number given to a text function"),
            "unsupported_text_conversion" => {
                Cause::GridRule("a date joined into text (open question 49)")
            }
            "not_found" => {
                Cause::GridRule("a lookup key of another kind: a date never equals a number (R136)")
            }
            "unknown_name" => Cause::NoSuchFunction,
            "not_available_yet" => Cause::NotBuilt,
            _ => Cause::GridRule("another error the engine explains"),
        };
    }
    // R170: an empty key or criteria finds empty cells, where Excel finds
    // nothing.
    let lookup = called.iter().any(|c| {
        matches!(
            c.as_str(),
            "VLOOKUP" | "HLOOKUP" | "LOOKUP" | "MATCH" | "XLOOKUP" | "XMATCH"
        )
    });
    let criteria = called.iter().any(|c| {
        matches!(
            c.as_str(),
            "COUNTIF" | "COUNTIFS" | "SUMIF" | "SUMIFS" | "AVERAGEIF" | "AVERAGEIFS"
        )
    });
    if (lookup
        && matches!(excel, Some(Plain::Error(e)) if e == "#N/A")
        && !matches!(grid, Drawn::Error(_)))
        || (criteria
            && matches!(excel, Some(Plain::Number(n)) if *n == 0.0)
            && matches!(grid, Drawn::Number(n) if *n != 0.0))
    {
        return Cause::GridRule("an empty key finds empty cells (R170)");
    }
    if let Some(cause) = seen_shapes(text, &called, excel, grid) {
        return cause;
    }
    let upper = text.to_ascii_uppercase();
    let date_serial = matches!(excel, Some(Plain::Serial(_)));
    match grid {
        Drawn::Error(ErrorKind::Value)
            if !excel_error
                && (upper.contains("NOW(")
                    || matches!(excel, Some(Plain::Serial(n)) if n.fract() != 0.0)) =>
        {
            Cause::GridRule("a date and time plus or minus a number of days (date maths table)")
        }
        Drawn::Error(ErrorKind::Value) if !excel_error && date_serial => {
            Cause::GridRule("a date plus a fraction of a day (date maths table)")
        }
        Drawn::Error(ErrorKind::Value)
            if !excel_error
                && ["<", ">"]
                    .iter()
                    .any(|o| text.replace("<>", "").contains(o)) =>
        {
            Cause::GridRule("comparing different kinds with < or > (R136)")
        }
        Drawn::Error(ErrorKind::Value)
            if !excel_error
                && called
                    .iter()
                    .any(|c| matches!(c.as_str(), "IF" | "AND" | "OR" | "NOT")) =>
        {
            Cause::GridRule("a condition that isn't TRUE or FALSE (R136)")
        }
        Drawn::Error(ErrorKind::Value) if !excel_error => {
            Cause::GridRule("text or TRUE/FALSE in maths (R136)")
        }
        Drawn::Empty if text.contains('&') && matches!(excel, Some(Plain::Text(_))) => {
            Cause::GridRule("a date joined into text with & (open question 49)")
        }
        Drawn::Container(_) => Cause::GridRule("an array formula over several cells shows whole"),
        Drawn::Boolean(_) if matches!(excel, Some(Plain::Number(_))) => {
            Cause::Rewrite("TRUE counted as 1")
        }
        Drawn::Number(_) if matches!(excel, Some(Plain::Boolean(_))) => {
            Cause::Rewrite("1 counted as TRUE")
        }
        _ => Cause::Importer,
    }
}

/// Causes read from the shape of the formula and the two answers.
fn seen_shapes(
    text: &str,
    called: &[String],
    excel: Option<&Plain>,
    grid: &Drawn,
) -> Option<Cause> {
    let excel_error = matches!(excel, Some(Plain::Error(_)));
    let excel_number = match excel {
        Some(Plain::Number(n) | Plain::Serial(n) | Plain::Duration(n)) => Some(*n),
        _ => None,
    };
    let calls = |name: &str| called.iter().any(|c| c == name);
    if matches!(grid, Drawn::Error(ErrorKind::Cycle)) && !excel_error {
        return Some(Cause::GridRule(
            "a circular reference (Excel allows one with iterative calculation)",
        ));
    }
    if let (Some(a), Some(b)) = (excel_number, serial(grid)) {
        if a.abs() < 1e-6 && b.abs() < 1e-6 {
            return Some(Cause::GridRule(
                "rounding noise near 0: a sum taken in another order",
            ));
        }
        if (a - b).abs() <= 1e-6 * a.abs().max(b.abs()) {
            return Some(Cause::GridRule(
                "a difference after the 7th digit (iterations such as XIRR, or the order of a sum)",
            ));
        }
    }
    if calls("SUBTOTAL") {
        return Some(Cause::GridRule(
            "SUBTOTAL skips rows a filter hides in Excel (filters aren't brought across yet)",
        ));
    }
    let upper = text.to_ascii_uppercase();
    if upper.contains("):INDEX(") || upper.contains("):OFFSET(") {
        return Some(Cause::NotBuilt);
    }
    if calls("COUNT") && excel_number.zip(serial(grid)).is_some_and(|(a, b)| a > b) {
        return Some(Cause::GridRule("COUNT counts only numbers, not dates"));
    }
    let criteria = called.iter().any(|c| {
        matches!(
            c.as_str(),
            "COUNTIF" | "COUNTIFS" | "SUMIF" | "SUMIFS" | "AVERAGEIF" | "AVERAGEIFS"
        )
    });
    if criteria && quoted_number(text) {
        return Some(Cause::GridRule(
            "a number written as text in criteria matches only text",
        ));
    }
    if (calls("ROW") || calls("COLUMN")) && !upper.contains("ROW()") && !upper.contains("COLUMN()")
    {
        return Some(Cause::GridRule(
            "ROW or COLUMN of a cell counts from its block",
        ));
    }
    if let (Some(Plain::Text(a)), Drawn::Text(b)) = (excel, grid)
        && b.len() > a.len()
        && b.chars().filter(char::is_ascii_digit).count() >= 15
    {
        return Some(Cause::GridRule(
            "a number joined into text shows all its digits (Excel shows 15)",
        ));
    }
    if matches!(
        (excel, grid),
        (Some(Plain::Boolean(true)), Drawn::Boolean(false))
    ) && text.contains('=')
    {
        return Some(Cause::GridRule(
            "numbers equal to 15 digits compare as different",
        ));
    }
    None
}

/// Whether the formula holds a quoted plain number, such as `"56"`.
fn quoted_number(text: &str) -> bool {
    text.split('"')
        .skip(1)
        .step_by(2)
        .any(|q| !q.is_empty() && q.trim().parse::<f64>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_dates_and_errors_compare_as_excel_saved_them() {
        assert!(same(Some(&Plain::Number(0.1 + 0.2)), &Drawn::Number(0.3)));
        assert!(same(
            Some(&Plain::Serial(45_000.0)),
            &Drawn::Date(45_000.0 - EPOCH_SERIAL)
        ));
        assert!(same(Some(&Plain::Number(0.5)), &Drawn::Time(DAY_MS / 2.0)));
        assert!(same(
            Some(&Plain::Error("#N/A".into())),
            &Drawn::Error(ErrorKind::NotAvailable)
        ));
        assert!(same(None, &Drawn::Text(String::new())));
        assert!(!same(Some(&Plain::Number(1.0)), &Drawn::Boolean(true)));
        assert!(!same(Some(&Plain::Text("1".into())), &Drawn::Number(1.0)));
    }

    #[test]
    fn finds_calls_and_names_outside_strings() {
        assert_eq!(calls("SUM(A1,\"IF(\")+t.dist(1)"), vec!["SUM", "T.DIST"]);
        assert_eq!(words("TaxRate*2+SUM(Rate)"), vec!["TaxRate", "Rate"]);
    }

    #[test]
    fn knows_which_functions_are_stubs() {
        assert!(!NOT_BUILT.contains(&"SUM"));
        assert!(!NOT_BUILT.contains(&"NORM.DIST"));
    }
}
