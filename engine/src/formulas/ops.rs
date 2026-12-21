//! R136, R86, R87, R73: operators and the values they take. Calculation is
//! strictly typed (R136, replacing R86's coercion of text and booleans):
//!
//! - Empty is 0 in arithmetic and "" in text (R86);
//! - text and TRUE/FALSE never turn into numbers: arithmetic on them is
//!   `#VALUE!`; `&` still writes a number or a boolean as text;
//! - comparing different kinds: `=` is FALSE, `<>` is TRUE, and `<`, `>`, `<=`
//!   and `>=` are `#VALUE!`; Empty takes the other side's zero, and text
//!   compares without case (R87);
//! - a condition takes only TRUE/FALSE, with Empty as FALSE (`condition`);
//! - errors pass through every operator, the leftmost first;
//! - dates, times, datetimes and durations follow the date maths table;
//! - Lists and Arrays work item by item.
//!
//! Sorting (R73) and validation checks (R66) still order different kinds
//! through `order`: only the comparison operators changed.

use std::cmp::Ordering;

use crate::address::Address;
use crate::error::{EngineError, Question, unspecified};
use crate::formula::Infix;
use crate::formula_printer::number_text;
use crate::kinds::ErrorKind;
use crate::sort::{SortKey, compare};
use crate::value::{Literal, Value};

/// A value as a number for arithmetic, or the error it gives. Only a number
/// is one, and Empty counts as 0 (R86); text and TRUE/FALSE are `#VALUE!`
/// (R136). A date, time, datetime or duration is `#VALUE!` here too: the date
/// maths table is the only way they take part in arithmetic.
pub(crate) fn number(value: &Value, at: &Address) -> Result<Result<f64, Value>, EngineError> {
    Ok(match value {
        Value::Empty => Ok(0.0),
        Value::Error(_) => Err(value.clone()),
        Value::Literal(Literal::Number(n)) => Ok(*n),
        // R181: a function value is no number.
        Value::Literal(_) | Value::Function(_) => Err(Value::error_at(ErrorKind::Value, at)),
        _ => return unspecified(Question::Containers),
    })
}

/// A value as text for `&`, or the error it gives. Numbers are written the
/// shortest way that reads back the same (R55). A date, time, datetime or
/// duration is `#VALUE!` with the reason `use_text` (R237): the engine
/// doesn't format (R2), and TEXT is the one way to turn one into text.
pub(crate) fn text(value: &Value, at: &Address) -> Result<Result<String, Value>, EngineError> {
    Ok(match value {
        Value::Empty => Ok(String::new()),
        Value::Error(_) => Err(value.clone()),
        Value::Literal(Literal::Text(text)) => Ok(text.to_string()),
        Value::Literal(Literal::Number(n)) => Ok(number_text(*n)),
        Value::Literal(Literal::Boolean(b)) => Ok(if *b { "TRUE" } else { "FALSE" }.to_string()),
        Value::Literal(_) => Err(Value::error_because(
            ErrorKind::Value,
            at,
            crate::value::Reason::new(crate::value::reasons::USE_TEXT),
        )),
        // R181: a function value has no text.
        Value::Function(_) => Err(Value::error(ErrorKind::Value)),
        _ => return unspecified(Question::Containers),
    })
}

/// R136: a value read as a condition, for the functions that take one (IF,
/// AND, OR, NOT; R59). TRUE and FALSE are themselves and Empty is
/// FALSE; an error passes through, and anything else is `#VALUE!`.
pub(crate) fn condition(value: &Value, at: &Address) -> Result<Result<bool, Value>, EngineError> {
    Ok(match value {
        Value::Empty => Ok(false),
        Value::Literal(Literal::Boolean(b)) => Ok(*b),
        Value::Error(_) => Err(value.clone()),
        Value::Literal(_) | Value::Function(_) => Err(Value::error_at(ErrorKind::Value, at)),
        _ => return unspecified(Question::Containers),
    })
}

