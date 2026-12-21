//! R183: REDUCE and SCAN carry a value through the data, calling a
//! function value with it and each value in turn, row by row.

use super::lambda_common::{Walked, function, one, wrong_count};
use crate::error::EngineError;
use crate::eval::Call;
use crate::eval::{Drive, Next, Tell};
use crate::eval_local::Function;
use crate::kinds::ErrorKind;
use crate::shared::Shared;
use crate::value::Value;

/// REDUCE([initial], data, function): the value carried to the end. It may
/// be anything, a List built up with VSTACK too.
pub(crate) fn reduce(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    carry(call, false)
}

/// SCAN([initial], data, function): the value carried after each step, in
/// the data's kind and size; each step keeps one value.
pub(crate) fn scan(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    carry(call, true)
}

fn carry(call: &mut Call<'_, '_>, every_step: bool) -> Result<Value, EngineError> {
    // Without an initial value the first call is given it left out: Empty,
    // and ISOMITTED says TRUE.
    let omitted = call.is_omitted(0);
    let carried = if omitted { Value::Empty } else { call.value(0)? };
    if call.is_omitted(1) {
        return Ok(call.fail(ErrorKind::Value, "missing_input").argument(2).into());
    }
    let value = call.value(1)?;
    let data = match Walked::of(call, value, 1) {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let function = match function(call, 2)? {
        Ok(function) => function,
        Err(error) => return Ok(error),
    };
    if !call.accepts(&function, 2) {
        return Ok(wrong_count(call, 2, 2));
    }
    let tell = call.teller();
    let count = data.rows() * data.columns();
    call.drive(Box::new(Carry {
        function,
        data,
        count,
        next: 0,
        carried,
        first: omitted,
        every_step,
        steps: Vec::new(),
        tell,
    }))
}

/// REDUCE's and SCAN's calls, made by the machine one at a time.
struct Carry {
    function: Shared<Function>,
    data: Walked,
    count: usize,
    next: usize,
    carried: Value,
    /// The first call is given the carried value left out.
    first: bool,
    every_step: bool,
    steps: Vec<Value>,
    tell: Tell,
}

impl Drive for Carry {
    fn step(&mut self, answer: Option<Value>) -> Result<Next, EngineError> {
        if let Some(answer) = answer {
            self.carried = answer;
            if self.every_step {
                self.steps.push(one(&self.tell, self.carried.clone()));
            }
        }
        if self.next == self.count {
            if self.every_step {
                return Ok(Next::Done(self.data.shaped(std::mem::take(&mut self.steps))?));
            }
            // R182: a function carried to the end reads `#CALC!` at the formula.
            return Ok(Next::Done(std::mem::take(&mut self.carried)));
        }
        let columns = self.data.columns();
        let value = self.data.get(self.next / columns, self.next % columns);
        let given = vec![(std::mem::take(&mut self.carried), self.first), (value, false)];
        self.first = false;
        self.next += 1;
        Ok(Next::Call(self.function.clone(), given))
    }
}
