//! R205: a scalar callback or a vector of callbacks.
use super::lambda_common::wrong_count;
use super::lookup::fail;
use crate::eval_local::{Callable, Function};
use crate::shared::Shared;
use crate::{Call, EngineError, Value};

pub(super) struct GroupFunction {
    pub(super) function: Shared<Function>,
    pub(super) two: bool,
    pub(super) name: String,
}

pub(super) struct GroupFunctions {
    pub(super) functions: Vec<GroupFunction>,
    pub(super) vertical: bool,
    /// The built-in SUM, when a built-in PERCENTOF needs its denominators
    /// added up once per scope rather than once per call.
    pub(super) sum: Option<Shared<Function>>,
}

impl GroupFunctions {
    pub(super) fn read(call: &mut Call<'_, '_>, index: usize) -> Result<Result<Self, Value>, EngineError> {
        // `function` also resolves a Name whose formula holds a LAMBDA.
        let (values, vertical) = match call.function(index)? {
            Ok(function) => (vec![Value::Function(function)], false),
            Err(Value::List(list)) => (
                list.iter().map(|s| s.value().cloned().unwrap_or_default()).collect(),
                true,
            ),
            Err(Value::Array(array)) if array.rows() == 1 || array.columns() == 1 => (
                (0..array.rows())
                    .flat_map(|r| (0..array.columns()).map(move |c| (r, c)))
                    .map(|(r, c)| array.get(r, c).and_then(|s| s.value()).cloned().unwrap_or_default())
                    .collect(),
                array.rows() > 1,
            ),
            Err(error @ Value::Error(_)) => return Ok(Err(error)),
            Err(_) => return Ok(Err(fail(call, index, "not_a_function"))),
        };
        if values.is_empty() {
            return Ok(Err(fail(call, index, "not_a_function")));
        }
        let mut functions = Vec::new();
        for value in values {
            let Value::Function(function) = value else {
                return Ok(Err(fail(call, index, "not_a_function")));
            };
            let two = !call.accepts(&function, 1) && call.accepts(&function, 2);
            if !call.accepts(&function, if two { 2 } else { 1 }) {
                return Ok(Err(wrong_count(call, index, 1)));
            }
            let name = match &function.callable {
                Callable::Builtin(id) => call.eval.functions.entry(*id).map_or("CUSTOM", |e| &e.name).to_string(),
                Callable::Lambda { .. } => "CUSTOM".to_string(),
            };
            functions.push(GroupFunction { function, two, name });
        }
        let sum = if functions.iter().any(|f| f.name == "PERCENTOF") {
            call.eval.functions.id("SUM").map(|id| {
                Shared::new(Function {
                    callable: Callable::Builtin(id),
                })
            })
        } else {
            None
        };
        Ok(Ok(GroupFunctions {
            functions,
            vertical,
            sum,
        }))
    }
}
