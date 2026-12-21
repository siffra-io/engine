//! R30–R33: slots.

use crate::error::EngineError;
use crate::formula::Formula;
use crate::value::Value;

/// Points at one look in the shared `styles` dictionary (R60).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StyleId(pub u32);

/// Points at one validation in the shared `validations` table (R65).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ValidationId(pub u32);

/// What a slot holds: a value or a formula (R31, R32).
#[derive(Clone, Debug)]
pub enum Input {
    Value(Value),
    /// A compiled formula (R55): a shared tree (R56). Its result is never
    /// stored here (R33).
    Formula(Formula),
    /// A formula's text, as a message carries it inside a value (R111).
    /// Never stored: `apply` compiles it before
    /// the value is stored, and an answer prints a stored formula back as
    /// text.
    Text(String),
}

/// One record: input, style id and validation id (R31). Moving, copying or
/// deleting a slot moves the whole record. A formula's result is never stored
/// here (R33).
#[derive(Clone, Debug)]
pub struct Slot {
    /// What the slot holds: a value or a formula.
    pub input: Input,
    /// The style, if any.
    pub style: Option<StyleId>,
    /// The validation rule, if any.
    pub validation: Option<ValidationId>,
}

impl Slot {
    /// A slot holding a value, with no style and no validation.
    pub fn new(value: Value) -> Slot {
        Slot {
            input: Input::Value(value),
            style: None,
            validation: None,
        }
    }

    /// An empty slot with no style and no validation.
    pub fn empty() -> Slot {
        Slot::new(Value::Empty)
    }

    /// R32: any slot can hold a formula, compiled by `Document::compile`.
    pub fn formula(formula: Formula) -> Slot {
        Slot {
            input: Input::Formula(formula),
            style: None,
            validation: None,
        }
    }

    /// The formula, if the slot holds one.
    pub fn compiled(&self) -> Option<&Formula> {
        match &self.input {
            Input::Formula(formula) => Some(formula),
            Input::Value(_) | Input::Text(_) => None,
        }
    }

    /// The same slot with this style.
    pub fn with_style(mut self, style: StyleId) -> Slot {
        self.style = Some(style);
        self
    }

    /// The same slot with this validation rule.
    pub fn with_validation(mut self, validation: ValidationId) -> Slot {
        self.validation = Some(validation);
        self
    }

    /// The typed value, if the slot holds one rather than a formula.
    pub fn value(&self) -> Option<&Value> {
        match &self.input {
            Input::Value(value) => Some(value),
            Input::Formula(_) | Input::Text(_) => None,
        }
    }

    /// True when the record holds nothing at all: an Empty value, no style and
    /// no validation.
    pub fn is_blank(&self) -> bool {
        self.style.is_none() && self.validation.is_none() && self.value().is_some_and(Value::is_empty)
    }

    pub(crate) fn depth(&self) -> usize {
        self.value().map_or(0, Value::depth)
    }

    pub(crate) fn holds_grid(&self) -> bool {
        matches!(self.value(), Some(Value::Grid(_)))
    }
}

impl From<Formula> for Slot {
    fn from(formula: Formula) -> Slot {
        Slot::formula(formula)
    }
}

impl From<Value> for Slot {
    fn from(value: Value) -> Slot {
        Slot::new(value)
    }
}

/// R21, R22: a slot going inside a container can't hold a Grid, and the
/// container it makes can't pass the depth limit (R90).
pub(crate) fn check_nested(slot: &Slot) -> Result<(), EngineError> {
    if slot.holds_grid() {
        return Err(EngineError::GridNotAllowed);
    }
    check_depth(slot)
}

/// R22, R90: the slot plus the level holding it stays within the limit.
pub(crate) fn check_depth(slot: &Slot) -> Result<(), EngineError> {
    if slot.depth() + 1 > crate::limits::MAX_DEPTH {
        return Err(EngineError::TooDeep);
    }
    Ok(())
}
