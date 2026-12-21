//! R55, R58, R59: the function table the compiler and the evaluator are given.
//! It maps a name to an id, says how many arguments the function takes, how
//! each argument is handed over, whether the function is volatile (R58) or
//! spilling (R84), and holds the code that runs it.
//!
//! The engine doesn't own the functions, and implementers never add real ones
//! (R59): only implemented functions fill this table. Tests and the benchmark register
//! made-up names.

use std::collections::HashMap;

use crate::case::fold;
use crate::error::EngineError;
use crate::eval::Call;
use crate::shared::Text;
use crate::value::Value;

/// A function's id in its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FunctionId(pub u32);

/// What an argument hands the function (step 6 brief).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Takes {
    /// The argument's value. A range becomes its Array (or List) of values.
    #[default]
    Value,
    /// The reference itself: the function walks the slots it covers with
    /// `Call::each`, and nothing is copied.
    Reference,
    /// R148: only where the argument points, never its value: the function
    /// reads it with `Call::inspect`. A reference written there isn't read,
    /// so it isn't a dependency and makes no cycle.
    Inspect,
}

/// When an argument is evaluated (step 6 brief).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Timing {
    /// Before the function runs, left to right.
    #[default]
    Eager,
    /// Only when the function asks for it, as IF needs.
    Lazy,
}

/// How one argument is handed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Param {
    /// What kind of value the argument is handed over as.
    pub takes: Takes,
    /// When the argument is worked out.
    pub timing: Timing,
}

/// The code that runs a function. It reads its arguments through the call and
/// answers a value; an engine error it answers becomes the slot's answer.
pub(crate) type Body = fn(&mut Call<'_, '_>) -> Result<Value, EngineError>;

/// Everything about one function but its name.
#[derive(Clone, Debug, Default)]
pub struct Definition {
    /// The fewest arguments the function takes.
    pub min: usize,
    /// `None` takes any number from `min` up.
    pub max: Option<usize>,
    /// How each argument is handed over. An argument past the last one given
    /// is handed over like the last one; with none given, every argument is an
    /// eager value.
    pub params: Vec<Param>,
    /// R58: recalculates after every edit and whenever the app asks.
    pub volatile: bool,
    /// R84: its result is laid over the cells next to the formula's cell.
    pub spills: bool,
    /// The code. A function without code can be compiled but answers
    /// `not_built` when evaluated: the functions are not built yet (R59).
    pub body: Option<Body>,
}

/// One function: its name as written back, and its definition.
#[derive(Clone, Debug)]
pub struct FunctionEntry {
    pub name: Text,
    pub min: usize,
    /// `None` takes any number from `min` up.
    pub max: Option<usize>,
    pub definition: Definition,
}

impl FunctionEntry {
    /// How argument `index` is handed over.
    pub fn param(&self, index: usize) -> Param {
        let params = &self.definition.params;
        params.get(index).or(params.last()).copied().unwrap_or_default()
    }
}

/// A function table (R55). Names are looked up without case, like every name
/// (R87).
#[derive(Clone, Debug, Default)]
pub struct Functions {
    entries: Vec<FunctionEntry>,
    ids: HashMap<String, FunctionId>,
    inspecting: Inspecting,
}

/// R148: the functions with an argument they only inspect, and which of
/// their arguments those are, for filing without the function table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Inspecting(Vec<(FunctionId, Vec<bool>)>);

impl Inspecting {
    /// Whether argument `index` of function `id` is only inspected. An
    /// argument past the last one given is handed over like the last one.
    pub(crate) fn inspects(&self, id: FunctionId, index: usize) -> bool {
        self.0
            .iter()
            .find(|(of, _)| *of == id)
            .is_some_and(|(_, params)| params.get(index).or(params.last()).copied().unwrap_or(false))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Functions {
    /// An empty function table.
    pub fn new() -> Functions {
        Functions::default()
    }

    /// Adds a name with its argument counts and no code, for the compiler
    /// alone. A name uses letters, digits, `.` and `_`, and starts with a
    /// letter; anything else answers `invalid_name`. A name already in the
    /// table answers `name_taken`.
    pub fn register(&mut self, name: &str, min: usize, max: Option<usize>) -> Result<FunctionId, EngineError> {
        self.define(
            name,
            Definition {
                min,
                max,
                ..Definition::default()
            },
        )
    }

    /// Adds a function with its whole definition, under the same checks as
    /// `register`.
    pub fn define(&mut self, name: &str, definition: Definition) -> Result<FunctionId, EngineError> {
        let mut chars = name.chars();
        let first_ok = chars.next().is_some_and(char::is_alphabetic);
        if !first_ok || !chars.all(|c| c.is_alphabetic() || c.is_ascii_digit() || c == '.' || c == '_') {
            return Err(EngineError::InvalidName);
        }
        if definition.max.is_some_and(|max| max < definition.min) {
            return Err(EngineError::InvalidShape);
        }
        let folded = fold(name);
        if self.ids.contains_key(&folded) {
            return Err(EngineError::NameTaken);
        }
        let id = FunctionId(self.entries.len() as u32);
        if definition.params.iter().any(|param| param.takes == Takes::Inspect) {
            let params = definition.params.iter().map(|param| param.takes == Takes::Inspect);
            self.inspecting.0.push((id, params.collect()));
        }
        self.entries.push(FunctionEntry {
            name: Text::from(name),
            min: definition.min,
            max: definition.max,
            definition,
        });
        self.ids.insert(folded, id);
        Ok(id)
    }

    /// The function with this name, compared without case.
    pub fn id(&self, name: &str) -> Option<FunctionId> {
        self.ids.get(&fold(name)).copied()
    }

    /// A function by its id.
    pub fn entry(&self, id: FunctionId) -> Option<&FunctionEntry> {
        self.entries.get(id.0 as usize)
    }

    pub(crate) fn inspecting(&self) -> &Inspecting {
        &self.inspecting
    }

    pub(crate) fn reference_signature(&self) -> [Option<FunctionId>; 11] {
        [
            "INDEX",
            "ROW",
            "ROWS",
            "COLUMN",
            "COLUMNS",
            "ADDRESS",
            "AREAS",
            "FORMULATEXT",
            "TRIMRANGE",
            "SUBTOTAL",
            "AGGREGATE",
        ]
        .map(|name| self.id(name))
    }
}
