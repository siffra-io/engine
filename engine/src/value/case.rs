//! R87: names and keys compare without case, by Unicode default case folding
//! with no locale. Every comparison of a name or key goes through here.
//!
//! With no locale, Turkish dotted and dotless i stay apart: `I` matches `i`,
//! and `İ` and `ı` match neither.

use unicase::UniCase;

/// The folded form of a name or key, for use as a lookup key.
pub(crate) fn fold(text: &str) -> String {
    UniCase::new(text).to_folded_case()
}

/// True when two names or keys are the same without case.
pub(crate) fn same(a: &str, b: &str) -> bool {
    UniCase::new(a) == UniCase::new(b)
}
