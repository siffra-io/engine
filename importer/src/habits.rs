//! Excel habits rewritten into exact Grid forms (step 2). Each works on
//! Grid formula text, after references are rewritten, and answers how many
//! places it changed.
//!
//! - A 0 or 1 given to an on/off switch becomes FALSE or TRUE.
//! - A comparison counted as a number, `--(A1>5)` or `(A1>5)*B1`, becomes
//!   `N(A1>5)` (N turns TRUE and FALSE into 1 and 0). Any other `--`
//!   has no exact Grid form and is flagged, not changed.

/// The TRUE/FALSE switches (FORMULAS.md): function and argument
/// position, from 1.
const SWITCHES: &[(&str, usize)] = &[
    ("VLOOKUP", 4),
    ("HLOOKUP", 4),
    ("VDB", 7),
    ("DAYS360", 3),
    ("TEXTJOIN", 2),
    ("SORT", 4),
    ("UNIQUE", 2),
    ("UNIQUE", 3),
    ("LINEST", 3),
    ("LINEST", 4),
    ("LOGEST", 3),
    ("LOGEST", 4),
    ("TREND", 4),
    ("GROWTH", 4),
    ("NORM.DIST", 4),
    ("NORM.S.DIST", 2),
    ("LOGNORM.DIST", 4),
    ("BINOM.DIST", 4),
    ("NEGBINOM.DIST", 4),
    ("HYPGEOM.DIST", 5),
    ("POISSON.DIST", 3),
    ("EXPON.DIST", 3),
    ("GAMMA.DIST", 4),
    ("WEIBULL.DIST", 4),
    ("BETA.DIST", 4),
    ("CHISQ.DIST", 3),
    ("F.DIST", 4),
    ("T.DIST", 3),
    ("NORMDIST", 4),
    ("BINOMDIST", 4),
    ("POISSON", 3),
    ("EXPONDIST", 3),
    ("GAMMADIST", 4),
    ("WEIBULL", 4),
];

/// Error values, which hold characters that are operators elsewhere.
const ERRORS: &[&str] = &[
    "#N/A",
    "#DIV/0!",
    "#NULL!",
    "#NAME?",
    "#NUM!",
    "#REF!",
    "#VALUE!",
    "#GETTING_DATA",
    "#SPILL!",
    "#CALC!",
];

/// One piece of formula text, for finding calls and their arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    /// A name, number, reference or literal: start and end byte.
    Word(usize, usize),
    /// A string in double quotes, or a name in single quotes.
    Quoted(usize, usize),
    Open(usize),
    Close(usize),
    Comma(usize),
    /// An operator: start and end byte.
    Operator(usize, usize),
    Space(usize, usize),
}