/// A finished number: infinities and NaN are `#NUM!`, and -0 is 0.
fn finish(n: f64, at: &Address) -> Value {
    if !n.is_finite() {
        Value::error_at(ErrorKind::Num, at)
    } else if n == 0.0 {
        Value::number(0.0)
    } else {
        Value::number(n)
    }
}

/// A finished number of another kind: `#NUM!` when it isn't finite.
fn finish_as(n: f64, at: &Address, kind: fn(f64) -> Literal) -> Value {
    match finish(n, at) {
        Value::Literal(Literal::Number(n)) => Value::Literal(kind(n)),
        error => error,
    }
}

fn temporal(value: &Value) -> bool {
    matches!(
        value,
        Value::Literal(Literal::Date(_) | Literal::Time(_) | Literal::DateTime(_) | Literal::Duration(_))
    )
}

/// A List or an Array takes part in an operator item by item.
fn spreads(value: &Value) -> bool {
    matches!(value, Value::List(_) | Value::Array(_))
}

/// Unary minus. A List or an Array is negated item by item.
pub(crate) fn negate(value: Value, at: &Address) -> Result<Value, EngineError> {
    if spreads(&value) {
        return each_item(&value, &mut |item| negate(item, at));
    }
    Ok(match number(&value, at)? {
        Ok(n) => finish(-n, at),
        Err(error) => error,
    })
}

/// The postfix `%`, item by item on a List or an Array.
pub(crate) fn percent(value: Value, at: &Address) -> Result<Value, EngineError> {
    if spreads(&value) {
        return each_item(&value, &mut |item| percent(item, at));
    }
    Ok(match number(&value, at)? {
        Ok(n) => finish(n / 100.0, at),
        Err(error) => error,
    })
}

/// One binary operator. `a` is not an error: the chain stops at the first one.
/// A List or an Array on either side works item by item, as in Excel.
pub(crate) fn binary(op: Infix, a: Value, b: Value, at: &Address) -> Result<Value, EngineError> {
    if spreads(&a) || spreads(&b) {
        return item_by_item(op, &a, &b, at);
    }
    match op {
        Infix::Join => {
            let a = match text(&a, at)? {
                Ok(a) => a,
                Err(error) => return Ok(error),
            };
            Ok(match text(&b, at)? {
                Ok(b) => Value::text(&(a + &b)),
                Err(error) => error,
            })
        }
        Infix::Equal | Infix::NotEqual | Infix::Less | Infix::Greater | Infix::LessOrEqual | Infix::GreaterOrEqual => {
            comparison(op, &a, &b, at)
        }
        _ => arithmetic(op, a, b, at),
    }
}

/// A comparison operator (R136). Errors pass through, the leftmost first.
/// Two values of different kinds are never equal, and have no order: `=` is
/// FALSE, `<>` is TRUE, and the rest are `#VALUE!`. Empty takes the other
/// side's zero, so it is always the same kind (R86).
fn comparison(op: Infix, a: &Value, b: &Value, at: &Address) -> Result<Value, EngineError> {
    for side in [a, b] {
        if let Value::Error(_) = side {
            return Ok(side.clone());
        }
        // R181: a function value compares with nothing.
        if let Value::Function(_) = side {
            return Ok(Value::error_at(ErrorKind::Value, at));
        }
        if !matches!(side, Value::Empty | Value::Literal(_)) {
            return unspecified(Question::Containers);
        }
    }
    if let (Value::Literal(x), Value::Literal(y)) = (a, b)
        && x.kind() != y.kind()
    {
        return Ok(match op {
            Infix::Equal => Value::boolean(false),
            Infix::NotEqual => Value::boolean(true),
            _ => Value::error_at(ErrorKind::Value, at),
        });
    }
    let ordered = match (plain(a), plain(b)) {
        (Some(x), Some(y)) => Ok(compare_numbers(x, y)),
        _ => order(a, b)?,
    };
    Ok(match ordered {
        Err(error) => error,
        Ok(ordering) => Value::boolean(match op {
            Infix::Equal => ordering == Ordering::Equal,
            Infix::NotEqual => ordering != Ordering::Equal,
            Infix::Less => ordering == Ordering::Less,
            Infix::Greater => ordering == Ordering::Greater,
            Infix::LessOrEqual => ordering != Ordering::Greater,
            _ => ordering != Ordering::Less,
        }),
    })
}

