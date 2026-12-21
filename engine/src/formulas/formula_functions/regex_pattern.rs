//! R211: compile once, classify unsupported syntax and bound exact scans.

use regex_automata::meta::Regex;
use regex_automata::nfa::thompson::WhichCaptures;
use regex_automata::util::captures::Captures;
use regex_automata::{Anchored, Input, Match};
use regex_syntax::ParserBuilder;
use regex_syntax::ast::{ErrorKind, parse};
use regex_syntax::hir::{Hir, HirKind};
use std::cell::Cell;

const MAX_PATTERN_BYTES: usize = 8 * 1024;
const MAX_COMPILED_BYTES: usize = 512 * 1024;
const MAX_WORK: usize = 64 * 1024 * 1024;
const MAX_CALL_WORK: u64 = 256 * MAX_WORK as u64;
const MATCHER_BYTES_PER_WORK_UNIT: usize = 128;
const LOOK_CONTEXT: usize = 4;
pub(super) const WORK_LIMIT: &str = "regex_work_limit";

enum RegexExtent {
    Fixed(usize),
    ScalarRun,
    Suffix,
}

pub(super) struct RegexPattern {
    pub(super) regex: Regex,
    extent: RegexExtent,
    search_weight: usize,
}

impl RegexPattern {
    pub(super) fn compile(source: &str, insensitive: bool, groups: bool) -> Result<Self, &'static str> {
        if source.len() > MAX_PATTERN_BYTES {
            return Err("regex_pattern_too_large");
        }
        let hir = ParserBuilder::new()
            .case_insensitive(insensitive)
            .build()
            .parse(source)
            .map_err(|_| pattern_error(source))?;
        let captures = if groups {
            WhichCaptures::All
        } else {
            WhichCaptures::Implicit
        };
        let regex = Regex::builder()
            .configure(
                Regex::config()
                    .nfa_size_limit(Some(MAX_COMPILED_BYTES))
                    .which_captures(captures),
            )
            .build_from_hir(&hir)
            .map_err(|error| {
                if error.size_limit().is_some() {
                    "regex_pattern_too_large"
                } else {
                    "invalid_regex_pattern"
                }
            })?;
        let extent = match hir.properties().maximum_len() {
            Some(width) => RegexExtent::Fixed(width),
            None if scalar_run(&hir) => RegexExtent::ScalarRun,
            None => RegexExtent::Suffix,
        };
        let search_weight = regex.memory_usage().div_ceil(MATCHER_BYTES_PER_WORK_UNIT).max(1);
        Ok(Self {
            regex,
            extent,
            search_weight,
        })
    }

    pub(super) fn is_match(&self, source: &str, budget: &RegexBudget) -> Result<bool, &'static str> {
        budget.charge_scan(source.len(), self.search_weight)?;
        Ok(self.regex.is_match(source))
    }

    pub(super) fn matches<'a>(&'a self, source: &'a str, budget: &'a RegexBudget) -> RegexMatches<'a> {
        RegexMatches {
            pattern: self,
            source,
            budget,
            next_start: Some(0),
        }
    }
}

fn scalar_run(hir: &Hir) -> bool {
    match hir.kind() {
        HirKind::Capture(capture) => scalar_run(&capture.sub),
        HirKind::Repetition(repeat) if repeat.greedy && repeat.max.is_none() => match repeat.sub.kind() {
            HirKind::Literal(literal) => std::str::from_utf8(&literal.0).is_ok_and(|value| value.chars().count() == 1),
            HirKind::Class(_) => true,
            _ => false,
        },
        _ => false,
    }
}

fn pattern_error(pattern: &str) -> &'static str {
    // The parser reaches real tokens only: escaped metacharacters, classes
    // and extended-mode comments do not accidentally look like look-arounds.
    let Err(error) = parse::Parser::new().parse(pattern) else {
        return "invalid_regex_pattern";
    };
    let offset = error.span().start.offset;
    let tail = &pattern[offset..];
    let before = &pattern[..offset];
    match error.kind() {
        ErrorKind::UnsupportedLookAround if tail.starts_with("(?<") => "regex_lookbehind_not_supported",
        ErrorKind::UnsupportedLookAround => "regex_lookahead_not_supported",
        ErrorKind::RepetitionMissing if before.ends_with('(') => named_assertion(tail),
        ErrorKind::FlagUnrecognized if tail.starts_with('*') && before.ends_with("(?") => {
            "regex_lookahead_not_supported"
        }
        ErrorKind::GroupNameInvalid if tail.starts_with('*') && before.ends_with("(?<") => {
            "regex_lookbehind_not_supported"
        }
        ErrorKind::UnsupportedBackreference
            if !tail.starts_with(r"\0") && escape_is_atom(pattern, offset, error.span().end.offset) =>
        {
            "regex_backreference_not_supported"
        }
        ErrorKind::EscapeUnrecognized
            if backreference_escape(tail) && escape_is_atom(pattern, offset, error.span().end.offset) =>
        {
            "regex_backreference_not_supported"
        }
        ErrorKind::FlagUnrecognized
            if (tail.starts_with("P=") && before.ends_with("(?"))
                || (tail.starts_with('=') && before.ends_with("(?P")) =>
        {
            "regex_backreference_not_supported"
        }
        _ => "invalid_regex_pattern",
    }
}

