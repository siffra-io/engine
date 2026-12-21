//! Excel's implicit intersection (step 2). In a formula written before
//! dynamic arrays, a column (or row) of cells used where one value is
//! expected means the one cell across from the formula: `=A1:A9*2` in row 4
//! is `=A4*2`. Grid takes the whole column, so the importer writes the cell
//! out. Both a defined name that covers a line and a plain reference to a
//! line are rewritten, only in a place that surely takes one value: next to
//! arithmetic, a comparison or `&`, or the whole formula, and only inside
//! functions that take single values. Excel can't tell us which formulas
//! were array formulas (Ctrl+Shift+Enter), so a function that takes whole
//! columns anywhere around it leaves the reference as it is.

use std::collections::HashMap;

use crate::habits::{Token, next_solid, previous_solid, tokens};
use crate::refs::{self, Area, End, Found, Piece};

/// Functions whose arguments are all single values: a line inside them
/// still means one cell.
const SINGLE: &[&str] = &[
    "IF",
    "IFERROR",
    "IFNA",
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "ABS",
    "INT",
    "TRUNC",
    "SIGN",
    "SQRT",
    "EXP",
    "LN",
    "LOG",
    "LOG10",
    "POWER",
    "MOD",
    "TEXT",
    "VALUE",
    "LEFT",
    "RIGHT",
    "MID",
    "LEN",
    "TRIM",
    "UPPER",
    "LOWER",
    "PROPER",
    "CONCATENATE",
    "DATE",
    "YEAR",
    "MONTH",
    "DAY",
    "WEEKDAY",
    "EDATE",
    "EOMONTH",
    "NOT",
    "ISBLANK",
    "ISNUMBER",
    "ISTEXT",
    "ISERROR",
    "ISERR",
    "ISNA",
    "N",
    "T",
    "CHOOSE",
];

/// A line of cells: one column or one row, with more than one cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The sheet as Excel writes it before `!`, or empty for the formula's
    /// own sheet.
    prefix: String,
    sheet: Option<String>,
    /// The column (or row), from 0.
    at: u32,
    /// The rows (or columns) it covers.
    span: (u32, u32),
    column: bool,
}

impl Line {
    /// The line a reference covers, if it is one.
    pub fn of_area(found: &Found) -> Option<Line> {
        let (at, span, column) = match found.area {
            Area::Columns(a, b) if a.at == b.at => (a.at, (0, u32::MAX), true),
            Area::Rows(a, b) if a.at == b.at => (a.at, (0, u32::MAX), false),
            Area::Cells { rows, columns }
                if columns.0.at == columns.1.at && rows.0.at < rows.1.at =>
            {
                (columns.0.at, (rows.0.at, rows.1.at), true)
            }
            Area::Cells { rows, columns }
                if rows.0.at == rows.1.at && columns.0.at < columns.1.at =>
            {
                (rows.0.at, (columns.0.at, columns.1.at), false)
            }
            _ => return None,
        };
        Some(Line {
            prefix: found
                .sheet
                .as_deref()
                .map(refs::sheet_prefix)
                .unwrap_or_default(),
            sheet: found.sheet.clone(),
            at,
            span,
            column,
        })
    }

    /// The line a defined name covers, if its definition is one line.
    pub fn of(definition: &refs::Formula) -> Option<Line> {
        let Ok(pieces) = definition else { return None };
        let mut found = None;
        for p in pieces {
            match p {
                Piece::Ref(f) if found.is_none() => found = Some(f),
                Piece::Text(t) if t.trim().is_empty() => {}
                _ => return None,
            }
        }
        Line::of_area(found?)
    }

    /// The one cell Excel picks for a formula at `row`, `column`, or `None`
    /// when the formula isn't across from the line (Excel gives #VALUE!).
    fn cell(&self, row: u32, column: u32) -> Option<(u32, u32)> {
        let along = if self.column { row } else { column };
        if along < self.span.0 || along > self.span.1 {
            return None;
        }
        Some(if self.column {
            (row, self.at)
        } else {
            (self.at, column)
        })
    }

    fn cell_text(&self, row: u32, column: u32) -> String {
        match self.cell(row, column) {
            Some((r, c)) => format!("{}${}${}", self.prefix, refs::letters(c), r + 1),
            None => "#VALUE!".into(),
        }
    }
}

/// Whether the operand at token `i` of `text` surely takes one value.
fn takes_one(text: &str, list: &[Token], i: usize) -> bool {
    // Every call around it takes single values.
    let mut calls: Vec<Option<String>> = Vec::new();
    for (j, t) in list.iter().enumerate().take(i) {
        match *t {
            Token::Open(_) => {
                let name = match j.checked_sub(1).map(|k| list[k]) {
                    Some(Token::Word(a, b)) => Some(text[a..b].to_ascii_uppercase()),
                    _ => None,
                };
                calls.push(name);
            }
            Token::Close(_) => {
                calls.pop();
            }
            _ => {}
        }
    }
    let single = |name: &String| {
        let bare = name.trim_start_matches("_XLFN.");
        SINGLE.contains(&bare)
    };
    if !calls.iter().flatten().all(single) {
        return false;
    }
    // Next to an operator, through brackets that only group.
    let mut before = previous_solid(list, i);
    let mut after = next_solid(list, i);
    while let (Some(j), Some(k)) = (before, after)
        && matches!(list[j], Token::Open(_))
        && matches!(list[k], Token::Close(_))
        && !j
            .checked_sub(1)
            .is_some_and(|p| matches!(list[p], Token::Word(..)))
    {
        before = previous_solid(list, j);
        after = next_solid(list, k);
    }
    let operator = |t: Option<usize>| {
        t.is_some_and(|j| {
            matches!(list[j], Token::Operator(a, b)
                if matches!(&text[a..b], "+" | "-" | "*" | "/" | "^" | "&" | "=" | "<" | ">" | "<=" | ">=" | "<>"))
        })
    };
    (before.is_none() && after.is_none()) || operator(before) || operator(after)
}

