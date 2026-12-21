//! R87: bounded wildcard matching over original graphemes, with full case folding.
use crate::case::fold;
use unicode_segmentation::UnicodeSegmentation;

pub(super) enum TextPart {
    Literal(String),
    One,
    Many,
}

pub(super) fn pattern(text: &str, ignore_case: bool, wildcards: bool) -> Vec<TextPart> {
    let mut result = Vec::new();
    let mut literal = String::new();
    let mut chars = text.chars().peekable();
    let flush = |literal: &mut String, result: &mut Vec<TextPart>| {
        if !literal.is_empty() {
            result.push(TextPart::Literal(if ignore_case {
                fold(literal)
            } else {
                literal.clone()
            }));
            literal.clear();
        }
    };
    while let Some(ch) = chars.next() {
        match ch {
            '?' | '*' if wildcards => {
                flush(&mut literal, &mut result);
                result.push(if ch == '?' { TextPart::One } else { TextPart::Many });
            }
            '~' if wildcards && chars.peek().is_some_and(|ch| matches!(ch, '*' | '?' | '~')) => {
                literal.push(chars.next().unwrap())
            }
            _ => literal.push(ch),
        }
    }
    flush(&mut literal, &mut result);
    result
}
pub(super) fn units(text: &str, ignore_case: bool) -> Vec<String> {
    text.graphemes(true)
        .map(|g| if ignore_case { fold(g) } else { g.to_owned() })
        .collect()
}
fn literal_end(input: &[String], literal: &str, start: usize) -> Option<usize> {
    let mut offset = 0;
    let mut end = start;
    while offset < literal.len() {
        let piece = input.get(end)?;
        if !literal[offset..].starts_with(piece) {
            return None;
        }
        offset += piece.len();
        end += 1;
    }
    Some(end)
}
pub(super) fn prefix(input: &[String], parts: &[TextPart], start: usize) -> Option<usize> {
    let (mut p, mut t, mut star, mut retry) = (0, start, None, start);
    loop {
        match parts.get(p) {
            None => return Some(t),
            Some(TextPart::Literal(literal)) => {
                if let Some(end) = literal_end(input, literal, t) {
                    t = end;
                    p += 1;
                    continue;
                }
            }
            Some(TextPart::One) if t < input.len() => {
                t += 1;
                p += 1;
                continue;
            }
            Some(TextPart::Many) => {
                star = Some(p);
                retry = t;
                p += 1;
                continue;
            }
            _ => {}
        }
        if let Some(at) = star
            && retry < input.len()
        {
            retry += 1;
            t = retry;
            p = at + 1;
        } else {
            return None;
        }
    }
}