fn named_assertion(tail: &str) -> &'static str {
    if [
        "*pla:",
        "*nla:",
        "*napla:",
        "*positive_lookahead:",
        "*negative_lookahead:",
        "*non_atomic_positive_lookahead:",
    ]
    .iter()
    .any(|prefix| tail.starts_with(prefix))
    {
        "regex_lookahead_not_supported"
    } else if [
        "*plb:",
        "*nlb:",
        "*naplb:",
        "*positive_lookbehind:",
        "*negative_lookbehind:",
        "*non_atomic_positive_lookbehind:",
    ]
    .iter()
    .any(|prefix| tail.starts_with(prefix))
    {
        "regex_lookbehind_not_supported"
    } else {
        "invalid_regex_pattern"
    }
}

fn backreference_escape(tail: &str) -> bool {
    [r"\k<", r"\k'", r"\k{", r"\g{"]
        .iter()
        .any(|prefix| tail.starts_with(prefix))
        || tail.strip_prefix(r"\g").is_some_and(|rest| {
            let digits = rest.strip_prefix(['+', '-']).unwrap_or(rest);
            digits.starts_with(|character: char| character.is_ascii_digit())
        })
}

fn escape_is_atom(pattern: &str, start: usize, end: usize) -> bool {
    // The AST parser reports bad escapes inside classes too. A probe assertion
    // in the same position is an assertion only outside a character class.
    let probe = format!("{}(?=){}", &pattern[..start], &pattern[end..]);
    parse::Parser::new().parse(&probe).is_err_and(|error| {
        error.span().start.offset == start && matches!(error.kind(), ErrorKind::UnsupportedLookAround)
    })
}

/// Work left for the current item, and for the whole call. Each List or
/// Array item starts with a full item budget; the call's budget grows with
/// its item count up to a fixed ceiling, so a long column is not starved by
/// its earlier rows yet one recalculation slot stays bounded.
pub(super) struct RegexBudget {
    item: Cell<usize>,
    // u64: the call ceiling is past a 32-bit usize on wasm32.
    call: Cell<u64>,
}

impl RegexBudget {
    pub(super) fn new(items: usize) -> Self {
        let items = u64::try_from(items.max(1)).unwrap_or(u64::MAX);
        Self {
            item: Cell::new(MAX_WORK),
            call: Cell::new((MAX_WORK as u64).saturating_mul(items).min(MAX_CALL_WORK)),
        }
    }

    pub(super) fn start_item(&self) {
        self.item.set(MAX_WORK);
    }

    fn left(&self) -> usize {
        usize::try_from(self.call.get()).map_or(self.item.get(), |call| self.item.get().min(call))
    }

    pub(super) fn charge(&self, bytes: usize) -> Result<(), &'static str> {
        let item = self.item.get().checked_sub(bytes).ok_or(WORK_LIMIT)?;
        let call = self.call.get().checked_sub(bytes as u64).ok_or(WORK_LIMIT)?;
        self.item.set(item);
        self.call.set(call);
        Ok(())
    }

    fn charge_scan(&self, bytes: usize, weight: usize) -> Result<(), &'static str> {
        self.charge(scan_cost(bytes, weight))
    }
}

fn scan_cost(bytes: usize, weight: usize) -> usize {
    bytes.saturating_add(1).saturating_mul(weight)
}

pub(super) struct RegexMatches<'a> {
    pattern: &'a RegexPattern,
    source: &'a str,
    budget: &'a RegexBudget,
    next_start: Option<usize>,
}

impl<'a> RegexMatches<'a> {
    pub(super) fn next(&mut self) -> Result<Option<Match>, &'static str> {
        let Some(at) = self.next_start else {
            return Ok(None);
        };
        let remaining = self.source.len() - at;
        let weight = self.pattern.search_weight;
        // Check that a complete search fits before calling the matcher.
        if scan_cost(remaining, weight) > self.budget.left() {
            return Err(WORK_LIMIT);
        }
        let whole = self
            .pattern
            .regex
            .find(Input::new(self.source).span(at..self.source.len()));
        let searched = whole.map_or(remaining, |found| {
            match self.pattern.extent {
                // Finite patterns only inspect the earliest start and its maximum width.
                RegexExtent::Fixed(width) => (found.start() - at).saturating_add(width),
                // A single greedy scalar run stops at the first scalar it cannot consume.
                RegexExtent::ScalarRun => found.end() - at,
                // Other unbounded patterns can retry over the full suffix.
                RegexExtent::Suffix => remaining,
            }
            .saturating_add(LOOK_CONTEXT)
            .min(remaining)
        });
        self.budget.charge_scan(searched, weight)?;
        // A nonempty match can be followed by an empty match at its end.
        // After an empty hit, advance one Unicode scalar to avoid repetition.
        self.next_start = whole.and_then(|found| {
            if found.is_empty() {
                self.source[found.end()..]
                    .chars()
                    .next()
                    .map(|character| found.end() + character.len_utf8())
            } else {
                Some(found.end())
            }
        });
        Ok(whole)
    }

    pub(super) fn capture(&self, whole: Match, groups: &mut Captures) -> Result<(), &'static str> {
        // Each active state can carry the start and end slots for every
        // group. Account for those slots even when the match is empty.
        let slot_count = self.pattern.regex.group_info().slot_len();
        let weight = self.pattern.search_weight.saturating_mul(slot_count);
        self.budget.charge_scan(whole.len(), weight)?;
        let input = Input::new(self.source).span(whole.range()).anchored(Anchored::Yes);
        self.pattern.regex.captures(input, groups);
        debug_assert_eq!(groups.get_match(), Some(whole));
        Ok(())
    }
}
