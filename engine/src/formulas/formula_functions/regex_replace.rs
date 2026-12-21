//! R211: Excel group replacement and occurrence selection.

use super::regex_pattern::{RegexBudget, RegexPattern};
use super::text_common::TextBuffer;
use regex_automata::meta::Regex;
use regex_automata::util::captures::Captures;
use regex_automata::{Match, PatternID};
use std::mem::size_of;

const BAD_REPLACEMENT: &str = "invalid_regex_replacement";

enum RegexReplacementPart<'a> {
    Text(&'a str),
    Group(usize),
}

pub(super) struct RegexReplacement<'a>(Vec<RegexReplacementPart<'a>>);

impl<'a> RegexReplacement<'a> {
    pub(super) fn parse(mut input: &'a str, regex: &Regex, budget: &RegexBudget) -> Result<Self, &'static str> {
        budget.charge(input.len())?;
        let mut template = Vec::new();
        while let Some((literal, after)) = input.split_once('$') {
            budget.charge(2 * size_of::<RegexReplacementPart<'_>>())?;
            template.push(RegexReplacementPart::Text(literal));
            if let Some(rest) = after.strip_prefix('$') {
                template.push(RegexReplacementPart::Text("$"));
                input = rest;
                continue;
            }
            let (group, rest) = group_token(after).ok_or(BAD_REPLACEMENT)?;
            let index = if let Ok(index) = group.parse::<usize>() {
                (index < regex.captures_len()).then_some(index)
            } else {
                regex.group_info().to_index(PatternID::ZERO, group)
            }
            .ok_or(BAD_REPLACEMENT)?;
            template.push(RegexReplacementPart::Group(index));
            input = rest;
        }
        template.push(RegexReplacementPart::Text(input));
        Ok(Self(template))
    }

    fn needs_groups(&self) -> bool {
        self.0
            .iter()
            .any(|part| matches!(part, RegexReplacementPart::Group(index) if *index > 0))
    }

    fn write(
        &self,
        source: &str,
        whole: Match,
        captures: Option<&Captures>,
        target: &mut TextBuffer,
        budget: &RegexBudget,
    ) -> Result<(), &'static str> {
        for part in &self.0 {
            let chunk = match part {
                RegexReplacementPart::Text(text) => text,
                RegexReplacementPart::Group(0) => &source[whole.range()],
                RegexReplacementPart::Group(index) => captures
                    .and_then(|groups| groups.get_group(*index))
                    .map_or("", |span| &source[span.range()]),
            };
            append(target, budget, chunk)?;
        }
        Ok(())
    }
}

fn group_token(after_dollar: &str) -> Option<(&str, &str)> {
    if let Some(braced) = after_dollar.strip_prefix('{') {
        return braced.split_once('}');
    }
    let first = after_dollar.chars().next()?;
    let end = if first.is_ascii_digit() {
        after_dollar.bytes().take_while(u8::is_ascii_digit).count()
    } else if first == '_' || first.is_alphabetic() {
        after_dollar
            .find(|c: char| c != '_' && !c.is_alphanumeric())
            .unwrap_or(after_dollar.len())
    } else {
        return None;
    };
    Some(after_dollar.split_at(end))
}

fn append(target: &mut TextBuffer, budget: &RegexBudget, text: &str) -> Result<(), &'static str> {
    budget.charge(text.len().saturating_add(1))?;
    target.push(text).map_err(|()| "text_result_too_long")
}

pub(super) fn replace(
    pattern: &RegexPattern,
    source: &str,
    replacement: Result<&RegexReplacement<'_>, &'static str>,
    occurrence: i64,
    budget: &RegexBudget,
) -> Result<String, &'static str> {
    let occurrence = if occurrence < 0 {
        let mut matches = pattern.matches(source, budget);
        let mut count = 0u64;
        while matches.next()?.is_some() {
            count += 1;
        }
        let back = occurrence.unsigned_abs();
        if back > count {
            return Ok(source.to_owned());
        }
        count - back + 1
    } else {
        occurrence.unsigned_abs()
    };
    let mut target = TextBuffer::new();
    let mut matches = pattern.matches(source, budget);
    let mut captures = replacement
        .is_ok_and(RegexReplacement::needs_groups)
        .then(|| pattern.regex.create_captures());
    let (mut seen, mut previous_end) = (0, 0);
    while let Some(whole) = matches.next()? {
        seen += 1;
        if occurrence != 0 && occurrence != seen {
            continue;
        }
        append(&mut target, budget, &source[previous_end..whole.start()])?;
        if let Some(captures) = &mut captures {
            matches.capture(whole, captures)?;
        }
        replacement?.write(source, whole, captures.as_ref(), &mut target, budget)?;
        previous_end = whole.end();
        if occurrence != 0 {
            break;
        }
    }
    append(&mut target, budget, &source[previous_end..])?;
    Ok(target.finish())
}
