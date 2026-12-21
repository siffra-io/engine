//! R215: one typed complex parser, carrying an explicit i/j suffix until printing.
use crate::{Call, ErrorKind, Literal, Value};

#[derive(Clone, Copy, Debug)]
pub(super) struct Complex {
    pub(super) re: f64,
    pub(super) im: f64,
    pub(super) suffix: Option<char>,
}

impl Complex {
    pub(super) fn new(re: f64, im: f64) -> Self {
        Self {
            re: if re == 0.0 { 0.0 } else { re },
            im: if im == 0.0 { 0.0 } else { im },
            suffix: None,
        }
    }

    pub(super) fn read(call: &Call<'_, '_>, value: &Value, argument: usize) -> Result<Self, Value> {
        if matches!(value, Value::Error(_)) {
            return Err(value.clone());
        }
        Self::parse_value(value).map_err(|kind| {
            call.fail(kind, "expected_valid_complex_number")
                .argument(argument as u32 + 1)
                .received(value)
                .into()
        })
    }

    pub(super) fn parse_value(value: &Value) -> Result<Self, ErrorKind> {
        match value {
            Value::Empty => Ok(Self::new(0.0, 0.0)),
            Value::Literal(Literal::Number(n)) if n.is_finite() => Ok(Self::new(*n, 0.0)),
            Value::Literal(Literal::Text(t)) => parse(t).ok_or(ErrorKind::Num),
            _ => Err(ErrorKind::Value),
        }
    }

    pub(super) fn same_suffix(self, other: Self) -> Result<Option<char>, ErrorKind> {
        match (self.suffix, other.suffix) {
            (Some(a), Some(b)) if a != b => Err(ErrorKind::Value),
            (a, b) => Ok(a.or(b)),
        }
    }

    pub(super) fn finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }
    pub(super) fn zero(self) -> bool {
        self.re == 0.0 && self.im == 0.0
    }
}

fn component(text: &str) -> Option<f64> {
    let text = text.trim_matches(' ');
    // Rust's parser also accepts inf/NaN; neither is a complex coefficient.
    if !text.bytes().all(|b| b.is_ascii_digit() || b".+-eE".contains(&b)) {
        return None;
    }
    let number = text.parse::<f64>().ok()?;
    // A nonzero literal that underflows is invalid, as Excel's complex parser.
    let mantissa = text.split(['e', 'E']).next()?;
    (number.is_finite() && (number != 0.0 || !mantissa.bytes().any(|b| b.is_ascii_digit() && b != b'0')))
        .then_some(number)
}

fn coefficient(text: &str) -> Option<f64> {
    match text.trim_matches(' ') {
        "" | "+" => Some(1.0),
        "-" => Some(-1.0),
        _ => component(text),
    }
}

fn parse(text: &str) -> Option<Complex> {
    // Spaces may surround a coefficient/sign, but never split its digits.
    let compact = text.trim_matches(' ');
    let suffix = compact.chars().last().filter(|c| matches!(c, 'i' | 'j'));
    let Some(suffix) = suffix else {
        return Some(Complex::new(component(compact)?, 0.0));
    };
    let body = &compact[..compact.len() - 1];
    // Exponent signs are part of the number, never the real/imaginary separator.
    let split = body
        .bytes()
        .enumerate()
        .skip(1)
        .find_map(|(i, b)| ((b == b'+' || b == b'-') && !b"eE+-".contains(&body.as_bytes()[i - 1])).then_some(i));
    let (re, im) = match split {
        None => (0.0, coefficient(body)?),
        Some(i) => {
            let sign = if body.as_bytes()[i] == b'-' { -1.0 } else { 1.0 };
            (component(&body[..i])?, sign * coefficient(&body[i + 1..])?)
        }
    };
    Some(Complex {
        suffix: Some(suffix),
        ..Complex::new(re, im)
    })
}
