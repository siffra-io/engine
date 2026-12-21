//! R12, R13: the one namespace, and which block names can be used.

use std::collections::BTreeMap;

use crate::address::Reference;
use crate::case::fold;
use crate::document::BlockId;
use crate::error::EngineError;
use crate::shared::Text;
use crate::slot::Slot;

/// A named item's stable id (R50). It never changes, whatever the item is
/// called. Ids are counted per document and never reused (R11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NameId(pub u32);

/// A named item (R50): a name in the namespace (R12) and what it holds.
#[derive(Clone, Debug)]
pub struct NamedItem {
    pub name: Text,
    pub content: Named,
}

/// What a named item holds (R50).
#[derive(Clone, Debug)]
pub enum Named {
    /// A reference: one slot address for now (ranges come in step 5). Grid
    /// inserts and deletes shift it (R42).
    Reference(Reference),
    /// A value of its own, of any kind except a Grid. A named item is a slot
    /// (R30), so this is a whole record (R31).
    Value(Slot),
}

/// What holds a name in the namespace. A Table is named by its block (R12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Block(BlockId),
    /// A named item (R50).
    Name(NameId),
}

/// Block names, table names and named items share one namespace for the whole
/// document, compared without case (R12). Sheets aren't in it (R10).
#[derive(Clone, Debug, Default)]
pub struct Namespace {
    taken: BTreeMap<String, Owner>,
}

impl Namespace {
    pub fn new() -> Namespace {
        Namespace::default()
    }

    pub fn is_taken(&self, name: &str) -> bool {
        self.taken.contains_key(&fold(name))
    }

    /// What holds this name, if anything.
    pub fn owner(&self, name: &str) -> Option<Owner> {
        self.taken.get(&fold(name)).copied()
    }
}

/// Changes, crate-only: the outside world goes through `Document::apply` (step 8).
impl Namespace {
    /// Takes a name for an owner. A name another owner holds is refused with
    /// `name_taken` (R12); the same owner taking it again is fine.
    pub(crate) fn claim(&mut self, name: &str, owner: Owner) -> Result<(), EngineError> {
        match self.owner(name) {
            Some(holder) if holder != owner => Err(EngineError::NameTaken),
            _ => {
                self.taken.insert(fold(name), owner);
                Ok(())
            }
        }
    }

    pub(crate) fn release(&mut self, name: &str) -> bool {
        self.taken.remove(&fold(name)).is_some()
    }
}

/// R13: a block name uses letters, digits and spaces only, with no space at the
/// start or end, and can't be empty. It can't be all capital letters, a number,
/// TRUE or FALSE, or look like a cell reference.
///
/// "All capital letters" means at least one letter and no lowercase letters. A
/// cell reference is uppercase only, so every one (`A1`, `R1C1`) is already all
/// capitals, and `a1` or `Tax2023` are names. TRUE, FALSE and `this` (R137)
/// are refused in any case, because names are looked up without case (R87).
///
/// A letter is any Unicode letter (`char::is_alphabetic`); a digit is only an
/// ASCII digit, 0 to 9. Named items' names follow the same rule
/// (R50).
pub(crate) fn check_block_name(name: &str) -> Result<(), EngineError> {
    let allowed = |c: char| is_letter(c) || c.is_ascii_digit() || c == ' ';
    let trimmed = !name.starts_with(' ') && !name.ends_with(' ');
    if name.is_empty() || !trimmed || !name.chars().all(allowed) {
        return Err(EngineError::InvalidBlockName);
    }
    let all_capitals = name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase);
    // R137: `this` is the block that holds a formula, so nothing can be
    // called that, in any spelling.
    let reserved = ["true", "false", "this"]
        .iter()
        .any(|word| crate::case::same(name, word));
    if all_capitals || is_number(name) || reserved {
        return Err(EngineError::InvalidBlockName);
    }
    Ok(())
}

/// A plain decimal number: optional sign, digits with an optional point, and
/// an optional exponent.
fn is_number(text: &str) -> bool {
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let mantissa_ok = !(whole.is_empty() && fraction.is_empty()) && digits(whole) && digits(fraction);
    let exponent_ok = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !exponent.is_empty() && digits(exponent)
    });
    mantissa_ok && exponent_ok
}

/// R10, R25: a sheet or field name can't be empty or have a space at the start
/// or end. Anything else answers `invalid_name`.
pub(crate) fn check_name(name: &str) -> Result<(), EngineError> {
    if name.is_empty() || name.starts_with(' ') || name.ends_with(' ') {
        return Err(EngineError::InvalidName);
    }
    Ok(())
}

/// R20: an Object key uses letters, digits and `_` only, and can't start with a
/// digit. Letters and digits are as in R13. Anything else answers
/// `invalid_name`.
pub(crate) fn check_key(key: &str) -> Result<(), EngineError> {
    if is_plain(key) {
        Ok(())
    } else {
        Err(EngineError::InvalidName)
    }
}

/// Letters, digits and `_`, not empty and not starting with a digit: every key
/// (R20), and a field name that R41 writes without quotes.
pub(crate) fn is_plain(text: &str) -> bool {
    let mut chars = text.chars();
    let first_ok = chars.next().is_some_and(|c| is_letter(c) || c == '_');
    first_ok && chars.all(|c| is_letter(c) || c.is_ascii_digit() || c == '_')
}

/// R13: a letter is any Unicode letter.
pub(crate) fn is_letter(c: char) -> bool {
    c.is_alphabetic()
}