/// A comparison's side as a number: a Number, or Empty as 0 (R86).
fn plain(value: &Value) -> Option<f64> {
    match value {
        Value::Literal(Literal::Number(n)) => Some(*n),
        Value::Empty => Some(0.0),
        _ => None,
    }
}

/// R234: the comparison operators see a number's first 15 significant
/// digits, as Excel does, so `0.1+0.2=0.3`. Numbers further apart than one
/// part in 10^14 can't round to the same 15 digits and compare as they are.
pub(crate) fn compare_numbers(a: f64, b: f64) -> Ordering {
    let direct = a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    if a == b || (a - b).abs() > 1e-14 * a.abs().max(b.abs()) {
        return direct;
    }
    let digits = |n: f64| format!("{n:.14e}").parse::<f64>().unwrap_or(n);
    digits(a).partial_cmp(&digits(b)).unwrap_or(direct)
}

fn arithmetic(op: Infix, a: Value, b: Value, at: &Address) -> Result<Value, EngineError> {
    if temporal(&a) || temporal(&b) {
        return dates(op, &a, &b, at);
    }
    let x = match number(&a, at)? {
        Ok(x) => x,
        Err(error) => return Ok(error),
    };
    let y = match number(&b, at)? {
        Ok(y) => y,
        Err(error) => return Ok(error),
    };
    Ok(match op {
        Infix::Add => finish(x + y, at),
        Infix::Subtract => finish(x - y, at),
        Infix::Times => finish(x * y, at),
        Infix::Divide if y == 0.0 => Value::error_at(ErrorKind::Div0, at),
        Infix::Divide => finish(x / y, at),
        // Excel: 0^0 is #NUM!.
        Infix::Power if x == 0.0 && y == 0.0 => Value::error_at(ErrorKind::Num, at),
        Infix::Power if x == 0.0 && y < 0.0 => Value::error_at(ErrorKind::Div0, at),
        _ => finish(x.powf(y), at),
    })
}

/// Milliseconds in a day: a time wraps at midnight (R88).
const DAY: f64 = 86_400_000.0;

