//! R167: scalar typed criteria and explicit comparison/pattern syntax.

use crate::case::fold;
use crate::eval::Call;
use crate::formula::Infix;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};
use std::cmp::Ordering;

pub(super) struct Criterion {
    operation: Infix,
    operand: Value,
    /// The operand's text without case, worked out once.
    folded: Option<String>,
    pattern: Option<Vec<WildcardPart>>,
}

pub(crate) enum WildcardPart {
    Literal(u16),
    One,
    Many,
}

impl Criterion {
    pub(super) fn read(call: &Call<'_, '_>, value: Value, argument: usize) -> Result<Self, Value> {
        let (operation, operand) = match value {
            Value::Error(_) => return Err(value),
            Value::Empty | Value::Literal(_) => match &value {
                Value::Literal(Literal::Text(text)) => {
                    let explicit = [
                        ("<>", Infix::NotEqual),
                        ("<=", Infix::LessOrEqual),
                        (">=", Infix::GreaterOrEqual),
                        ("=", Infix::Equal),
                        ("<", Infix::Less),
                        (">", Infix::Greater),
                    ]
                    .into_iter()
                    .find_map(|(prefix, op)| text.strip_prefix(prefix).map(|rest| (op, rest)));
                    match explicit {
                        Some((op, rest)) => (
                            op,
                            rest.trim()
                                .parse::<f64>()
                                .ok()
                                .filter(|n| n.is_finite())
                                .map(Value::number)
                                .unwrap_or_else(|| Value::text(rest)),
                        ),
                        None => (Infix::Equal, value),
                    }
                }
                _ => (Infix::Equal, value),
            },
            _ => return Err(unsupported(call, &value, argument, "expected_scalar_criterion")),
        };
        let pattern = match &operand {
            Value::Literal(Literal::Text(text))
                if matches!(operation, Infix::Equal | Infix::NotEqual) && text.contains(['*', '?', '~']) =>
            {
                Some(compile_pattern(text))
            }
            _ => None,
        };
        let folded = match &operand {
            Value::Literal(Literal::Text(text)) => Some(fold(text)),
            _ => None,
        };
        Ok(Self {
            operation,
            operand,
            folded,
            pattern,
        })
    }

    /// The literal a value must equal to match, when that is the whole
    /// test: `=` with no pattern. Empty never equals it.
    pub(super) fn exact(&self) -> Option<&Literal> {
        match (&self.operation, &self.operand, &self.pattern) {
            (Infix::Equal, Value::Literal(literal), None) => Some(literal),
            _ => None,
        }
    }

    pub(super) fn matches(&self, call: &Call<'_, '_>, value: &Value, argument: usize) -> Result<bool, Value> {
        if let Value::Error(_) = value {
            return Err(value.clone());
        }
        if !matches!(value, Value::Empty | Value::Literal(_)) {
            return Err(unsupported(call, value, argument, "unsupported_nested_value"));
        }
        if let (Some(pattern), Value::Literal(Literal::Text(text))) = (&self.pattern, value) {
            let matched = wildcard(pattern, &fold(text).encode_utf16().collect::<Vec<_>>());
            return Ok(if self.operation == Infix::NotEqual {
                !matched
            } else {
                matched
            });
        }
        let ordering = match (value, &self.operand) {
            (Value::Empty, Value::Empty) => Some(Ordering::Equal),
            (Value::Literal(a), Value::Literal(b)) if a.kind() == b.kind() => match (a, b) {
                (Literal::Number(a), Literal::Number(b))
                | (Literal::Date(a), Literal::Date(b))
                | (Literal::Time(a), Literal::Time(b))
                | (Literal::DateTime(a), Literal::DateTime(b))
                | (Literal::Duration(a), Literal::Duration(b)) => a.partial_cmp(b),
                (Literal::Boolean(a), Literal::Boolean(b)) => Some(a.cmp(b)),
                (Literal::Text(a), Literal::Text(b)) => Some(match &self.folded {
                    Some(b) => fold(a).cmp(b),
                    None => fold(a).cmp(&fold(b)),
                }),
                _ => None,
            },
            _ => None,
        };
        Ok(match self.operation {
            Infix::Equal => ordering == Some(Ordering::Equal),
            Infix::NotEqual => ordering != Some(Ordering::Equal),
            Infix::Less => ordering == Some(Ordering::Less),
            Infix::Greater => ordering == Some(Ordering::Greater),
            Infix::LessOrEqual => matches!(ordering, Some(Ordering::Less | Ordering::Equal)),
            _ => matches!(ordering, Some(Ordering::Greater | Ordering::Equal)),
        })
    }
}

pub(super) fn unsupported(call: &Call<'_, '_>, value: &Value, argument: usize, code: &str) -> Value {
    call.fail(ErrorKind::Value, code)
        .argument((argument + 1) as u32)
        .received(value)
        .into()
}

pub(crate) fn compile_pattern(text: &str) -> Vec<WildcardPart> {
    let folded = fold(text);
    let mut units = folded.encode_utf16().peekable();
    let mut parts = Vec::new();
    while let Some(unit) = units.next() {
        parts.push(match unit {
            42 => WildcardPart::Many,
            63 => WildcardPart::One,
            126 if units.peek().is_some_and(|next| [42, 63, 126].contains(next)) => {
                WildcardPart::Literal(units.next().unwrap())
            }
            other => WildcardPart::Literal(other),
        });
    }
    parts
}

// Greedy star matching uses bounded storage and no recursive backtracking.
pub(crate) fn wildcard(pattern: &[WildcardPart], text: &[u16]) -> bool {
    let (mut p, mut t, mut star, mut retry) = (0, 0, None, 0);
    while t < text.len() {
        match pattern.get(p) {
            Some(WildcardPart::One) => {
                p += 1;
                t += 1;
            }
            Some(WildcardPart::Literal(unit)) if *unit == text[t] => {
                p += 1;
                t += 1;
            }
            Some(WildcardPart::Many) => {
                star = Some(p);
                p += 1;
                retry = t;
            }
            _ => match star {
                Some(at) => {
                    retry += 1;
                    t = retry;
                    p = at + 1;
                }
                None => return false,
            },
        }
    }
    while matches!(pattern.get(p), Some(WildcardPart::Many)) {
        p += 1;
    }
    p == pattern.len()
}
