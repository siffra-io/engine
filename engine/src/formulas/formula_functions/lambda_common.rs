//! R183: what MAP, REDUCE, SCAN, BYROW, BYCOL and MAKEARRAY share: their
//! data read as positions, the function they call, and the one value each
//! call may give.

use crate::array::Array;
use crate::error::EngineError;
use crate::eval::{Call, Drive, Next, Tell};
use crate::eval_local::{Function, Given, reasons};
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::shared::Shared;
use crate::value::{Reason, Value};

/// Data read position by position (S2, F3): a List is one column, an Array
/// its rows and columns, any other plain value one position.
#[derive(Clone)]
pub(super) enum Walked {
    One(Value),
    List(Shared<List>),
    Array(Shared<Array>),
}

impl Walked {
    /// The data, or the value the function gives instead: an error passes
    /// through (R89); a whole Object, Table or Grid isn't iterable (F3).
    pub(super) fn of(call: &Call<'_, '_>, value: Value, argument: usize) -> Result<Walked, Value> {
        match value {
            Value::List(list) => Ok(Walked::List(list)),
            Value::Array(array) => Ok(Walked::Array(array)),
            error @ Value::Error(_) => Err(error),
            Value::Object(_) | Value::Table(_) | Value::Grid(_) | Value::Function(_) => Err(call
                .fail(ErrorKind::Value, "expected_list_or_array")
                .argument(argument as u32 + 1)
                .received(&value)
                .into()),
            plain => Ok(Walked::One(plain)),
        }
    }

    pub(super) fn rows(&self) -> usize {
        match self {
            Walked::One(_) => 1,
            Walked::List(list) => list.len(),
            Walked::Array(array) => array.rows(),
        }
    }

    pub(super) fn columns(&self) -> usize {
        match self {
            Walked::One(_) | Walked::List(_) => 1,
            Walked::Array(array) => array.columns(),
        }
    }

    /// The value at a position; a gap is Empty.
    pub(super) fn get(&self, row: usize, column: usize) -> Value {
        let slot = match self {
            Walked::One(value) => return value.clone(),
            Walked::List(list) => list.get(row),
            Walked::Array(array) => array.get(row, column),
        };
        slot.and_then(|slot| slot.value()).cloned().unwrap_or_default()
    }

    /// The same kind and size, filled with `values` row by row (F1).
    pub(super) fn shaped(&self, values: Vec<Value>) -> Result<Value, crate::error::EngineError> {
        Ok(match self {
            Walked::One(_) => values.into_iter().next().unwrap_or_default(),
            Walked::List(_) => list_of(values)?,
            Walked::Array(array) => {
                let mut out = Array::new(array.rows(), array.columns())?;
                let columns = array.columns();
                for (at, value) in values.into_iter().enumerate() {
                    if !value.is_empty() {
                        out.set(at / columns, at % columns, crate::slot::Slot::new(value))?;
                    }
                }
                Value::from(out)
            }
        })
    }
}

pub(super) fn list_of(values: Vec<Value>) -> Result<Value, crate::error::EngineError> {
    let mut list = List::new();
    for value in values {
        list.push(crate::slot::Slot::new(value))?;
    }
    Ok(Value::from(list))
}

/// The function argument, or `#VALUE!` saying what came instead, an error
/// too: a value where a function goes is a mistake of its own, as Excel
/// says.
pub(super) fn function(
    call: &mut Call<'_, '_>,
    index: usize,
) -> Result<Result<Shared<Function>, Value>, crate::error::EngineError> {
    Ok(match call.function(index)? {
        Ok(function) => Ok(function),
        Err(got) => {
            let mut reason = Reason::new(reasons::NOT_A_FUNCTION).received(&got);
            if let Value::Literal(_) = got {
                reason = reason.with(got);
            }
            reason.function = Some(Shared::from(call.name()));
            reason.argument = index as u32 + 1;
            Err(Value::error_because(ErrorKind::Value, call.eval.ctx.at, reason))
        }
    })
}

/// `#VALUE!` for a function that can't take `count` values.
pub(super) fn wrong_count(call: &Call<'_, '_>, index: usize, count: usize) -> Value {
    call.fail(ErrorKind::Value, reasons::WRONG_ARGUMENT_COUNT)
        .argument(index as u32 + 1)
        .with(Value::number(count as f64))
        .into()
}

/// R183: one call's answer kept at its position: one value. A function
/// left uncalled reads `#CALC!` (R182), and so does a container: results
/// stay one level deep (F1, F2).
pub(super) fn one(tell: &Tell, value: Value) -> Value {
    match value {
        Value::Function(_) => tell.fail(ErrorKind::Calc, reasons::UNCALLED_FUNCTION).into(),
        Value::List(_) | Value::Array(_) | Value::Object(_) | Value::Table(_) | Value::Grid(_) => tell
            .fail(ErrorKind::Calc, "one_value_per_position")
            .received(&value)
            .into(),
        plain => plain,
    }
}

/// R183: one call of the function per position, made by the machine one at
/// a time (`Call::drive`): `make` gives the values for call `n` (none
/// left out), and
/// `finish` the answer from every call's one value.
pub(super) struct Each<M, F> {
    pub(super) function: Shared<Function>,
    pub(super) count: usize,
    pub(super) make: M,
    pub(super) finish: F,
    pub(super) tell: Tell,
    pub(super) answers: Vec<Value>,
}

impl<M, F> Drive for Each<M, F>
where
    M: FnMut(usize) -> Result<Given, EngineError>,
    F: FnMut(Vec<Value>) -> Result<Value, EngineError>,
{
    fn step(&mut self, answer: Option<Value>) -> Result<Next, EngineError> {
        if let Some(answer) = answer {
            self.answers.push(one(&self.tell, answer));
        }
        let next = self.answers.len();
        if next == self.count {
            return Ok(Next::Done((self.finish)(std::mem::take(&mut self.answers))?));
        }
        Ok(Next::Call(self.function.clone(), (self.make)(next)?))
    }
}

/// Hands the machine `count` calls of `function` (`Each`).
pub(super) fn each<M, F>(
    call: &mut Call<'_, '_>,
    function: Shared<Function>,
    count: usize,
    make: M,
    finish: F,
) -> Result<Value, EngineError>
where
    M: FnMut(usize) -> Result<Given, EngineError> + 'static,
    F: FnMut(Vec<Value>) -> Result<Value, EngineError> + 'static,
{
    let tell = call.teller();
    call.drive(Box::new(Each {
        function,
        count,
        make,
        finish,
        tell,
        answers: Vec::with_capacity(count),
    }))
}
