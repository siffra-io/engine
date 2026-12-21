//! R210: select source items first, then call the existing statistic on them.
use super::lambda_common::list_of;
use super::numeric::number;
use super::total_data::TotalData;
use crate::eval::{Drive, Evaluator, Next};
use crate::eval_local::{Function, Given};
use crate::shared::Shared;
use crate::{Call, EngineError, ErrorKind, Value};

const FUNCTIONS: [&str; 19] = [
    "AVERAGE",
    "COUNT",
    "COUNTA",
    "MAX",
    "MIN",
    "PRODUCT",
    "STDEV.S",
    "STDEV.P",
    "SUM",
    "VAR.S",
    "VAR.P",
    "MEDIAN",
    "MODE.SNGL",
    "LARGE",
    "SMALL",
    "PERCENTILE.INC",
    "QUARTILE.INC",
    "PERCENTILE.EXC",
    "QUARTILE.EXC",
];

fn mode(call: &mut Call<'_, '_>, index: usize) -> Result<Result<f64, Value>, EngineError> {
    let value = call.value(index)?;
    Ok(number(call, &value, index).map(f64::trunc))
}

pub(crate) fn totals(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let aggregate = call.name() == "AGGREGATE";
    let mut code = match mode(call, 0)? {
        Ok(code) => code,
        Err(error) => return Ok(error),
    };
    if !aggregate && (101.0..=111.0).contains(&code) {
        code -= 100.0;
    }
    if code < 1.0 || code > if aggregate { 19.0 } else { 11.0 } {
        return Ok(call.fail(ErrorKind::Value, "invalid_total_function").argument(1).into());
    }
    let option = if aggregate {
        match mode(call, 1)? {
            Ok(option) if (0.0..=7.0).contains(&option) => option as u8,
            Ok(_) => {
                return Ok(call
                    .fail(ErrorKind::Value, "invalid_aggregate_option")
                    .argument(2)
                    .into());
            }
            Err(error) => return Ok(error),
        }
    } else {
        0
    };
    let first = if aggregate { 2 } else { 1 };
    let ranked = aggregate && code >= 14.0;
    if ranked && call.len() != 4 {
        return Ok(call.fail(ErrorKind::Value, "missing_or_extra_statistic_control").into());
    }
    let mut data = TotalData::new(option < 4, matches!(option, 2 | 3 | 6 | 7));
    for index in first..if ranked { first + 1 } else { call.len() } {
        if let Some(error) = data.argument(call, index)? {
            return Ok(error);
        }
    }
    let mut given = vec![(list_of(data.values)?, false)];
    if ranked {
        let value = call.value(3)?;
        // The existing statistic checks data before its scalar control, so
        // a later bad k cannot replace an earlier data error.
        given.push((value, false));
    }
    let id = call
        .eval
        .functions
        .id(FUNCTIONS[code as usize - 1])
        .ok_or(EngineError::InvalidFormula)?;
    let Value::Function(function) = Evaluator::builtin_value(id) else {
        unreachable!()
    };
    call.drive(Box::new(Statistic {
        function,
        given: Some(given),
    }))
}

struct Statistic {
    function: Shared<Function>,
    given: Option<Given>,
}
impl Drive for Statistic {
    fn step(&mut self, answer: Option<Value>) -> Result<Next, EngineError> {
        if let Some(answer) = answer {
            return Ok(Next::Done(answer));
        }
        Ok(Next::Call(
            self.function.clone(),
            self.given.take().ok_or(EngineError::InvalidFormula)?,
        ))
    }
}
