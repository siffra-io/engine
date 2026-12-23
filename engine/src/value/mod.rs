//! R20–R24: values.

pub(crate) mod array;
pub(crate) mod case;
pub(crate) mod depth_count;
pub(crate) mod digest;
pub(crate) mod fast_hash;
pub(crate) mod list;
pub(crate) mod object;
pub(crate) mod raw;
pub(crate) mod same;
pub(crate) mod shared;
pub(crate) mod slot;
pub(crate) mod table;

use crate::address::Address;
use crate::array::Array;
use crate::grid::Grid;
use crate::kinds::{ErrorKind, LiteralKind, ValueKind};
use crate::list::List;
use crate::object::Object;
use crate::shared::{Shared, Text};
use crate::table::Table;

/// Any value (R20). Containers and text are shared by pointer (R24), so cloning
/// a value never copies its contents.
#[derive(Clone, Debug, Default)]
pub enum Value {
    /// Nothing there. Not zero, not "".
    #[default]
    Empty,
    /// A text, number, boolean, date, time or duration.
    Literal(Literal),
    /// An error value.
    Error(Shared<ErrorValue>),
    /// Named keys, each holding a value.
    Object(Shared<Object>),
    /// An ordered list of values.
    List(Shared<List>),
    /// A rectangle of values without names.
    Array(Shared<Array>),
    /// Rows of records under named fields.
    Table(Shared<Table>),
    /// Only a block's `data` property can hold one (R21).
    Grid(Shared<Grid>),
    /// R181: a function value, a LAMBDA or a built-in function's name. It
    /// lives only while its formula is worked out, never in a slot (R182).
    Function(Shared<crate::eval_local::Function>),
}

impl Value {
    /// The value's kind.
    pub fn kind(&self) -> ValueKind {
        match self {
            Value::Empty => ValueKind::Empty,
            Value::Literal(_) => ValueKind::Literal,
            Value::Error(_) => ValueKind::Error,
            Value::Object(_) => ValueKind::Object,
            Value::List(_) => ValueKind::List,
            Value::Array(_) => ValueKind::Array,
            Value::Table(_) => ValueKind::Table,
            Value::Grid(_) => ValueKind::Grid,
            Value::Function(_) => ValueKind::Function,
        }
    }

    /// How many container levels this value has (R22, R90). A literal has none;
    /// a container is one more than its deepest content.
    pub fn depth(&self) -> usize {
        match self {
            Value::Empty | Value::Literal(_) | Value::Error(_) => 0,
            Value::Object(object) => object.depth(),
            Value::List(list) => list.depth(),
            Value::Array(array) => array.depth(),
            Value::Table(table) => table.depth(),
            Value::Grid(grid) => grid.depth(),
            Value::Function(_) => 0,
        }
    }

    /// Whether the value is Empty.
    pub fn is_empty(&self) -> bool {
        matches!(self, Value::Empty)
    }

    /// Text, shared by pointer (R24).
    pub fn text(text: &str) -> Value {
        Value::Literal(Literal::Text(Shared::from(text)))
    }

    /// A number.
    pub fn number(number: f64) -> Value {
        Value::Literal(Literal::Number(number))
    }

    /// A boolean.
    pub fn boolean(boolean: bool) -> Value {
        Value::Literal(Literal::Boolean(boolean))
    }

    /// An error value of this kind, with no reason.
    pub fn error(kind: ErrorKind) -> Value {
        Value::Error(Shared::new(ErrorValue::new(kind)))
    }

    /// An error that started at `origin`.
    pub fn error_at(kind: ErrorKind, origin: &Address) -> Value {
        Value::Error(Shared::new(ErrorValue {
            kind,
            origin: Some(origin.clone()),
            addresses: Shared::default(),
            reason: None,
        }))
    }

    /// R141: an error that started at `origin`, with a reason.
    pub(crate) fn error_because(kind: ErrorKind, origin: &Address, reason: Reason) -> Value {
        Value::Error(Shared::new(ErrorValue {
            kind,
            origin: Some(origin.clone()),
            addresses: Shared::default(),
            reason: Some(Shared::new(reason)),
        }))
    }

    /// The error kind, if the value is an error.
    pub fn error_kind(&self) -> Option<ErrorKind> {
        match self {
            Value::Error(error) => Some(error.kind),
            _ => None,
        }
    }
}

impl From<Object> for Value {
    fn from(object: Object) -> Value {
        Value::Object(Shared::new(object))
    }
}

impl From<List> for Value {
    fn from(list: List) -> Value {
        Value::List(Shared::new(list))
    }
}

