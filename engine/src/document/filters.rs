//! R155: a Table's filters. The filters are kept with the
//! Table, by field id, and the engine answers which rows they hide. Hiding
//! changes nothing else: every formula still reads every row.

use std::cmp::Ordering;

use crate::address::{Address, Step};
use crate::case::fold;
use crate::document::Document;
use crate::error::EngineError;
use crate::ops::order;
use crate::slot::Slot;
use crate::table::{FieldId, Table};
use crate::value::{Literal, Value};

/// What a filter asks of a cell (R155).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterOp {
    /// Equal to the value, as `=` compares (R136).
    Is,
    /// Not `Is`.
    IsNot,
    /// Text that holds the value's text, without case (R87).
    Contains,
    /// More than the value, as `>` compares (R136).
    More,
    /// Less than the value, as `<` compares (R136).
    Less,
    /// Not Empty.
    Filled,
    Empty,
}

impl FilterOp {
    /// Each op in its wire order (R155): its byte is its place here.
    pub const ALL: [FilterOp; 7] = [
        FilterOp::Is,
        FilterOp::IsNot,
        FilterOp::Contains,
        FilterOp::More,
        FilterOp::Less,
        FilterOp::Filled,
        FilterOp::Empty,
    ];

    pub fn byte(self) -> u8 {
        FilterOp::ALL.iter().position(|&op| op == self).unwrap_or(0) as u8
    }

    pub fn of_byte(byte: u8) -> Option<FilterOp> {
        FilterOp::ALL.get(usize::from(byte)).copied()
    }
}

/// One filter on one field (R155). `value` is what the op compares with:
/// a literal for `Is`, `IsNot`, `More` and `Less`, text for `Contains`,
/// and Empty for `Filled` and `Empty`.
#[derive(Clone, Debug)]
pub struct RowFilter {
    pub field: FieldId,
    pub op: FilterOp,
    pub value: Value,
}

impl RowFilter {
    /// A value that doesn't fit the op answers `invalid_shape`.
    pub(crate) fn check(&self) -> Result<(), EngineError> {
        let fits = match self.op {
            FilterOp::Is | FilterOp::IsNot | FilterOp::More | FilterOp::Less => {
                matches!(self.value, Value::Literal(_))
            }
            FilterOp::Contains => matches!(self.value, Value::Literal(Literal::Text(_))),
            FilterOp::Filled | FilterOp::Empty => self.value.is_empty(),
        };
        if fits { Ok(()) } else { Err(EngineError::InvalidShape) }
    }

    /// True when a cell showing `value` passes (R155).
    pub(crate) fn passes(&self, value: &Value) -> bool {
        let compared = || -> Option<Ordering> {
            let (Value::Literal(cell), Value::Literal(wanted)) = (value, &self.value) else {
                return None;
            };
            if cell.kind() != wanted.kind() {
                return None;
            }
            match order(value, &self.value) {
                Ok(Ok(ordering)) => Some(ordering),
                _ => None,
            }
        };
        match self.op {
            FilterOp::Is => compared() == Some(Ordering::Equal),
            FilterOp::IsNot => compared() != Some(Ordering::Equal),
            FilterOp::More => compared() == Some(Ordering::Greater),
            FilterOp::Less => compared() == Some(Ordering::Less),
            FilterOp::Contains => match (value, &self.value) {
                (Value::Literal(Literal::Text(cell)), Value::Literal(Literal::Text(wanted))) => {
                    fold(cell).contains(&fold(wanted))
                }
                _ => false,
            },
            FilterOp::Filled => !value.is_empty(),
            FilterOp::Empty => value.is_empty(),
        }
    }
}

impl Document {
    /// R155: the rows the filters of the Table at `at` hide, by position,
    /// first to last. A formula is read by its result as last calculated,
    /// as R150 sorts it; one with no result yet counts as Empty.
    pub(crate) fn hidden_rows(&self, at: &Address, table: &Table) -> Vec<u32> {
        if table.filters().is_empty() {
            return Vec::new();
        }
        let shown = |row: usize, field: FieldId| -> Value {
            match table.get(row, field) {
                None => Value::Empty,
                Some(slot) => match Slot::value(slot) {
                    Some(value) => value.clone(),
                    None => match self.calc.results.get(&at.clone().then(Step::Field(field, row as u32))) {
                        Some(Ok(value)) => value.clone(),
                        Some(Err(_)) => Value::error(crate::kinds::ErrorKind::Value),
                        None => Value::Empty,
                    },
                },
            }
        };
        (0..table.row_count())
            .filter(|&row| {
                !table
                    .filters()
                    .iter()
                    .all(|filter| filter.passes(&shown(row, filter.field)))
            })
            .map(|row| row as u32)
            .collect()
    }
}