pub(crate) fn tokens(text: &str) -> Vec<Token> {
    let s = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let start = i;
        match c {
            b'"' | b'\'' => {
                i += 1;
                while i < s.len() {
                    if s[i] == c {
                        if s.get(i + 1) == Some(&c) {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                out.push(Token::Quoted(start, i));
            }
            b'(' => {
                out.push(Token::Open(i));
                i += 1;
            }
            b')' => {
                out.push(Token::Close(i));
                i += 1;
            }
            b',' | b';' => {
                out.push(Token::Comma(i));
                i += 1;
            }
            b' ' | b'\n' | b'\r' | b'\t' => {
                while i < s.len() && matches!(s[i], b' ' | b'\n' | b'\r' | b'\t') {
                    i += 1;
                }
                out.push(Token::Space(start, i));
            }
            b'<' | b'>' => {
                i += 1;
                if matches!(s.get(i), Some(b'=') | Some(b'>')) {
                    i += 1;
                }
                out.push(Token::Operator(start, i));
            }
            b'+' | b'-' | b'*' | b'/' | b'^' | b'&' | b'=' | b'%' | b':' => {
                i += 1;
                out.push(Token::Operator(start, i));
            }
            b'#' if let Some(error) = ERRORS
                .iter()
                .find(|e| text[i..].to_ascii_uppercase().starts_with(*e)) =>
            {
                i += error.len();
                out.push(Token::Word(start, i));
            }
            _ => {
                // Words run on through `!`, `$`, `.`, `[`, `]`, `#`, `?`.
                while i < s.len()
                    && !matches!(
                        s[i],
                        b'"' | b'\''
                            | b'('
                            | b')'
                            | b','
                            | b';'
                            | b' '
                            | b'<'
                            | b'>'
                            | b'+'
                            | b'-'
                            | b'*'
                            | b'/'
                            | b'^'
                            | b'&'
                            | b'='
                            | b'%'
                            | b':'
                    )
                {
                    i += 1;
                }
                // An exponent's sign belongs to its number: 1E-5.
                if i < s.len()
                    && matches!(s[i], b'+' | b'-')
                    && i > start + 1
                    && matches!(s[i - 1], b'E' | b'e')
                    && s[start].is_ascii_digit()
                {
                    i += 1;
                    while i < s.len() && s[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                out.push(Token::Word(start, i));
            }
        }
    }
    out
}

/// The token after `at` that isn't a space.
pub(crate) fn next_solid(tokens: &[Token], at: usize) -> Option<usize> {
    (at + 1..tokens.len()).find(|&j| !matches!(tokens[j], Token::Space(..)))
}

/// The token before `at` that isn't a space.
pub(crate) fn previous_solid(tokens: &[Token], at: usize) -> Option<usize> {
    (0..at)
        .rev()
        .find(|&j| !matches!(tokens[j], Token::Space(..)))
}

/// The index of the `Close` matching the `Open` at `open`.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (j, t) in tokens.iter().enumerate().skip(open) {
        match t {
            Token::Open(_) => depth += 1,
            Token::Close(_) => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the tokens strictly between `open` and `close` compare at their
/// own level (`A1>5`, `B2="x"`), not inside a call.
fn compares(text: &str, tokens: &[Token], open: usize, close: usize) -> bool {
    let mut depth = 0;
    for t in &tokens[open + 1..close] {
        match *t {
            Token::Open(_) => depth += 1,
            Token::Close(_) => depth -= 1,
            Token::Operator(a, b) if depth == 0 => {
                if matches!(&text[a..b], "=" | "<" | ">" | "<=" | ">=" | "<>") {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The call whose arguments the `Open` at `open` starts, if it is a call:
/// the function's name in capitals.
fn call_name(text: &str, tokens: &[Token], open: usize) -> Option<String> {
    match previous_solid(tokens, open).map(|j| tokens[j]) {
        Some(Token::Word(a, b)) if open > 0 && matches!(tokens[open - 1], Token::Word(..)) => {
            Some(text[a..b].to_ascii_uppercase())
        }
        _ => None,
    }
}

/// What a rewrite did to one formula.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rewrites {
    /// A 0 or 1 switch made FALSE or TRUE.
    pub switches: usize,
    /// A comparison counted as a number, given to N.
    pub counted: usize,
    /// A `--` with no exact Grid form, left as it is.
    pub flagged: usize,
    /// An IF with no else, summed: its FALSE made 0.
    pub else_zero: usize,
    /// A date written as text in maths, made a DATE (R136).
    pub dates: usize,
    /// A year 0 to 1899 given to DATE, which Excel reads as 1900 later.
    pub years: usize,
    /// A number written as text in criteria, made a number.
    pub criteria: usize,
}

/// `"6/1/08"` as (year, month, day), as Excel reads a date typed as text
/// in the United States: month first, a two-digit year 00 to 29 in the
/// 2000s and 30 to 99 in the 1900s.
fn text_date(quoted: &str) -> Option<(i32, u32, u32)> {
    let inner = quoted.strip_prefix('"')?.strip_suffix('"')?;
    let parts: Vec<&str> = inner.split('/').collect();
    let [m, d, y] = parts[..] else { return None };
    if [m, d, y]
        .iter()
        .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (m, d): (u32, u32) = (m.parse().ok()?, d.parse().ok()?);
    let year: i32 = match y.len() {
        2 => {
            let y: i32 = y.parse().ok()?;
            if y < 30 { 2000 + y } else { 1900 + y }
        }
        4 => y.parse().ok()?,
        _ => return None,
    };
    let days = [
        31,
        if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
            29
        } else {
            28
        },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    ((1..=12).contains(&m) && d >= 1 && d <= days[m as usize - 1]).then_some((year, m, d))
}

/// Whether a word is one cell, such as `D157` or `$B$2`.
fn one_cell(word: &str) -> bool {
    let w = word.trim_start_matches('$');
    let letters = w.bytes().take_while(u8::is_ascii_alphabetic).count();
    let rest = w[letters..].trim_start_matches('$');
    (1..=3).contains(&letters) && !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

/// `ROW()` and `COLUMN()` count from the block's A1 in Grid and from the
/// sheet's in Excel: each gains the block's offset, `rows` and
/// `columns`. Answers the text and how many it changed.
pub fn positions(text: &str, rows: i64, columns: i64) -> (String, usize) {
    let tokens = tokens(text);
    let mut edits = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let Token::Open(_) = *t else { continue };
        let Some(name) = call_name(text, &tokens, i) else {
            continue;
        };
        let offset = match name.as_str() {
            "ROW" => rows,
            "COLUMN" => columns,
            _ => continue,
        };
        let Some(mut close) = next_solid(&tokens, i) else {
            continue;
        };
        // `ROW`: a cell of the same block (a reference with no block
        // name) counts from the same place.
        if let Token::Word(a, b) = tokens[close]
            && one_cell(&text[a..b])
            && let Some(after) = next_solid(&tokens, close)
        {
            close = after;
        }
        if offset == 0 || !matches!(tokens[close], Token::Close(_)) {
            continue;
        }
        let (Some(Token::Word(start, _)), Token::Close(end)) =
            (previous_solid(&tokens, i).map(|j| tokens[j]), tokens[close])
        else {
            continue;
        };
        let sign = if offset < 0 { '-' } else { '+' };
        edits.push((
            start,
            end + 1,
            format!("({}{sign}{})", &text[start..=end], offset.unsigned_abs()),
        ));
    }
    let changed = edits.len();
    let mut out = text.to_string();
    for (start, end, new) in edits.into_iter().rev() {
        out.replace_range(start..end, &new);
    }
    (out, changed)
}

/// Whether text is a plain number as typed: digits, one point, a minus.
fn plain_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && digits.bytes().filter(|&b| b == b'.').count() <= 1
        && digits.bytes().any(|b| b.is_ascii_digit())
}

/// Applies the habits to Grid formula text (starting with `=`).
pub fn rewrite(text: &str) -> (String, Rewrites) {
    let mut done = Rewrites::default();
    let tokens = tokens(text);
    // Edits as (byte, removed bytes, inserted text), applied from the end.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let Token::Open(open_at) = *t else { continue };
        let Some(close) = closing(&tokens, i) else {
            continue;
        };
        if let Some(name) = call_name(text, &tokens, i) {
            // IF with no else, given whole to SUM: Excel's SUM skips the
            // FALSE, Grid's refuses it, and 0 adds nothing.
            if name == "IF"
                && previous_solid(&tokens, i)
                    .and_then(|w| previous_solid(&tokens, w))
                    .is_some_and(|o| {
                        matches!(tokens[o], Token::Open(_))
                            && call_name(text, &tokens, o).as_deref() == Some("SUM")
                            && closing(&tokens, o).and_then(|c| previous_solid(&tokens, c))
                                == Some(close)
                    })
            {
                let mut depth = 0;
                let mut commas = 0;
                for t in &tokens[i + 1..close] {
                    match t {
                        Token::Open(_) => depth += 1,
                        Token::Close(_) => depth -= 1,
                        Token::Comma(_) if depth == 0 => commas += 1,
                        _ => {}
                    }
                }
                if commas == 1 {
                    let Token::Close(at) = tokens[close] else {
                        unreachable!()
                    };
                    edits.push((at, 0, ",0".to_string()));
                    done.else_zero += 1;
                }
            }
            // A switch argument: a bare 0 or 1.
            let mut argument = 1;
            let mut depth = 0;
            let mut start = i + 1;
            for j in i + 1..=close {
                match tokens[j] {
                    Token::Open(_) => depth += 1,
                    Token::Close(_) if depth > 0 => depth -= 1,
                    Token::Comma(_) | Token::Close(_) if depth == 0 => {
                        let solid: Vec<Token> = tokens[start..j]
                            .iter()
                            .copied()
                            .filter(|t| !matches!(t, Token::Space(..)))
                            .collect();
                        // DATE(99,12,31): Excel adds 1900 to a year 0 to
                        // 1899, Grid takes it as it is.
                        if name == "DATE"
                            && argument == 1
                            && let [Token::Word(a, b)] = solid[..]
                            && let Ok(year) = text[a..b].parse::<u32>()
                            && year < 1900
                        {
                            edits.push((a, b - a, (year + 1900).to_string()));
                            done.years += 1;
                        }
                        // COUNTIF(A1:A9,"56"): Excel reads the text as the
                        // number 56, Grid matches only the text.
                        if crate::keys::is_criteria(&name, argument)
                            && let [Token::Quoted(a, b)] = solid[..]
                            && plain_number(&text[a + 1..b - 1])
                        {
                            edits.push((a, b - a, text[a + 1..b - 1].to_string()));
                            done.criteria += 1;
                        }
                        if SWITCHES.contains(&(name.as_str(), argument)) {
                            let solid: Vec<Token> = tokens[start..j]
                                .iter()
                                .copied()
                                .filter(|t| !matches!(t, Token::Space(..)))
                                .collect();
                            if let [Token::Word(a, b)] = solid[..] {
                                let word = &text[a..b];
                                let new = match word.parse::<f64>() {
                                    Ok(0.0) => Some("FALSE"),
                                    Ok(_) => Some("TRUE"),
                                    Err(_) => None,
                                };
                                if let Some(new) = new {
                                    edits.push((a, b - a, new.to_string()));
                                    done.switches += 1;
                                }
                            }
                        }
                        argument += 1;
                        start = j + 1;
                    }
                    _ => {}
                }
            }
            continue;
        }
        // A bracket, not a call: a comparison counted as a number?
        if !compares(text, &tokens, i, close) {
            continue;
        }
        let before = previous_solid(&tokens, i).map(|j| tokens[j]);
        let after = next_solid(&tokens, close).map(|j| tokens[j]);
        let arithmetic = |t: Option<Token>| matches!(t, Some(Token::Operator(a, b)) if matches!(&text[a..b], "+" | "-" | "*" | "/" | "^"));
        let negated = matches!(before, Some(Token::Operator(a, b)) if &text[a..b] == "-")
            && previous_solid(&tokens, previous_solid(&tokens, i).unwrap_or(0))
                .is_some_and(|j| matches!(tokens[j], Token::Operator(a, b) if &text[a..b] == "-"));
        if negated {
            // `--(A1>5)` becomes `N(A1>5)`.
            let minus = previous_solid(&tokens, i).unwrap_or(0);
            let first = previous_solid(&tokens, minus).unwrap_or(0);
            if let Token::Operator(a, _) = tokens[first] {
                edits.push((a, open_at - a, "N".to_string()));
                done.counted += 1;
            }
        } else if arithmetic(before) || arithmetic(after) {
            edits.push((open_at, 0, "N".to_string()));
            done.counted += 1;
        }
    }
    // A date written as text next to + or -: Excel reads it as a date.
    for (i, t) in tokens.iter().enumerate() {
        let Token::Quoted(a, b) = *t else { continue };
        let Some((y, m, d)) = text_date(&text[a..b]) else {
            continue;
        };
        let maths = |j: Option<usize>| {
            j.is_some_and(
                |j| matches!(tokens[j], Token::Operator(x, y) if matches!(&text[x..y], "+" | "-")),
            )
        };
        if maths(previous_solid(&tokens, i)) || maths(next_solid(&tokens, i)) {
            edits.push((a, b - a, format!("DATE({y},{m},{d})")));
            done.dates += 1;
        }
    }
    // A `--` before anything else stays, and is flagged.
    for (i, t) in tokens.iter().enumerate() {
        if let Token::Operator(a, b) = *t
            && &text[a..b] == "-"
            && let Some(j) = next_solid(&tokens, i)
            && matches!(tokens[j], Token::Operator(c, d) if &text[c..d] == "-")
            && !edits.iter().any(|&(at, _, _)| at == a)
            && !previous_solid(&tokens, i)
                .is_some_and(|p| matches!(tokens[p], Token::Operator(c, d) if &text[c..d] == "-"))
        {
            done.flagged += 1;
        }
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (at, removed, new) in edits {
        out.replace_range(at..at + removed, &new);
    }
    (out, done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(text: &str) -> (String, Rewrites) {
        rewrite(text)
    }

    #[test]
    fn a_summed_if_gets_an_else_and_text_dates_become_dates() {
        assert_eq!(
            r("=SUM(IF(A1:A9=C1,B1:B9))").0,
            "=SUM(IF(A1:A9=C1,B1:B9,0))"
        );
        assert_eq!(r("=SUM(IF(A1:A9=C1,B1:B9,1))").1.else_zero, 0);
        assert_eq!(r("=SUM(IF(A1>0,B1:B9))+1").1.else_zero, 1);
        assert_eq!(r("=SUM(IF(A1>0,B1:B9)*2)").1.else_zero, 0);
        assert_eq!(r("=MAX(IF(A1>0,B1:B9))").1.else_zero, 0);
        assert_eq!(
            r("=\"6/1/08\"-\"12/31/2007\"").0,
            "=DATE(2008,6,1)-DATE(2007,12,31)"
        );
        assert_eq!(r("=\"6/1/48\"+1").0, "=DATE(1948,6,1)+1");
        assert_eq!(r("=A1&\"6/1/08\"").1.dates, 0);
        assert_eq!(r("=\"2/30/08\"-1").1.dates, 0);
        assert_eq!(r("=DATE(99,12,31)").0, "=DATE(1999,12,31)");
        assert_eq!(r("=DATE(2001,1,1)").1.years, 0);
        assert_eq!(
            r("=SUMIF(B8:B144,\"56\",Q8:Q144)").0,
            "=SUMIF(B8:B144,56,Q8:Q144)"
        );
        assert_eq!(r("=COUNTIF(B8:B144,\">5\")").1.criteria, 0);
        assert_eq!(r("=VLOOKUP(\"56\",A1:B9,2)").1.criteria, 0);
        assert_eq!(
            positions("=ROW()-1+COLUMN( )", 4, 2).0,
            "=(ROW()+4)-1+(COLUMN( )+2)"
        );
        assert_eq!(positions("=ROW(A1)", 4, 2).0, "=(ROW(A1)+4)");
        assert_eq!(positions("=ROW(A1:A3)", 4, 2).1, 0);
        assert_eq!(positions("=ROW(Prices!A1)", 4, 2).1, 0);
        assert_eq!(positions("=ROW()", 0, 2).1, 0);
        assert_eq!(positions("=ROW()", -3, 0).0, "=(ROW()-3)");
    }

    #[test]
    fn switches_become_true_or_false() {
        assert_eq!(
            r("=VLOOKUP(A1,Rates!A:B,2,0)").0,
            "=VLOOKUP(A1,Rates!A:B,2,FALSE)"
        );
        assert_eq!(r("=vlookup(A1, B:C, 2, 1)").0, "=vlookup(A1, B:C, 2, TRUE)");
        // A numbered mode stays a Number.
        assert_eq!(r("=MATCH(A1,B:B,0)").0, "=MATCH(A1,B:B,0)");
        // Only a bare number is a switch.
        assert_eq!(r("=VLOOKUP(A1,B:C,2,C1)").1.switches, 0);
        assert_eq!(
            r("=IF(A1,VLOOKUP(A1,B:C,2,0),\"x,0\")").0,
            "=IF(A1,VLOOKUP(A1,B:C,2,FALSE),\"x,0\")"
        );
    }

    #[test]
    fn a_comparison_counted_as_a_number_goes_through_n() {
        assert_eq!(r("=SUMPRODUCT(--(A1:A9>5))").0, "=SUMPRODUCT(N(A1:A9>5))");
        assert_eq!(
            r("=SUMPRODUCT((A1:A9=\"West\")*B1:B9)").0,
            "=SUMPRODUCT(N(A1:A9=\"West\")*B1:B9)"
        );
        assert_eq!(r("=B1*(A1>=2)").0, "=B1*N(A1>=2)");
        // A comparison that isn't counted stays.
        assert_eq!(r("=IF((A1>5),1,2)").0, "=IF((A1>5),1,2)");
        assert_eq!(r("=(A1+1)*2").0, "=(A1+1)*2");
    }

    #[test]
    fn other_double_minus_is_flagged() {
        let (text, done) = r("=SUMPRODUCT(--A1:A9)");
        assert_eq!(text, "=SUMPRODUCT(--A1:A9)");
        assert_eq!(done.flagged, 1);
        assert_eq!(r("=--(A1>1)").1.flagged, 0);
    }
}

/// `OFFSET(A1,2,1)` with only numbers after the reference is the plain range
/// it points at, `B3`. Grid has no OFFSET (left out on purpose), so this is
/// its exact form. Works on read pieces; answers the pieces, how many it
/// rewrote, and how many OFFSETs are left (cell-dependent, no exact form).
pub fn offsets(pieces: Vec<crate::refs::Piece>) -> (Vec<crate::refs::Piece>, usize, usize) {
    use crate::refs::{Area, End, Found, Piece};
    let calls = |text: &str| {
        let upper = text.to_ascii_uppercase();
        upper
            .match_indices("OFFSET(")
            .filter(|(at, _)| {
                !upper[..*at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
            })
            .count()
    };
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    let mut done = 0;
    let mut iter = pieces.into_iter().peekable();
    while let Some(piece) = iter.next() {
        let Piece::Ref(found) = piece else {
            out.push(piece);
            continue;
        };
        let opened = matches!(out.last(), Some(Piece::Text(t)) if {
            let upper = t.trim_end().to_ascii_uppercase();
            upper.ends_with("OFFSET(")
                && !upper[..upper.len() - 7]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
        });
        let args = match iter.peek() {
            Some(Piece::Text(t)) if opened => t.find(')').and_then(|close| {
                let inside = t[..close].strip_prefix(',')?;
                let numbers: Option<Vec<i64>> = inside
                    .split(',')
                    .map(|a| a.trim().parse::<i64>().ok())
                    .collect();
                Some((numbers?, close))
            }),
            _ => None,
        };
        let Some((numbers, close)) = args.filter(|(n, _)| (2..=4).contains(&n.len())) else {
            out.push(Piece::Ref(found));
            continue;
        };
        let Area::Cells { rows, columns } = found.area else {
            out.push(Piece::Ref(found));
            continue;
        };
        let height = numbers
            .get(2)
            .copied()
            .unwrap_or(i64::from(rows.1.at - rows.0.at) + 1);
        let width = numbers
            .get(3)
            .copied()
            .unwrap_or(i64::from(columns.1.at - columns.0.at) + 1);
        let top = i64::from(rows.0.at) + numbers[0];
        let left = i64::from(columns.0.at) + numbers[1];
        if top < 0 || left < 0 || height < 1 || width < 1 {
            out.push(Piece::Ref(found));
            continue;
        }
        let end = |at: i64| End {
            at: at as u32,
            fixed: true,
        };
        // Take `OFFSET(` off the text before, and the numbers and `)` off the text after.
        if let Some(Piece::Text(t)) = out.last_mut() {
            let keep = t.trim_end().len() - "OFFSET(".len();
            t.truncate(keep);
        }
        out.push(Piece::Ref(Found {
            sheet: found.sheet,
            area: Area::Cells {
                rows: (end(top), end(top + height - 1)),
                columns: (end(left), end(left + width - 1)),
            },
        }));
        if let Some(Piece::Text(t)) = iter.next() {
            out.push(Piece::Text(t[close + 1..].to_string()));
        }
        done += 1;
    }
    let left = out
        .iter()
        .map(|p| match p {
            Piece::Text(t) => calls(t),
            Piece::Ref(_) => 0,
        })
        .sum();
    (out, done, left)
}

#[cfg(test)]
mod offset_tests {
    use super::offsets;
    use crate::refs::{self, Piece};

    fn show(text: &str) -> (String, usize, usize) {
        let (pieces, done, left) = offsets(refs::read(text).expect("reads"));
        let text = pieces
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
            .collect();
        (text, done, left)
    }

    #[test]
    fn offset_by_numbers_is_the_range_it_points_at() {
        assert_eq!(
            show("SUM(OFFSET(A1,2,1,3,1))"),
            ("SUM($B$3:$B$5)".to_string(), 1, 0)
        );
        assert_eq!(
            show("1-OFFSET(Probs!$O$2,0,3)"),
            ("1-Probs!$D$2".replace("$D", "$R"), 1, 0)
        );
        assert_eq!(
            show("OFFSET(A1,C1,1)"),
            ("OFFSET(A1,C1,1)".to_string(), 0, 1)
        );
        assert_eq!(show("SETOFFSET(A1,1,1)").1, 0);
    }
}
