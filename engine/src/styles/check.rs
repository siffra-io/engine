//! R66: checking a slot against its validation object (R65). The answer is
//! kept in memory like a formula result and recalculates when the value or a
//! limit changes. The engine never refuses an edit because of it: stopping a
//! value is the app's job, through `style`.
//!
//! The fields, from board 33: `allow`, `op`, `min`, `max`,
//! `value`, `options`, `multiple`, `custom`, `required`, and the four the
//! engine only stores: `dropdown`, `input_message`, `error_message` and
//! `style`. Only Excel's kinds are checked: there is
//! no `weekdays`, no text `format` and no `text` kind.

use std::cmp::Ordering;

use crate::address::Address;
use crate::document::Document;
use crate::error::{EngineError, Question, unspecified};
use crate::eval::Evaluator;
use crate::formula::Formula;
use crate::functions::Functions;
use crate::object::Object;
use crate::ops::order;
use crate::read::Context;
use crate::slot::{Input, Slot};
use crate::value::{Literal, Value};

/// A rule that doesn't fit its fields (question 54). `passes` turns it into
/// a pass: a misfit flags nothing (R146).
fn misfit<T>() -> Result<T, EngineError> {
    unspecified(Question::ValidationFit)
}

impl Document {
    /// The formulas inside the validation object of the slot at `at`.
    pub(crate) fn validation_formulas(&self, at: &Address) -> Vec<Formula> {
        let Some(validation) = self.validation_of(at) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        formulas_in(validation, &mut found);
        found
    }

    /// The validation the slot at `at` is checked against: its own, else
    /// its line's or field's (R146).
    fn validation_of(&self, at: &Address) -> Option<&Object> {
        self.validations.get(self.validation_at(at)?)
    }

    /// Whether the slot at `at` passes its validation (R66). A validation
    /// whose fields don't fit (question 54) flags nothing: the slot passes
    /// (R146).
    pub(crate) fn passes(&self, at: &Address, functions: &Functions) -> Result<bool, EngineError> {
        match self.judge(at, functions) {
            Err(EngineError::Unspecified(Question::ValidationFit)) => Ok(true),
            judged => judged,
        }
    }

    fn judge(&self, at: &Address, functions: &Functions) -> Result<bool, EngineError> {
        let Some(validation) = self.validation_of(at) else {
            return Err(EngineError::MissingValidation);
        };
        // Relative grid parts are measured from the validated slot.
        let ctx = Context::of(at);
        let check = Validation {
            validation,
            eval: Evaluator {
                doc: self,
                functions,
                ctx,
                wants: None,
                env: None,
                calls: 0,
                spare: None,
                regex: None,
                reads: None,
                reference_mode: None,
            },
        };
        let value = self.read_value(at, ctx)?;
        // `required`: Empty fails. Without it, Empty passes.
        let required = check.flag("required")?;
        if value.is_empty() {
            return Ok(!required);
        }
        let Some(allow) = check.word("allow")? else {
            return misfit();
        };
        match allow.as_str() {
            "any" => Ok(true),
            "whole" => match &value {
                Value::Literal(Literal::Number(n)) if n.fract() == 0.0 => check.op(&value),
                _ => Ok(false),
            },
            "decimal" => match &value {
                Value::Literal(Literal::Number(_)) => check.op(&value),
                _ => Ok(false),
            },
            "date" => match &value {
                Value::Literal(Literal::Date(_)) => check.op(&value),
                _ => Ok(false),
            },
            "time" => match &value {
                Value::Literal(Literal::Time(_)) => check.op(&value),
                _ => Ok(false),
            },
            "text_length" => match &value {
                Value::Literal(Literal::Text(text)) => check.op(&Value::number(text.chars().count() as f64)),
                // How long a value that isn't text is: open.
                _ => misfit(),
            },
            "list" => check.list(&value),
            "custom" => match check.limit("custom")? {
                Some(Value::Literal(Literal::Boolean(passes))) => Ok(passes),
                Some(_) => Ok(false),
                None => misfit(),
            },
            _ => misfit(),
        }
    }
}

/// One validation object, read for one slot.
struct Validation<'a> {
    validation: &'a Object,
    eval: Evaluator<'a>,
}

