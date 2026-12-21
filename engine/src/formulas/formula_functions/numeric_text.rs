//! R208: explicit decimal Text grammar; no locale, currency or date guessing.

pub(super) struct NumberSeparators {
    decimal: char,
    group: char,
    strict_groups: bool,
}

impl NumberSeparators {
    pub(super) fn new(decimal: &str, group: &str) -> Option<Self> {
        let (decimal, group) = (decimal.chars().next()?, group.chars().next()?);
        if decimal == group {
            return None;
        }
        Some(Self {
            decimal,
            group,
            strict_groups: false,
        })
    }

    pub(super) fn fixed() -> Self {
        Self {
            decimal: '.',
            group: ',',
            strict_groups: true,
        }
    }

    fn contains(&self, ch: char) -> bool {
        self.decimal == ch || self.group == ch
    }
}

pub(super) fn parse_number(source: &str, separators: &NumberSeparators) -> Option<f64> {
    // Explicit separators take precedence over their usual lexical roles.
    let source = if separators.contains(' ') {
        source
    } else {
        source.trim_matches(' ')
    };
    let (source, percent) = if separators.contains('%') {
        (source, false)
    } else {
        source.strip_suffix('%').map_or((source, false), |s| (s, true))
    };
    let (source, negative) = if !separators.contains('-')
        && let Some(s) = source.strip_prefix('-')
    {
        (s, true)
    } else {
        (
            if separators.contains('+') {
                source
            } else {
                source.strip_prefix('+').unwrap_or(source)
            },
            false,
        )
    };
    let mut digits = String::new();
    let mut integer_digits = 0;
    let mut fraction = false;
    let mut exponent = "";
    let mut group_start = None;
    for (index, ch) in source.char_indices() {
        if ch == separators.decimal {
            if fraction || group_start.is_some_and(|from| integer_digits - from != 3) {
                return None;
            }
            fraction = true;
        } else if ch == separators.group {
            if fraction {
                return None;
            }
            if separators.strict_groups {
                let valid = group_start.map_or((1..=3).contains(&integer_digits), |from| integer_digits - from == 3);
                if !valid {
                    return None;
                }
                group_start = Some(integer_digits);
            }
        } else if ch.is_ascii_digit() {
            digits.push(ch);
            if !fraction {
                integer_digits += 1;
            }
        } else if matches!(ch, 'e' | 'E') && !digits.is_empty() {
            let rest = &source[index + 1..];
            let rest = rest.strip_prefix(['+', '-']).unwrap_or(rest);
            if rest.is_empty() || !rest.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            exponent = &source[index..];
            break;
        } else {
            return None;
        }
    }
    if digits.is_empty() || group_start.is_some_and(|from| integer_digits - from != 3) {
        return None;
    }
    let shift = if percent { 2 } else { 0 };
    // Move the decimal point before parsing, so "1e310%" can produce 1e308.
    // A floating division after parsing would overflow prematurely.
    let mut canonical = String::with_capacity(source.len() + 8);
    if negative {
        canonical.push('-');
    }
    if integer_digits <= shift {
        canonical.push_str("0.");
        canonical.extend(std::iter::repeat_n('0', shift - integer_digits));
        canonical.push_str(&digits);
    } else {
        let point = integer_digits - shift;
        canonical.push_str(&digits[..point]);
        canonical.push('.');
        canonical.push_str(&digits[point..]);
    }
    canonical.push_str(exponent);
    canonical.parse::<f64>().ok().filter(|n| n.is_finite())
}