/// The date maths table, with at least one side a
/// date, time, datetime or duration (R88):
///
/// - date ± days = date; date − date = days (a number);
/// - datetime ± duration = datetime; datetime − datetime = duration;
/// - time ± duration = time, wrapping at midnight;
/// - duration ± duration, and duration × or ÷ a number = duration;
/// - duration ÷ duration = a number;
/// - anything else is `#VALUE!`.
///
/// `+` and `×` work either way round. Days are whole: a date is a whole
/// number of days (R88), so a fraction of a day is "anything else".
fn dates(op: Infix, a: &Value, b: &Value, at: &Address) -> Result<Value, EngineError> {
    use Literal::{Date, DateTime, Duration, Time};
    let wrong = || Ok(Value::error_at(ErrorKind::Value, at));
    // The side that isn't temporal, as a number; its error passes through.
    let plain = |value: &Value| -> Result<Result<f64, Value>, EngineError> {
        if temporal(value) {
            return Ok(Err(Value::error_at(ErrorKind::Value, at)));
        }
        number(value, at)
    };
    let lit = |value: &Value| match value {
        Value::Literal(literal) if temporal(value) => Some(literal.clone()),
        _ => None,
    };
    let (x, y) = (lit(a), lit(b));
    let days = |day: f64, other: &Value, sign: f64| -> Result<Value, EngineError> {
        Ok(match plain(other)? {
            Ok(n) if n.fract() == 0.0 => finish_as(day + sign * n, at, Date),
            Ok(_) => Value::error_at(ErrorKind::Value, at),
            Err(error) => error,
        })
    };
    let scaled = |ms: f64, other: &Value, divide: bool| -> Result<Value, EngineError> {
        Ok(match plain(other)? {
            Ok(n) if divide && n == 0.0 => Value::error_at(ErrorKind::Div0, at),
            Ok(n) if divide => finish_as(ms / n, at, Duration),
            Ok(n) => finish_as(ms * n, at, Duration),
            Err(error) => error,
        })
    };
    let wrap = |ms: f64| ms.rem_euclid(DAY);
    match (op, x, y) {
        (Infix::Add, Some(Date(day)), None) => days(day, b, 1.0),
        (Infix::Add, None, Some(Date(day))) => days(day, a, 1.0),
        (Infix::Subtract, Some(Date(day)), None) => days(day, b, -1.0),
        (Infix::Subtract, Some(Date(p)), Some(Date(q))) => Ok(finish(p - q, at)),
        (Infix::Add, Some(DateTime(t)), Some(Duration(d))) | (Infix::Add, Some(Duration(d)), Some(DateTime(t))) => {
            Ok(finish_as(t + d, at, DateTime))
        }
        (Infix::Subtract, Some(DateTime(t)), Some(Duration(d))) => Ok(finish_as(t - d, at, DateTime)),
        (Infix::Subtract, Some(DateTime(t)), Some(DateTime(u))) => Ok(finish_as(t - u, at, Duration)),
        (Infix::Add, Some(Time(t)), Some(Duration(d))) | (Infix::Add, Some(Duration(d)), Some(Time(t))) => {
            Ok(finish_as(wrap(t + d), at, Time))
        }
        (Infix::Subtract, Some(Time(t)), Some(Duration(d))) => Ok(finish_as(wrap(t - d), at, Time)),
        // R233: a time plus a time, such as TIME(1,0,0), is a time.
        (Infix::Add, Some(Time(t)), Some(Time(u))) => Ok(finish_as(wrap(t + u), at, Time)),
        (Infix::Add, Some(Duration(p)), Some(Duration(q))) => Ok(finish_as(p + q, at, Duration)),
        (Infix::Subtract, Some(Duration(p)), Some(Duration(q))) => Ok(finish_as(p - q, at, Duration)),
        (Infix::Times, Some(Duration(d)), None) => scaled(d, b, false),
        (Infix::Times, None, Some(Duration(d))) => scaled(d, a, false),
        (Infix::Divide, Some(Duration(d)), None) => scaled(d, b, true),
        (Infix::Divide, Some(Duration(_)), Some(Duration(0.0))) => Ok(Value::error_at(ErrorKind::Div0, at)),
        (Infix::Divide, Some(Duration(p)), Some(Duration(q))) => Ok(finish(p / q, at)),
        _ => {
            // An error on the side that isn't temporal still passes through.
            for side in [a, b] {
                if let Value::Error(_) = side {
                    return Ok(side.clone());
                }
            }
            wrong()
        }
    }
}

/// A List's items, or an Array's elements by row and column, for item by
/// item operators: its size and a way to read one item, Empty where
/// nothing is stored. A value that is neither counts as one item everywhere.
pub(crate) fn items(value: &Value) -> (usize, usize) {
    match value {
        Value::List(list) => (list.len(), 1),
        Value::Array(array) => (array.rows(), array.columns()),
        _ => (1, 1),
    }
}

pub(crate) fn item(value: &Value, row: usize, column: usize) -> Value {
    let slot = match value {
        Value::List(list) => list.get(row),
        Value::Array(array) => array.get(row, column),
        other => return other.clone(),
    };
    slot.and_then(crate::slot::Slot::value).cloned().unwrap_or(Value::Empty)
}