/// Writes out defined names that cover a line, in Excel formula text. Answers
/// the text and how many it changed.
pub fn names(text: &str, row: u32, column: u32, lines: &HashMap<String, Line>) -> (String, usize) {
    if lines.is_empty() {
        return (text.to_string(), 0);
    }
    let list = tokens(text);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut changed = 0;
    for (i, t) in list.iter().enumerate() {
        let Token::Word(a, b) = *t else { continue };
        let Some(line) = lines.get(&text[a..b].to_lowercase()) else {
            continue;
        };
        if !takes_one(text, &list, i) {
            continue;
        }
        out.push_str(&text[last..a]);
        out.push_str(&line.cell_text(row, column));
        last = b;
        changed += 1;
    }
    out.push_str(&text[last..]);
    (out, changed)
}

/// Writes out references to a line in read formula pieces. Answers the
/// pieces and how many it changed.
pub fn references(pieces: Vec<Piece>, row: u32, column: u32) -> (Vec<Piece>, usize) {
    if !pieces
        .iter()
        .any(|p| matches!(p, Piece::Ref(f) if Line::of_area(f).is_some()))
    {
        return (pieces, 0);
    }
    // The text again, with each reference as one word, to find its place.
    let mut text = String::new();
    let mut spans = Vec::with_capacity(pieces.len());
    for p in &pieces {
        let start = text.len();
        match p {
            Piece::Text(t) => text.push_str(t),
            Piece::Ref(_) => text.push_str("R1"),
        }
        spans.push((start, text.len()));
    }
    let list = tokens(&text);
    let mut changed = 0;
    let out = pieces
        .into_iter()
        .zip(spans)
        .map(|(p, (a, _))| {
            let Piece::Ref(found) = &p else { return p };
            let Some(line) = Line::of_area(found) else {
                return p;
            };
            let Some(i) = list
                .iter()
                .position(|t| matches!(*t, Token::Word(s, _) if s == a))
            else {
                return p;
            };
            if !takes_one(&text, &list, i) {
                return p;
            }
            changed += 1;
            match line.cell(row, column) {
                Some((r, c)) => {
                    let end = |at| End { at, fixed: true };
                    Piece::Ref(Found {
                        sheet: line.sheet.clone(),
                        area: Area::Cells {
                            rows: (end(r), end(r)),
                            columns: (end(c), end(c)),
                        },
                    })
                }
                None => Piece::Text("#VALUE!".into()),
            }
        })
        .collect();
    (out, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Line {
        Line::of(&refs::read(text)).expect("a line")
    }

    #[test]
    fn a_name_over_a_line_used_as_one_value_is_the_cell_across() {
        let lines = HashMap::from([
            ("gamenumber".to_string(), line("Teams!$E:$E")),
            ("rates".to_string(), line("'My Rates'!$B$2:$B$9")),
        ]);
        let at = |text: &str, row| names(text, row, 6, &lines).0;
        assert_eq!(
            at("IF(F3=0,0,(GameNumber-1)*2)", 2),
            "IF(F3=0,0,(Teams!$E$3-1)*2)"
        );
        assert_eq!(at("Rates*2", 4), "'My Rates'!$B$5*2");
        assert_eq!(at("Rates*2", 20), "#VALUE!*2");
        assert_eq!(at("GameNumber", 0), "Teams!$E$1");
        // Given to a function whole, it stays.
        assert_eq!(at("SUM(GameNumber)+1", 0), "SUM(GameNumber)+1");
        assert_eq!(at("VLOOKUP(A1,Rates,1)", 0), "VLOOKUP(A1,Rates,1)");
        assert_eq!(at("SUMPRODUCT(Rates*2)", 3), "SUMPRODUCT(Rates*2)");
        assert!(Line::of(&refs::read("Teams!$A$1:$C$9")).is_none());
    }

    #[test]
    fn a_reference_to_a_line_used_as_one_value_is_the_cell_across() {
        let show = |pieces: Vec<Piece>| {
            pieces
                .iter()
                .map(|p| match p {
                    Piece::Text(t) => t.clone(),
                    Piece::Ref(f) => {
                        f.sheet
                            .as_deref()
                            .map(refs::sheet_prefix)
                            .unwrap_or_default()
                            + &refs::area_text(&f.area)
                    }
                })
                .collect::<String>()
        };
        let at = |text: &str, row, column| {
            let (pieces, n) = references(refs::read(text).expect("reads"), row, column);
            (show(pieces), n)
        };
        assert_eq!(
            at("'Sheet 1'!A1:H1", 0, 0),
            ("'Sheet 1'!$A$1".to_string(), 1)
        );
        assert_eq!(at("B2:B9*2", 4, 3), ("$B$5*2".to_string(), 1));
        assert_eq!(at("SUM(B2:B9)", 4, 3).1, 0);
        assert_eq!(at("SUMPRODUCT(B2:B9*C2:C9)", 4, 3).1, 0);
        assert_eq!(at("B2:B9*2", 12, 3), ("#VALUE!*2".to_string(), 1));
    }
}
