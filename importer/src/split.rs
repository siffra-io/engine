//! Ranges that may be split across blocks (step 3). A Grid reference sits
//! in one block, so a range read across two blocks used to join them
//! (pass 5). When the range is a whole argument of a function that gives the
//! same answer for one range as for its parts (`SUM(A1:A9)` is
//! `SUM(A1:A4, A6:A9)`, and blank cells count for nothing), the range is
//! written as one piece per block instead and the blocks stay apart.

use crate::habits::{Token, next_solid, previous_solid, tokens};
use crate::refs::{Area, Piece};

/// Functions whose answer over a range equals their answer over its parts,
/// with blank cells left out.
const SPLITS: &[&str] = &["SUM", "COUNT", "COUNTA", "AVERAGE", "MAX", "MIN", "PRODUCT"];

/// Functions of these whose answer is the same with text and TRUE/FALSE
/// cells left out of a range: Excel skips them, Grid refuses them.
pub const SKIP_TEXT: &[&str] = &["SUM", "COUNT", "AVERAGE", "MAX", "MIN", "PRODUCT"];

/// For each piece, the function it is given whole to when it is a range
/// given to one of the functions above, so that it may be written as
/// several pieces.
pub fn splittable(pieces: &[Piece]) -> Vec<Option<&'static str>> {
    let mut out = vec![None; pieces.len()];
    if !pieces
        .iter()
        .any(|p| matches!(p, Piece::Ref(f) if !matches!(f.area, Area::Cells { rows, columns } if rows.0 == rows.1 && columns.0 == columns.1)))
    {
        return out;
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
    for (i, p) in pieces.iter().enumerate() {
        let Piece::Ref(_) = p else { continue };
        let Some(at) = list
            .iter()
            .position(|t| matches!(*t, Token::Word(s, _) if s == starts[i]))
        else {
            continue;
        };
        let (Some(before), Some(after)) = (previous_solid(&list, at), next_solid(&list, at)) else {
            continue;
        };
        if !matches!(list[after], Token::Close(_) | Token::Comma(_)) {
            continue;
        }
        // The call it is an argument of: walk back to its open bracket.
        let mut depth = 0usize;
        let mut open = None;
        for j in (0..=before).rev() {
            match list[j] {
                Token::Close(_) => depth += 1,
                Token::Open(_) if depth == 0 => {
                    open = Some(j);
                    break;
                }
                Token::Open(_) => depth -= 1,
                _ => {}
            }
        }
        let Some(open) = open else { continue };
        // Nothing but other arguments between the bracket and the range.
        if !matches!(list[before], Token::Open(_) | Token::Comma(_)) {
            continue;
        }
        let name = match open.checked_sub(1).map(|k| list[k]) {
            Some(Token::Word(a, b)) => text[a..b].to_ascii_uppercase(),
            _ => continue,
        };
        let bare = name.trim_start_matches("_XLFN.");
        out[i] = SPLITS.iter().find(|&&f| f == bare).copied();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refs;

    #[test]
    fn whole_ranges_in_sums_may_split() {
        let at = |text: &str| {
            splittable(&refs::read(text).expect("reads"))
                .iter()
                .filter(|s| s.is_some())
                .count()
        };
        assert_eq!(at("SUM(A1:A9)"), 1);
        assert_eq!(at("1+MAX(B2:B5,C2:C5)"), 2);
        assert_eq!(at("SUM( A1:A9 , 3)"), 1);
        assert_eq!(at("SUM(A1:A9*2)"), 0);
        assert_eq!(at("SUM((A1:A9))"), 0);
        assert_eq!(at("SUMPRODUCT(A1:A9)"), 0);
        assert_eq!(at("A1+SUM(B1)"), 0);
        assert_eq!(at("VLOOKUP(A1,B1:C9,2)"), 0);
    }
}
