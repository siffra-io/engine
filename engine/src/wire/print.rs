//! R113: the debug printer. Any message, request or answer, as readable
//! text, for tests and the debug overlay. Keys are shown by their text.

use crate::address::Keys;
use crate::wire::bytes::ByteReader;
use crate::wire::codes::{ANSWER, MessageKind, UNREADABLE};
use crate::wire::reply::read_reply;
use crate::wire::request::read_request;

/// A message as text: what it is, its request id, and everything in it. A
/// message that doesn't read prints why.
pub fn print(message: &[u8]) -> String {
    let header = match ByteReader::open(message) {
        Ok((header, _)) => header,
        Err(error) => return format!("unreadable message: {error:?}\n"),
    };
    let mut keys = Keys::default();
    let answer = header.kind & ANSWER != 0;
    let name = match MessageKind::from_number(header.kind & !ANSWER) {
        Some(kind) => kind.model_name(),
        None if header.kind == UNREADABLE => "unreadable",
        None => "unknown",
    };
    let side = if answer { "answer" } else { "request" };
    let body = if answer {
        read_reply(message, &mut keys).map(|(_, reply)| format!("{reply:#?}"))
    } else {
        read_request(message, &mut keys).map(|(_, request)| format!("{request:#?}"))
    };
    match body {
        Ok(text) => format!("{name} {side} #{}\n{}\n", header.request, spell(&text, &keys)),
        Err(error) => format!("{name} {side} #{} that doesn't read: {error:?}\n", header.request),
    }
}

/// Writes each `KeyId(n)` as the key's text (pretty printing may break it
/// over lines).
fn spell(text: &str, keys: &Keys) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("KeyId(") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 6..];
        let inner = after.find(')').map(|end| &after[..end]);
        let spelled = inner
            .and_then(|inner| inner.trim().trim_end_matches(',').trim().parse().ok())
            .and_then(|n| keys.spelling(crate::address::KeyId(n)));
        match (spelled, inner) {
            (Some(key), Some(inner)) => {
                out.push_str(&format!("{key:?}"));
                rest = &after[inner.len() + 1..];
            }
            _ => {
                out.push_str("KeyId(");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
