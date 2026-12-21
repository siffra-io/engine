//! R145: a condition that is a List or an Array is read item by item, for
//! the functions that take one (IF, AND, OR, NOT; R59). These are
//! the shared helpers: each item's TRUE, FALSE or error with the shape, the
//! matching item of an answer, and the answer built in the same shape.

use crate::address::Address;
use crate::error::EngineError;
use crate::kinds::ErrorKind;
use crate::ops::{condition, gather, item, items};
use crate::value::Value;

/// A condition argument: one value, or one condition per item of a List or
/// an Array. Each is TRUE or FALSE, or the error the function gives for it:
/// the item's own error, or `#VALUE!` for anything that isn't TRUE, FALSE or
/// Empty (R136).
#[derive(Clone, Debug)]
pub enum Conditions {
    One(Result<bool, Value>),
    Items(Items),
}

/// One condition per item, row by row, in the shape of the List or Array
/// they came from. A List is one column.
#[derive(Clone, Debug)]
pub struct Items {
    rows: usize,
    columns: usize,
    list: bool,
    each: Vec<Result<bool, Value>>,
    at: Address,
}

impl Conditions {
    /// R136, R145: `value` read as a condition by the formula at `at`.
    pub(crate) fn read(value: &Value, at: &Address) -> Result<Conditions, EngineError> {
        if !matches!(value, Value::List(_) | Value::Array(_)) {
            return Ok(Conditions::One(condition(value, at)?));
        }
        let (rows, columns) = items(value);
        let mut each = Vec::with_capacity(rows.saturating_mul(columns));
        for row in 0..rows {
            for column in 0..columns {
                each.push(match item(value, row, column) {
                    // A List or Array inside an item isn't TRUE or FALSE.
                    Value::List(_) | Value::Array(_) => Err(Value::error_at(ErrorKind::Value, at)),
                    one => condition(&one, at)?,
                });
            }
        }
        Ok(Conditions::Items(Items {
            rows,
            columns,
            list: matches!(value, Value::List(_)),
            each,
            at: at.clone(),
        }))
    }

    /// Every condition, row by row: the one value, or each item. AND and OR
    /// read them all to give one answer (R145).
    pub fn iter(&self) -> impl Iterator<Item = &Result<bool, Value>> {
        let all: &[Result<bool, Value>] = match self {
            Conditions::One(one) => std::slice::from_ref(one),
            Conditions::Items(items) => &items.each,
        };
        all.iter()
    }
}

impl Items {
    /// Rows and columns: a List of n items is n rows of one column.
    pub fn size(&self) -> (usize, usize) {
        (self.rows, self.columns)
    }

    /// The item of `value` that goes with the item at `row`, `column`, as
    /// maths matches them (R86): a single value is used for every item, a
    /// List or Array of one row or one column is repeated across the other,
    /// and past its end an item is `#N/A`.
    pub fn matching(&self, value: &Value, row: usize, column: usize) -> Value {
        let (rows, columns) = items(value);
        let row = if rows == 1 { 0 } else { row };
        let column = if columns == 1 { 0 } else { column };
        if row < rows && column < columns {
            item(value, row, column)
        } else {
            Value::error_at(ErrorKind::NotAvailable, &self.at)
        }
    }

    /// One answer per item, in the conditions' shape: a List for a List, an
    /// Array of the same size for an Array. `answer` gets each item's place
    /// and condition. What spills is the function table's call (R84).
    pub fn answer(
        &self,
        mut answer: impl FnMut(usize, usize, &Result<bool, Value>) -> Result<Value, EngineError>,
    ) -> Result<Value, EngineError> {
        let mut results = Vec::with_capacity(self.each.len());
        for (index, each) in self.each.iter().enumerate() {
            let (row, column) = (index / self.columns.max(1), index % self.columns.max(1));
            results.push(answer(row, column, each)?);
        }
        gather(results, self.rows, self.columns, self.list)
    }
}
