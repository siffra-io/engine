//! R211: typed REGEXTEST, REGEXEXTRACT and REGEXREPLACE.

use super::regex_cache;
use super::regex_pattern::{RegexBudget, RegexPattern, WORK_LIMIT};
use super::regex_replace::{RegexReplacement, replace};
use super::text_common::{bad, number_arg, output, text, text_arg};
use super::transform::try_transform;
use crate::list::List;
use crate::{Call, EngineError, ErrorKind, Slot, Value};
use std::mem::size_of;

enum RegexMode {
    Test,
    Extract(u8),
    Replace { text: String, occurrence: i64 },
}

pub(crate) fn regex_formula(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if matches!(input, Value::Error(_)) {
        return Ok(input);
    }
    let pattern_value = call.value(1)?;
    let pattern = match text(call, &pattern_value, 1) {
        Ok(t) => t,
        Err(error) => return Ok(error),
    };
    let (mode, sensitivity_at) = match call.name() {
        "REGEXTEST" => (RegexMode::Test, 2),
        "REGEXEXTRACT" => match number_arg(call, 2, 0.0)? {
            Ok(n) if (0.0..=2.0).contains(&n.trunc()) => (RegexMode::Extract(n.trunc() as u8), 3),
            Ok(_) => return Ok(bad(call, 2, "invalid_regex_return_mode")),
            Err(error) => return Ok(error),
        },
        _ => {
            let text = match text_arg(call, 2, "")? {
                Ok(t) => t,
                Err(error) => return Ok(error),
            };
            let occurrence = match number_arg(call, 3, 0.0)? {
                Ok(n) => n.trunc() as i64,
                Err(error) => return Ok(error),
            };
            (RegexMode::Replace { text, occurrence }, 4)
        }
    };
    let insensitive = match number_arg(call, sensitivity_at, 0.0)? {
        Ok(n) if n.trunc() == 0.0 => false,
        Ok(n) if n.trunc() == 1.0 => true,
        Ok(_) => return Ok(bad(call, sensitivity_at, "invalid_regex_case_sensitivity")),
        Err(error) => return Ok(error),
    };
    let groups = match &mode {
        RegexMode::Extract(2) => true,
        RegexMode::Replace { text, .. } => text.contains('$'),
        _ => false,
    };
    let pattern = match regex_cache::compile(call.eval.regex, pattern, insensitive, groups) {
        Ok(pattern) => pattern,
        Err(reason) => return Ok(bad(call, 1, reason)),
    };
    let items = match &input {
        Value::Array(array) => array.rows().saturating_mul(array.columns()),
        Value::List(list) => list.len(),
        _ => 1,
    };
    let budget = RegexBudget::new(items);
    let replacement = match &mode {
        RegexMode::Replace { text, .. } => RegexReplacement::parse(text, &pattern.regex, &budget),
        _ => Err("invalid_regex_replacement"),
    };
    if matches!(replacement, Err(WORK_LIMIT)) {
        return Ok(bad(call, 2, WORK_LIMIT));
    }
    try_transform(call, &input, |value| {
        budget.start_item();
        let source = match text(call, value, 0) {
            Ok(source) => source,
            Err(error) => return Ok(error),
        };
        match &mode {
            RegexMode::Test => Ok(match pattern.is_match(source, &budget) {
                Ok(found) => Value::boolean(found),
                Err(reason) => bad(call, 0, reason),
            }),
            RegexMode::Extract(mode) => extract(call, &pattern, source, *mode, &budget),
            RegexMode::Replace { occurrence, .. } => {
                let template = replacement.as_ref().map_err(|reason| *reason);
                Ok(match replace(&pattern, source, template, *occurrence, &budget) {
                    Ok(text) => output(call, text),
                    Err(reason) => bad(call, if reason == "invalid_regex_replacement" { 2 } else { 0 }, reason),
                })
            }
        }
    })
}

fn extract(
    call: &Call<'_, '_>,
    pattern: &RegexPattern,
    source: &str,
    mode: u8,
    budget: &RegexBudget,
) -> Result<Value, EngineError> {
    let missing = || -> Value {
        call.fail(ErrorKind::NotAvailable, "regex_match_not_found")
            .argument(2)
            .into()
    };
    if mode == 2 && pattern.regex.captures_len() <= 1 {
        return Ok(bad(call, 1, "regex_capture_groups_required"));
    }
    let mut hits = pattern.matches(source, budget);
    let first = match hits.next() {
        Ok(Some(first)) => first,
        Ok(None) => return Ok(missing()),
        Err(reason) => return Ok(bad(call, 0, reason)),
    };
    if mode == 0 {
        return Ok(output(call, source[first.range()].into()));
    }
    if mode == 2 {
        let mut captures = pattern.regex.create_captures();
        if let Err(reason) = hits.capture(first, &mut captures) {
            return Ok(bad(call, 0, reason));
        }
        let mut groups = List::new();
        for group in captures.iter().skip(1) {
            let len = group.map_or(0, |found| found.len());
            if let Err(reason) = budget.charge(len + size_of::<Slot>()) {
                return Ok(bad(call, 0, reason));
            }
            let value = match group {
                Some(group) => output(call, source[group.range()].into()),
                None => call
                    .fail(ErrorKind::NotAvailable, "regex_group_not_matched")
                    .argument(2)
                    .into(),
            };
            groups.push(Slot::new(value))?;
        }
        return Ok(groups.into());
    }

    let mut result = List::new();
    let mut hit = first;
    loop {
        if let Err(reason) = budget.charge(hit.len() + size_of::<Slot>()) {
            return Ok(bad(call, 0, reason));
        }
        result.push(Slot::new(output(call, source[hit.range()].into())))?;
        match hits.next() {
            Ok(Some(next)) => hit = next,
            Ok(None) => return Ok(result.into()),
            Err(reason) => return Ok(bad(call, 0, reason)),
        }
    }
}
