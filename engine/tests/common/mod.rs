//! Shared by the P4 and P5 checks: a small Rust lexer, so the checks read code
//! the way the compiler does. Comments are dropped, and string and char literals
//! become one token each, so text inside them can't hide code or fake it.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// One token of Rust source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// An identifier or keyword, raw identifiers without their `r#`.
    Ident(String),
    /// A lifetime or label, such as `'static`, without the quote.
    Lifetime(String),
    /// A string literal of any flavour, with its text as written (escapes kept).
    Str(String),
    /// A char or byte literal, or a number.
    Literal,
    /// One punctuation character.
    Punct(char),
}

/// Splits Rust source into tokens. It follows the parts of the grammar that can
/// hide code from a line scan: line and nested block comments, plain, byte, C
/// and raw strings, and chars against lifetimes.
pub fn lex(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let next = chars.get(at + 1).copied();
        if c.is_whitespace() {
            at += 1;
        } else if c == '/' && next == Some('/') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if c == '/' && next == Some('*') {
            at = skip_block_comment(&chars, at);
        } else if let Some((text, end)) = string_at(&chars, at) {
            tokens.push(Token::Str(text));
            at = end;
        } else if c == '\'' {
            let (token, end) = quote_at(&chars, at);
            tokens.push(token);
            at = end;
        } else if c == 'b' && next == Some('\'') {
            let (_, end) = quote_at(&chars, at + 1);
            tokens.push(Token::Literal);
            at = end;
        } else if is_ident_start(c) {
            let start = at;
            while at < chars.len() && is_ident_continue(chars[at]) {
                at += 1;
            }
            let mut word: String = chars[start..at].iter().collect();
            if word == "r" && chars.get(at) == Some(&'#') && chars.get(at + 1).is_some_and(|&c| is_ident_start(c)) {
                let start = at + 1;
                at = start;
                while at < chars.len() && is_ident_continue(chars[at]) {
                    at += 1;
                }
                word = chars[start..at].iter().collect();
            }
            tokens.push(Token::Ident(word));
        } else if c.is_ascii_digit() {
            while at < chars.len()
                && (is_ident_continue(chars[at])
                    || chars[at] == '.' && chars.get(at + 1).is_some_and(char::is_ascii_digit))
            {
                at += 1;
            }
            tokens.push(Token::Literal);
        } else {
            tokens.push(Token::Punct(c));
            at += 1;
        }
    }
    tokens
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn skip_block_comment(chars: &[char], mut at: usize) -> usize {
    let mut depth = 0;
    while at < chars.len() {
        if chars[at] == '/' && chars.get(at + 1) == Some(&'*') {
            depth += 1;
            at += 2;
        } else if chars[at] == '*' && chars.get(at + 1) == Some(&'/') {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    at
}

/// A string literal starting here: `"…"`, `b"…"`, `c"…"`, or a raw one with
/// any number of `#`. Returns its text and where it ends.
fn string_at(chars: &[char], at: usize) -> Option<(String, usize)> {
    let mut start = at;
    // An identifier character before the prefix means this is not a prefix.
    if at > 0 && is_ident_continue(chars[at - 1]) {
        return None;
    }
    if matches!(chars.get(start), Some('b' | 'c')) {
        start += 1;
    }
    let raw = chars.get(start) == Some(&'r');
    if raw {
        start += 1;
    }
    let mut hashes = 0;
    while raw && chars.get(start + hashes) == Some(&'#') {
        hashes += 1;
    }
    let open = start + hashes;
    if chars.get(open) != Some(&'"') {
        return None;
    }
    let mut end = open + 1;
    let mut text = String::new();
    loop {
        let c = *chars.get(end)?;
        if !raw && c == '\\' {
            text.push(c);
            text.extend(chars.get(end + 1));
            end += 2;
            continue;
        }
        if c == '"' && (0..hashes).all(|i| chars.get(end + 1 + i) == Some(&'#')) {
            return Some((text, end + 1 + hashes));
        }
        text.push(c);
        end += 1;
    }
}

/// A char literal or a lifetime starting at a `'`.
fn quote_at(chars: &[char], at: usize) -> (Token, usize) {
    let next = chars.get(at + 1).copied();
    if next == Some('\\') {
        // Skip the escaped character itself, which may be a quote: `'\''`.
        let mut end = at + 3;
        while end < chars.len() && chars[end] != '\'' {
            end += 1;
        }
        return (Token::Literal, end + 1);
    }
    if chars.get(at + 2) == Some(&'\'') {
        return (Token::Literal, at + 3);
    }
    let mut end = at + 1;
    while end < chars.len() && is_ident_continue(chars[end]) {
        end += 1;
    }
    (Token::Lifetime(chars[at + 1..end].iter().collect()), end)
}

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every file with one of these extensions under `dir`, outside `target/`.
pub fn files(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    stack.push(path);
                }
            } else if extensions.iter().any(|e| path.extension().unwrap_or_default() == *e) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Every Rust source in the crate, with its text.
pub fn sources() -> Vec<(PathBuf, String)> {
    files(&crate_dir(), &["rs"])
        .into_iter()
        .map(|path| (path.clone(), fs::read_to_string(path).unwrap()))
        .collect()
}