/// An operator on Lists and Arrays works item by item, as in Excel.
/// A side of one row or one column is repeated across
/// the other; past the end of a shorter side an item is `#N/A`. Two Lists, or
/// a List and a single value, give a List; anything with an Array gives an
/// Array. A List counts as one column.
fn item_by_item(op: Infix, a: &Value, b: &Value, at: &Address) -> Result<Value, EngineError> {
    let ((ar, ac), (br, bc)) = (items(a), items(b));
    let size = |p: usize, q: usize| {
        if p == 1 {
            q
        } else if q == 1 {
            p
        } else {
            p.max(q)
        }
    };
    let (rows, columns) = (size(ar, br), size(ac, bc));
    let pick = |value: &Value, (r, c): (usize, usize), row: usize, column: usize| -> Option<Value> {
        let row = if r == 1 { 0 } else { row };
        let column = if c == 1 { 0 } else { column };
        (row < r && column < c).then(|| item(value, row, column))
    };
    let list = !matches!(a, Value::Array(_)) && !matches!(b, Value::Array(_));
    let mut results = Vec::with_capacity(rows.saturating_mul(columns).min(crate::limits::ARRAY_ELEMENTS));
    for row in 0..rows {
        for column in 0..columns {
            let value = match (pick(a, (ar, ac), row, column), pick(b, (br, bc), row, column)) {
                (Some(x @ Value::Error(_)), _) => x,
                (Some(x), Some(y)) => binary(op, x, y, at)?,
                _ => Value::error_at(ErrorKind::NotAvailable, at),
            };
            results.push(value);
        }
    }
    gather(results, rows, columns, list)
}

/// Every item of a List or an Array through `change`, in the same shape.
fn each_item(value: &Value, change: &mut dyn FnMut(Value) -> Result<Value, EngineError>) -> Result<Value, EngineError> {
    let (rows, columns) = items(value);
    let mut results = Vec::with_capacity(rows.saturating_mul(columns));
    for row in 0..rows {
        for column in 0..columns {
            let item = item(value, row, column);
            results.push(match item {
                Value::Error(_) => item,
                other => change(other)?,
            });
        }
    }
    gather(results, rows, columns, matches!(value, Value::List(_)))
}

pub(crate) fn gather(results: Vec<Value>, rows: usize, columns: usize, list: bool) -> Result<Value, EngineError> {
    use crate::slot::Slot;
    if list {
        return Ok(Value::from(crate::list::List::from_slots(
            results.into_iter().map(Slot::new),
        )?));
    }
    let mut array = crate::array::Array::new(rows, columns)?;
    for (index, value) in results.into_iter().enumerate() {
        if let Some(row) = index.checked_div(columns) {
            array.set(row, index % columns, Slot::new(value))?;
        }
    }
    Ok(Value::from(array))
}

/// How two values compare in the R73 sort order (R86, R87), or the error that
/// passes through. Empty takes the other side's zero: 0, "" or FALSE. Sorting
/// and validation checks use it; the comparison operators first set different
/// kinds apart (R136).
pub(crate) fn order(a: &Value, b: &Value) -> Result<Result<Ordering, Value>, EngineError> {
    for side in [a, b] {
        if let Value::Error(_) = side {
            return Ok(Err(side.clone()));
        }
        if let Value::Function(_) = side {
            return Ok(Err(Value::error(ErrorKind::Value)));
        }
        if !matches!(side, Value::Empty | Value::Literal(_)) {
            return unspecified(Question::Containers);
        }
    }
    let zero = |other: &Value| -> Result<Value, EngineError> {
        Ok(match other {
            Value::Empty | Value::Literal(Literal::Number(_)) => Value::number(0.0),
            Value::Literal(Literal::Text(_)) => Value::text(""),
            Value::Literal(Literal::Boolean(_)) => Value::boolean(false),
            // 0 of that kind.
            Value::Literal(Literal::Date(_)) => Value::Literal(Literal::Date(0.0)),
            Value::Literal(Literal::Time(_)) => Value::Literal(Literal::Time(0.0)),
            Value::Literal(Literal::DateTime(_)) => Value::Literal(Literal::DateTime(0.0)),
            Value::Literal(Literal::Duration(_)) => Value::Literal(Literal::Duration(0.0)),
            _ => return unspecified(Question::Containers),
        })
    };
    let a = if a.is_empty() { zero(b)? } else { a.clone() };
    let b = if b.is_empty() { zero(&a)? } else { b.clone() };
    Ok(Ok(compare(&SortKey::of(&a), &SortKey::of(&b), false)))
}
