//! Finds the references in Excel formula text and rewrites them.
//!
//! Excel's grammar is only read as far as references go: strings, sheet
//! prefixes, cells, ranges, whole columns and whole rows. Everything else is
//! copied as it is. What can't be read (3D ranges, other workbooks,
//! structured table references, R1C1) is reported, and the formula is left
//! out.

/// One end of a reference: a position, and whether it is fixed with `$`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub at: u32,
    pub fixed: bool,
}

/// What a reference covers, in sheet positions (0-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    /// `A1` or `A1:C9`: rows, then columns.
    Cells {
        rows: (End, End),
        columns: (End, End),
    },
    /// `A:C`.
    Columns(End, End),
    /// `1:3`.
    Rows(End, End),
}

/// A reference found in formula text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The sheet it names, or `None` for the formula's own sheet.
    pub sheet: Option<String>,
    pub area: Area,
}

/// A piece of formula text: copied as it is, or a reference.
#[derive(Clone, Debug)]
pub enum Piece {
    Text(String),
    Ref(Found),
}

/// A formula read for its references, or why it couldn't be.
pub type Formula = Result<Vec<Piece>, Unread>;

/// Why a formula couldn't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unread {
    ThreeD,
    OtherWorkbook,
    Structured,
    Unclosed,
    R1C1,
    NoReference,
}

impl Unread {
    pub fn label(self) -> &'static str {
        match self {
            Unread::ThreeD => "3D reference (Sheet1:Sheet3!A1)",
            Unread::OtherWorkbook => "reference to another workbook",
            Unread::Structured => "structured table reference",
            Unread::Unclosed => "unclosed quote",
            Unread::R1C1 => "R1C1 reference",
            Unread::NoReference => "sheet name without a reference after it",
        }
    }
}

fn column_number(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut n = 0u32;
    for c in letters.bytes() {
        if !c.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + u32::from(c - b'A' + 1);
    }
    (n <= 16_384).then(|| n - 1)
}

/// Reads `$?LETTERS$?DIGITS` at the start of `s`: (row end, column end, bytes).
fn cell_at(s: &[u8]) -> Option<(End, End, usize)> {
    let mut i = 0;
    let col_fixed = s.first() == Some(&b'$');
    if col_fixed {
        i += 1;
    }
    let start = i;
    while i < s.len() && s[i].is_ascii_alphabetic() {
        i += 1;
    }
    let letters = std::str::from_utf8(&s[start..i]).ok()?.to_ascii_uppercase();
    let column = column_number(&letters)?;
    let row_fixed = s.get(i) == Some(&b'$');
    if row_fixed {
        i += 1;
    }
    let digits = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    if digits == i || s[digits] == b'0' {
        return None;
    }
    let row: u32 = std::str::from_utf8(&s[digits..i]).ok()?.parse().ok()?;
    if row == 0 || row > 1_048_576 {
        return None;
    }
    // A cell can't run on into a name or a call.
    if s.get(i)
        .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'(' || c == b'.')
    {
        return None;
    }
    Some((
        End {
            at: row - 1,
            fixed: row_fixed,
        },
        End {
            at: column,
            fixed: col_fixed,
        },
        i,
    ))
}

/// Reads `$?LETTERS` at the start of `s`.
fn column_at(s: &[u8]) -> Option<(End, usize)> {
    let mut i = 0;
    let fixed = s.first() == Some(&b'$');
    if fixed {
        i += 1;
    }
    let start = i;
    while i < s.len() && s[i].is_ascii_alphabetic() {
        i += 1;
    }
    let letters = std::str::from_utf8(&s[start..i]).ok()?.to_ascii_uppercase();
    let column = column_number(&letters)?;
    Some((End { at: column, fixed }, i))
}

/// Reads `$?DIGITS` at the start of `s`.
fn row_at(s: &[u8]) -> Option<(End, usize)> {
    let mut i = 0;
    let fixed = s.first() == Some(&b'$');
    if fixed {
        i += 1;
    }
    let start = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    if start == i {
        return None;
    }
    let row: u32 = std::str::from_utf8(&s[start..i]).ok()?.parse().ok()?;
    if row == 0 || row > 1_048_576 {
        return None;
    }
    Some((End { at: row - 1, fixed }, i))
}