impl From<Array> for Value {
    fn from(array: Array) -> Value {
        Value::Array(Shared::new(array))
    }
}

impl From<Table> for Value {
    fn from(table: Table) -> Value {
        Value::Table(Shared::new(table))
    }
}

impl From<Grid> for Value {
    fn from(grid: Grid) -> Value {
        Value::Grid(Shared::new(grid))
    }
}

/// A literal (R20). Dates and times are numbers in memory with no time zone
/// (R88): a date is days since 1970-01-01, a time is milliseconds since
/// midnight, a datetime is milliseconds since 1970, and a duration is
/// milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    /// Text.
    Text(Text),
    /// A number.
    Number(f64),
    /// `TRUE` or `FALSE`.
    Boolean(bool),
    /// Days since 1970-01-01 (R88).
    Date(f64),
    /// Milliseconds since midnight (R88).
    Time(f64),
    /// Milliseconds since 1970-01-01, with no time zone (R88).
    DateTime(f64),
    /// Milliseconds (R88).
    Duration(f64),
}

impl Literal {
    /// The literal's kind.
    pub fn kind(&self) -> LiteralKind {
        match self {
            Literal::Text(_) => LiteralKind::Text,
            Literal::Number(_) => LiteralKind::Number,
            Literal::Boolean(_) => LiteralKind::Boolean,
            Literal::Date(_) => LiteralKind::Date,
            Literal::Time(_) => LiteralKind::Time,
            Literal::DateTime(_) => LiteralKind::DateTime,
            Literal::Duration(_) => LiteralKind::Duration,
        }
    }
}

/// An error value (R20): its kind, where it started, and the addresses it
/// names: every slot of a cycle (R83), or the slots blocking a spill (R85).
/// The addresses are shared: every slot of one loop points at one list.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorValue {
    pub kind: ErrorKind,
    pub origin: Option<Address>,
    pub addresses: Shared<[Address]>,
    /// R141: why, when whoever made the error said.
    pub reason: Option<Shared<Reason>>,
}

/// R141: why an error happened, as machine data: a code, the function that
/// set it, the argument (from 1; 0 for none) and up to `REASON_VALUES` plain
/// values (literals). The app writes the sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    pub code: Text,
    pub function: Option<Text>,
    pub argument: u32,
    pub values: Vec<Literal>,
    /// The kind of value the function got, for one it can't show
    /// as a plain value (an Object, a List, an Array, a Table).
    pub received: Option<crate::kinds::ValueKind>,
}

/// R141: the most values a reason keeps.
pub(crate) const REASON_VALUES: usize = 4;

/// The engine's own reason codes (R141).
pub(crate) mod reasons {
    /// An A1 reference in a Table (R43), with its text as written.
    pub(crate) const A1_IN_TABLE: &str = "a1_in_table";
    /// A function or name that doesn't exist, with its text.
    pub(crate) const UNKNOWN_NAME: &str = "unknown_name";
    /// A property its block, Name or Object doesn't have, with its name.
    pub(crate) const MISSING_PROPERTY: &str = "missing_property";
    /// A `B3#` reference to a cell that doesn't spill, with the cell as
    /// written.
    pub(crate) const NOT_A_SPILL: &str = "not_a_spill";
    /// A date, time, datetime or duration joined as text, with `&` or by
    /// CONCAT, CONCATENATE or TEXTJOIN (R237).
    pub(crate) const USE_TEXT: &str = "use_text";
}

impl Reason {
    /// A reason with no function, argument or values.
    pub fn new(code: &str) -> Reason {
        Reason {
            code: Text::from(code),
            function: None,
            argument: 0,
            values: Vec::new(),
            received: None,
        }
    }

    /// Adds a value, if it is plain (no container, no error, not Empty) and
    /// there is room (R141).
    pub fn with(mut self, value: Value) -> Reason {
        if let Value::Literal(literal) = value
            && self.values.len() < REASON_VALUES
        {
            self.values.push(literal);
        }
        self
    }

    /// Notes the kind of value the function got, when `with` can't
    /// show it: a container, an error, Empty. The value itself is never kept.
    pub fn received(mut self, value: &Value) -> Reason {
        // R182: a function value is never named on the wire (its kind has
        // no code there yet), so it isn't noted.
        if !matches!(value, Value::Literal(_) | Value::Function(_)) {
            self.received = Some(value.kind());
        }
        self
    }
}

impl ErrorValue {
    pub fn new(kind: ErrorKind) -> ErrorValue {
        ErrorValue {
            kind,
            origin: None,
            addresses: Shared::default(),
            reason: None,
        }
    }
}