impl Validation<'_> {
    /// A field holding a word, compared without case; `None` when absent.
    fn word(&self, key: &str) -> Result<Option<String>, EngineError> {
        match self.validation.get(key).map(|slot| &slot.input) {
            None | Some(Input::Value(Value::Empty)) => Ok(None),
            Some(Input::Value(Value::Literal(Literal::Text(text)))) => Ok(Some(crate::case::fold(text))),
            _ => misfit(),
        }
    }

    /// A TRUE or FALSE field; absent is FALSE.
    fn flag(&self, key: &str) -> Result<bool, EngineError> {
        match self.validation.get(key).map(|slot| &slot.input) {
            None | Some(Input::Value(Value::Empty)) => Ok(false),
            Some(Input::Value(Value::Literal(Literal::Boolean(flag)))) => Ok(*flag),
            _ => misfit(),
        }
    }

    /// A limit: its value, or its formula's answer for this slot (R32).
    fn limit(&self, key: &str) -> Result<Option<Value>, EngineError> {
        let Some(slot) = self.validation.get(key) else {
            return Ok(None);
        };
        let value = match &slot.input {
            Input::Formula(formula) => self.eval.formula(formula.tree()).value?,
            Input::Value(value) => value.clone(),
            Input::Text(_) => Value::Empty,
        };
        Ok((!value.is_empty()).then_some(value))
    }

    /// Compares the value with a limit. A missing limit, or one that is an
    /// error or of a kind values can't be compared with, is open.
    fn against(&self, value: &Value, key: &str) -> Result<Ordering, EngineError> {
        match self.side(value, key)? {
            Some(ordering) => Ok(ordering),
            None => misfit(),
        }
    }

    /// Compares the value with one side of a range, `None` when that limit
    /// is empty: an empty limit is no limit (R228). A limit that is there
    /// but is an error, or of a kind values can't be compared with, is open.
    fn side(&self, value: &Value, key: &str) -> Result<Option<Ordering>, EngineError> {
        let Some(limit) = self.limit(key)? else {
            return Ok(None);
        };
        match order(value, &limit) {
            Ok(Ok(ordering)) => Ok(Some(ordering)),
            _ => misfit(),
        }
    }

    /// The `op` check, against `min` and `max` or `value`.
    fn op(&self, value: &Value) -> Result<bool, EngineError> {
        let Some(op) = self.word("op")? else {
            return misfit();
        };
        Ok(match op.as_str() {
            "between" | "not_between" => {
                let (low, high) = (self.side(value, "min")?, self.side(value, "max")?);
                let inside = low != Some(Ordering::Less) && high != Some(Ordering::Greater);
                // With no limit at all there is no range to keep out of.
                let no_range = low.is_none() && high.is_none();
                inside == (op == "between") || no_range
            }
            "equal" => self.against(value, "value")? == Ordering::Equal,
            "not_equal" => self.against(value, "value")? != Ordering::Equal,
            "greater" => self.against(value, "value")? == Ordering::Greater,
            "less" => self.against(value, "value")? == Ordering::Less,
            "at_least" => self.against(value, "value")? != Ordering::Less,
            "at_most" => self.against(value, "value")? != Ordering::Greater,
            _ => return misfit(),
        })
    }

    /// `allow: list`: the value is one of the options. With `multiple`, the
    /// value is a List of picks, each one an option, and `op` counts them.
    fn list(&self, value: &Value) -> Result<bool, EngineError> {
        let options = match self.limit("options")? {
            Some(Value::List(list)) => list.iter().filter_map(Slot::value).cloned().collect(),
            Some(Value::Array(array)) => array
                .filled_cells()
                .filter_map(|(_, slot)| slot.value())
                .cloned()
                .collect(),
            Some(other) => vec![other],
            None => return misfit(),
        };
        let options: Vec<Value> = options.into_iter().filter(|option| !option.is_empty()).collect();
        let is_option = |pick: &Value| {
            options
                .iter()
                .any(|option| matches!(order(pick, option), Ok(Ok(Ordering::Equal))))
        };
        if !self.flag("multiple")? {
            return Ok(is_option(value));
        }
        let picks: Vec<Value> = match value {
            Value::List(list) => list.iter().filter_map(Slot::value).cloned().collect(),
            other => vec![other.clone()],
        };
        if !picks.iter().all(is_option) {
            return Ok(false);
        }
        match self.word("op")? {
            None => Ok(true),
            Some(_) => self.op(&Value::number(picks.len() as f64)),
        }
    }
}

/// The formulas inside a validation object, nested ones too.
pub(crate) fn formulas_in(object: &Object, found: &mut Vec<Formula>) {
    for (_, slot) in object.entries() {
        formulas_in_slot(slot, found);
    }
}

fn formulas_in_slot(slot: &Slot, found: &mut Vec<Formula>) {
    match &slot.input {
        Input::Formula(formula) => found.push(formula.clone()),
        Input::Value(Value::Object(object)) => formulas_in(object, found),
        Input::Value(Value::List(list)) => list.iter().for_each(|slot| formulas_in_slot(slot, found)),
        Input::Value(_) | Input::Text(_) => {}
    }
}