/// Reads a reference body (after any sheet prefix): a cell or cell range, a
/// column range or a row range. Answers the area and the bytes read.
fn area_at(s: &[u8]) -> Option<(Area, usize)> {
    if let Some((row, column, n)) = cell_at(s) {
        if s.get(n) == Some(&b':')
            && let Some((row2, column2, m)) = cell_at(&s[n + 1..])
        {
            let rows = order(row, row2);
            let columns = order(column, column2);
            return Some((Area::Cells { rows, columns }, n + 1 + m));
        }
        return Some((
            Area::Cells {
                rows: (row, row),
                columns: (column, column),
            },
            n,
        ));
    }
    if let Some((a, n)) = column_at(s)
        && s.get(n) == Some(&b':')
        && let Some((b, m)) = column_at(&s[n + 1..])
        && !s
            .get(n + 1 + m)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'(')
    {
        let (a, b) = order(a, b);
        return Some((Area::Columns(a, b), n + 1 + m));
    }
    if let Some((a, n)) = row_at(s)
        && s.get(n) == Some(&b':')
        && let Some((b, m)) = row_at(&s[n + 1..])
        && !s
            .get(n + 1 + m)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.')
    {
        let (a, b) = order(a, b);
        return Some((Area::Rows(a, b), n + 1 + m));
    }
    None
}

fn order(a: End, b: End) -> (End, End) {
    if a.at <= b.at { (a, b) } else { (b, a) }
}

fn ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'\\' || c >= 0x80
}

