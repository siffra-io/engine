//! R211: compiled regular expressions shared by one recalculation run.
//!
//! Like the run-only lookup index (R171), the cache is derived and lives only
//! while a run lasts: never in the document, history or wire format. A run
//! starts with an empty cache, so nothing outlives the run's own formulas.
//! Evaluation outside a run (questions, validation) compiles every time.
//! Compiling depends only on the pattern text, case sensitivity and whether
//! capture groups are kept, so a cached pattern answers exactly as a new one.

use super::regex_pattern::RegexPattern;
use crate::shared::Shared;
use std::collections::HashMap;

/// At most this many patterns, and this many bytes of compiled matchers and
/// pattern text; a full cache starts over.
const MOST_PATTERNS: usize = 64;
const MOST_BYTES: usize = 8 * 1024 * 1024;

type Compiled = Result<Shared<RegexPattern>, &'static str>;

#[derive(Default)]
pub(crate) struct RegexCache {
    /// By case-insensitivity and kept groups, then pattern text.
    compiled: [HashMap<Box<str>, Compiled>; 4],
    patterns: usize,
    bytes: usize,
}

/// A compiled pattern, from the run's cache when there is one.
pub(super) fn compile(
    cache: Option<&std::cell::RefCell<RegexCache>>,
    source: &str,
    insensitive: bool,
    groups: bool,
) -> Compiled {
    let fresh = || RegexPattern::compile(source, insensitive, groups).map(Shared::new);
    let Some(cache) = cache else {
        return fresh();
    };
    let lane = usize::from(insensitive) * 2 + usize::from(groups);
    if let Some(found) = cache.borrow().compiled[lane].get(source) {
        return found.clone();
    }
    let compiled = fresh();
    let bytes = source.len() + compiled.as_ref().map_or(0, |pattern| pattern.regex.memory_usage());
    let mut cache = cache.borrow_mut();
    if cache.patterns >= MOST_PATTERNS || cache.bytes + bytes > MOST_BYTES {
        *cache = RegexCache::default();
    }
    if bytes <= MOST_BYTES {
        cache.patterns += 1;
        cache.bytes += bytes;
        cache.compiled[lane].insert(source.into(), compiled.clone());
    }
    compiled
}
