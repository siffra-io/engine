//! Empty keys (R170). Excel reads an empty cell given as a lookup key or a
//! criteria as 0: `=VLOOKUP(B1,A:C,2,FALSE)` with B1 empty finds the row
//! keyed 0, and `=COUNTIF(A:A,B1)` counts zeros. Grid finds or counts the
//! empty cells. A key that is one cell, empty now, is written
//! `IF(ISBLANK(B1),0,B1)`: the same answer today, and the same as `B1` once
//! the cell is filled.

use crate::habits::{Token, next_solid, previous_solid, tokens};
use crate::refs::{Area, Found, Piece};

/// The arguments that are keys or criteria, by function, from 1.
fn is_key(function: &str, argument: usize) -> bool {
    match function {
        "VLOOKUP" | "HLOOKUP" | "LOOKUP" | "MATCH" | "XLOOKUP" | "XMATCH" => argument == 1,
        "COUNTIF" | "SUMIF" | "AVERAGEIF" => argument == 2,
        "COUNTIFS" => argument.is_multiple_of(2),
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => {
            argument >= 3 && !argument.is_multiple_of(2)
        }
        _ => false,
    }
}

/// Whether an argument (from 1) is a criteria of a COUNTIF-like function.
pub(crate) fn is_criteria(function: &str, argument: usize) -> bool {
    let bare = function.trim_start_matches("_XLFN.");
    !matches!(
        bare,
        "VLOOKUP" | "HLOOKUP" | "LOOKUP" | "MATCH" | "XLOOKUP" | "XMATCH"
    ) && is_key(bare, argument)
}

/// The pieces with each empty one-cell key wrapped, and how many were, or
/// `None` when none is.
pub fn wrap(pieces: &[Piece], empty: impl Fn(&Found) -> bool) -> Option<(Vec<Piece>, usize)> {
    let one_cell = |f: &Found| matches!(f.area, Area::Cells { rows, columns } if rows.0 == rows.1 && columns.0 == columns.1);
    if !pieces
        .iter()
        .any(|p| matches!(p, Piece::Ref(f) if one_cell(f) && empty(f)))
    {
        return None;
    }
    // The text again, with each reference as one word, to find its place.
    let mut text = String::new();
    let mut starts = Vec::with_capacity(pieces.len());
    for p in pieces {
        starts.push(text.len());
        match p {
            Piece::Text(t) => text.push_str(t),
            Piece::Ref(_) => text.push_str("R1"),
        }
    }
    let list = tokens(&text);
    let mut out = Vec::with_capacity(pieces.len());
    let mut wrapped = 0;
    for (i, p) in pieces.iter().enumerate() {
        let Piece::Ref(found) = p else {
            out.push(p.clone());
            continue;
        };
        let key = one_cell(found)
            && empty(found)
            && list
                .iter()
                .position(|t| matches!(*t, Token::Word(s, _) if s == starts[i]))
                .is_some_and(|at| key_argument(&text, &list, at));
        if key {
            out.push(Piece::Text("IF(ISBLANK(".into()));
            out.push(Piece::Ref(found.clone()));
            out.push(Piece::Text("),0,".into()));
            out.push(p.clone());
            out.push(Piece::Text(")".into()));
            wrapped += 1;
        } else {
            out.push(p.clone());
        }
    }
    (wrapped > 0).then_some((out, wrapped))
}

/// Whether the word at `at` is a whole key or criteria argument.
fn key_argument(text: &str, list: &[Token], at: usize) -> bool {
    let (Some(before), Some(after)) = (previous_solid(list, at), next_solid(list, at)) else {
        return false;
    };
    if !matches!(list[before], Token::Open(_) | Token::Comma(_))
        || !matches!(list[after], Token::Close(_) | Token::Comma(_))
    {
        return false;
    }
    let mut depth = 0usize;
    let mut argument = 1;
    for j in (0..at).rev() {
        match list[j] {
            Token::Close(_) => depth += 1,
            Token::Open(_) if depth == 0 => {
                let Some(Token::Word(a, b)) = j.checked_sub(1).map(|k| list[k]) else {
                    return false;
                };
                let name = text[a..b].to_ascii_uppercase();
                return is_key(name.trim_start_matches("_XLFN."), argument);
            }
            Token::Open(_) => depth -= 1,
            Token::Comma(_) if depth == 0 => argument += 1,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refs;

    fn show(pieces: &[Piece]) -> String {
        pieces
            .iter()
            .map(|p| match p {
                Piece::Text(t) => t.clone(),
                Piece::Ref(f) => refs::area_text(&f.area),
            })
            .collect()
    }

    #[test]
    fn an_empty_key_reads_as_zero() {
        let empty = |f: &Found| matches!(f.area, Area::Cells { rows, .. } if rows.0.at == 0);
        let at = |text: &str| match wrap(&refs::read(text).expect("reads"), empty) {
            Some((pieces, n)) => (show(&pieces), n),
            None => (text.to_string(), 0),
        };
        assert_eq!(
            at("VLOOKUP(B1,C1:D9,2,FALSE)"),
            ("VLOOKUP(IF(ISBLANK(B1),0,B1),C1:D9,2,FALSE)".to_string(), 1)
        );
        assert_eq!(at("COUNTIF(C2:C9,B1)").1, 1);
        assert_eq!(at("COUNTIFS(C2:C9,B1,D2:D9,A1)").1, 2);
        assert_eq!(at("SUMIFS(E2:E9,C2:C9,B1)").1, 1);
        // Filled keys, ranges and other arguments stay.
        assert_eq!(at("VLOOKUP(B2,C1:D9,2,FALSE)").1, 0);
        assert_eq!(at("COUNTIF(B1,C2)").1, 0);
        assert_eq!(at("VLOOKUP(B1&\"x\",C2:D9,2,FALSE)").1, 0);
        assert_eq!(at("SUM(B1)").1, 0);
    }
}