/// Splits formula text (without its `=`) into copied text and references.
pub fn read(text: &str) -> Result<Vec<Piece>, Unread> {
    let s = text.as_bytes();
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    // Whether the last thing read ends an operand: then a following digit
    // run can't start a row range (`A1*1:3` doesn't happen in practice).
    while i < s.len() {
        let c = s[i];
        if c == b'"' {
            let start = i;
            i += 1;
            loop {
                match s.get(i) {
                    None => return Err(Unread::Unclosed),
                    Some(b'"') if s.get(i + 1) == Some(&b'"') => i += 2,
                    Some(b'"') => {
                        i += 1;
                        break;
                    }
                    Some(_) => i += 1,
                }
            }
            plain.push_str(&text[start..i]);
            continue;
        }
        if c == b'[' {
            // `[1]Sheet!A1` or `Table1[Column]`.
            return Err(
                if pieces.is_empty() && plain.is_empty()
                    || !plain.ends_with(|c: char| c.is_alphanumeric())
                {
                    Unread::OtherWorkbook
                } else {
                    Unread::Structured
                },
            );
        }
        if c == b'#' {
            // An error literal: copied, so `#REF!` isn't read as a sheet.
            let start = i;
            i += 1;
            while i < s.len()
                && (s[i].is_ascii_alphanumeric() || s[i] == b'/' || s[i] == b'!' || s[i] == b'?')
            {
                let end = s[i] == b'!' || s[i] == b'?';
                i += 1;
                if end {
                    break;
                }
            }
            plain.push_str(&text[start..i]);
            // `#REF!A1`: a reference whose sheet is gone. It is `#REF!`.
            if text[start..i].eq_ignore_ascii_case("#REF!")
                && let Some((_, n)) = area_at(&s[i..])
            {
                i += n;
            }
            continue;
        }
        if c == b'\'' {
            // A quoted sheet name, then `!`.
            let mut j = i + 1;
            let mut name = String::new();
            loop {
                match s.get(j) {
                    None => return Err(Unread::Unclosed),
                    Some(b'\'') if s.get(j + 1) == Some(&b'\'') => {
                        name.push('\'');
                        j += 2;
                    }
                    Some(b'\'') => {
                        j += 1;
                        break;
                    }
                    Some(_) => {
                        let ch = text[j..].chars().next().unwrap();
                        name.push(ch);
                        j += ch.len_utf8();
                    }
                }
            }
            if s.get(j) != Some(&b'!') {
                return Err(Unread::Unclosed);
            }
            if name.contains(':') {
                return Err(Unread::ThreeD);
            }
            if name.starts_with('[') {
                return Err(Unread::OtherWorkbook);
            }
            if broken(&s[j + 1..]) {
                plain.push_str("#REF!");
                i = j + 6;
                continue;
            }
            let Some((area, n)) = area_at(&s[j + 1..]) else {
                return Err(Unread::NoReference);
            };
            flush(&mut plain, &mut pieces);
            pieces.push(Piece::Ref(Found {
                sheet: Some(name),
                area,
            }));
            i = j + 1 + n;
            continue;
        }
        let starts_word = i == 0 || !ident_char(s[i - 1]);
        if starts_word
            && (c.is_ascii_alphabetic() || c == b'_' || c == b'\\' || c == b'$' || c >= 0x80)
        {
            // A word: a sheet name before `!`, a function, a reference, a name.
            let mut j = i;
            while j < s.len() && (ident_char(s[j]) || (s[j] == b'$' && j == i)) {
                j += 1;
            }
            if s.get(j) == Some(&b'!') && c != b'$' {
                let name = text[i..j].to_string();
                if broken(&s[j + 1..]) {
                    plain.push_str("#REF!");
                    i = j + 6;
                    continue;
                }
                let Some((area, n)) = area_at(&s[j + 1..]) else {
                    return Err(Unread::NoReference);
                };
                flush(&mut plain, &mut pieces);
                pieces.push(Piece::Ref(Found {
                    sheet: Some(name),
                    area,
                }));
                i = j + 1 + n;
                continue;
            }
            if s.get(j) == Some(&b':')
                && c != b'$'
                && s.get(j + 1).is_some_and(|c| c.is_ascii_alphabetic())
            {
                // `Sheet1:Sheet3!A1`, unless it is a range like `A1:B2`.
                let mut k = j + 1;
                while k < s.len() && ident_char(s[k]) {
                    k += 1;
                }
                if s.get(k) == Some(&b'!')
                    && area_at(s.get(i..).unwrap_or_default()).is_none_or(|(_, n)| i + n < k)
                {
                    return Err(Unread::ThreeD);
                }
            }
            if let Some((area, n)) = area_at(&s[i..]) {
                flush(&mut plain, &mut pieces);
                pieces.push(Piece::Ref(Found { sheet: None, area }));
                i += n;
                continue;
            }
            let word = &text[i..j];
            if is_r1c1(word) {
                return Err(Unread::R1C1);
            }
            // Excel's prefixes for newer functions.
            let word = word
                .strip_prefix("_xlfn.")
                .or_else(|| word.strip_prefix("_xlws."))
                .unwrap_or(word);
            plain.push_str(word);
            i = j;
            continue;
        }
        if starts_word && (c.is_ascii_digit() || c == b'$') {
            if let Some((area @ Area::Rows(..), n)) = area_at(&s[i..]) {
                flush(&mut plain, &mut pieces);
                pieces.push(Piece::Ref(Found { sheet: None, area }));
                i += n;
                continue;
            }
            // A number, with its exponent.
            let mut j = i;
            while j < s.len()
                && (s[j].is_ascii_digit()
                    || s[j] == b'.'
                    || ((s[j] == b'E' || s[j] == b'e') && j > i)
                    || ((s[j] == b'+' || s[j] == b'-')
                        && j > i
                        && (s[j - 1] == b'E' || s[j - 1] == b'e')))
            {
                j += 1;
            }
            let j = j.max(i + 1);
            plain.push_str(&text[i..j]);
            i = j;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush(&mut plain, &mut pieces);
    Ok(pieces)
}

/// `#REF!` right after a sheet's `!`: a reference whose cells were deleted.
fn broken(s: &[u8]) -> bool {
    s.len() >= 5 && s[..5].eq_ignore_ascii_case(b"#REF!")
}

fn is_r1c1(word: &str) -> bool {
    let w = word.as_bytes();
    w.len() >= 4
        && w[0] == b'R'
        && w.contains(&b'C')
        && w[1..].iter().all(|c| c.is_ascii_digit() || *c == b'C')
        && w[1].is_ascii_digit()
}

fn flush(plain: &mut String, pieces: &mut Vec<Piece>) {
    if !plain.is_empty() {
        pieces.push(Piece::Text(std::mem::take(plain)));
    }
}

/// `A`, `B`, …, `AA`: a 0-based column's letters.
pub fn letters(mut column: u32) -> String {
    let mut out = Vec::new();
    column += 1;
    while column > 0 {
        let rem = (column - 1) % 26;
        out.push(b'A' + rem as u8);
        column = (column - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// A sheet name as a reference writes it: quoted unless it is a plain word.
pub fn sheet_prefix(name: &str) -> String {
    let plain = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && area_at(name.as_bytes()).is_none();
    if plain {
        format!("{name}!")
    } else {
        format!("'{}'!", name.replace('\'', "''"))
    }
}

fn moved(end: End, by: i64, column: bool) -> Option<End> {
    if end.fixed {
        return Some(end);
    }
    let at = i64::from(end.at) + by;
    let last = if column { 16_383 } else { 1_048_575 };
    (0..=last).contains(&at).then_some(End {
        at: at as u32,
        fixed: false,
    })
}

fn end_text(end: End, column: bool) -> String {
    let body = if column {
        letters(end.at)
    } else {
        (end.at + 1).to_string()
    };
    if end.fixed { format!("${body}") } else { body }
}

/// A reference as Excel writes it.
pub fn area_text(area: &Area) -> String {
    let cell =
        |row: End, column: End| format!("{}{}", end_text(column, true), end_text(row, false));
    match area {
        Area::Cells { rows, columns } if rows.0 == rows.1 && columns.0 == columns.1 => {
            cell(rows.0, columns.0)
        }
        Area::Cells { rows, columns } => {
            format!("{}:{}", cell(rows.0, columns.0), cell(rows.1, columns.1))
        }
        Area::Columns(a, b) => format!("{}:{}", end_text(*a, true), end_text(*b, true)),
        Area::Rows(a, b) => format!("{}:{}", end_text(*a, false), end_text(*b, false)),
    }
}

/// A formula moved by `rows` and `columns`, as Excel fills it: references
/// without `$` move, and one that falls off the sheet becomes `#REF!`.
/// Formula text that doesn't read is answered as it is (it is left out
/// later for the same reason).
pub fn shift(text: &str, rows: i64, columns: i64) -> String {
    let Ok(pieces) = read(text) else {
        return text.to_string();
    };
    let mut out = String::with_capacity(text.len());
    for piece in pieces {
        match piece {
            Piece::Text(t) => out.push_str(&t),
            Piece::Ref(found) => {
                let area = match found.area {
                    Area::Cells {
                        rows: r,
                        columns: c,
                    } => (|| {
                        Some(Area::Cells {
                            rows: (moved(r.0, rows, false)?, moved(r.1, rows, false)?),
                            columns: (moved(c.0, columns, true)?, moved(c.1, columns, true)?),
                        })
                    })(),
                    Area::Columns(a, b) => (|| {
                        Some(Area::Columns(
                            moved(a, columns, true)?,
                            moved(b, columns, true)?,
                        ))
                    })(),
                    Area::Rows(a, b) => {
                        (|| Some(Area::Rows(moved(a, rows, false)?, moved(b, rows, false)?)))()
                    }
                };
                match area {
                    None => out.push_str("#REF!"),
                    Some(area) => {
                        if let Some(sheet) = &found.sheet {
                            out.push_str(&sheet_prefix(sheet));
                        }
                        out.push_str(&area_text(&area));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(text: &str) -> Vec<Found> {
        read(text)
            .unwrap()
            .into_iter()
            .filter_map(|p| match p {
                Piece::Ref(f) => Some(f),
                Piece::Text(_) => None,
            })
            .collect()
    }

    #[test]
    fn reads_cells_ranges_and_sheets() {
        let found = refs("SUM($A$1:B2)+Data!C3*'My sheet'!D:D+1:3+\"A1\"");
        assert_eq!(found.len(), 4);
        assert_eq!(found[1].sheet.as_deref(), Some("Data"));
        assert_eq!(found[2].sheet.as_deref(), Some("My sheet"));
        assert!(matches!(found[2].area, Area::Columns(..)));
        assert!(matches!(found[3].area, Area::Rows(..)));
    }

    #[test]
    fn leaves_functions_and_names() {
        assert!(refs("LOG10(5)+ATAN2(1,2)+Rate").is_empty());
        assert_eq!(refs("_xlfn.IFERROR(A1,0)").len(), 1);
        assert_eq!(read("Sheet1:Sheet3!A1").unwrap_err(), Unread::ThreeD);
        assert_eq!(read("[1]Prices!A1").unwrap_err(), Unread::OtherWorkbook);
        assert_eq!(read("Table1[Amount]").unwrap_err(), Unread::Structured);
    }

    #[test]
    fn shifts_like_a_fill() {
        assert_eq!(
            shift("IF(O$1=\"P\",$C949+O2)", 1, -8),
            "IF(G$1=\"P\",$C950+G3)"
        );
        assert_eq!(
            shift("SUM('My Sheet'!A1:B2)+A:A", 2, 1),
            "SUM('My Sheet'!B3:C4)+B:B"
        );
        assert_eq!(shift("A1+1", -1, 0), "#REF!+1");
    }

    #[test]
    fn column_letters() {
        assert_eq!(letters(0), "A");
        assert_eq!(letters(25), "Z");
        assert_eq!(letters(26), "AA");
        assert_eq!(letters(16_383), "XFD");
    }
}
