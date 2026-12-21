//! R189: header-bearing data and typed database conditions.
use super::criteria::{Criterion, unsupported};
use crate::{Call, EngineError, ErrorKind, Literal, Slot, Value};

pub(super) struct DatabaseData {
    value: Value,
    pub(super) rows: usize,
    columns: usize,
}

impl DatabaseData {
    pub(super) fn read(call: &mut Call<'_, '_>, index: usize) -> Result<Result<Self, Value>, EngineError> {
        let value = call.value(index)?;
        // A block is an Object whose data holds its Table (R11/R20).
        let value = match &value {
            Value::Object(block) => match block.get("data").and_then(Slot::value) {
                Some(Value::Table(table)) => Value::Table(table.clone()),
                _ => value,
            },
            _ => value,
        };
        let (rows, columns) = match &value {
            Value::Array(array) => (array.rows().saturating_sub(1), array.columns()),
            Value::List(list) => (list.len().saturating_sub(1), 1),
            Value::Table(table) => (table.row_count(), table.fields().len()),
            Value::Error(_) => return Ok(Err(value)),
            _ => return Ok(Err(unsupported(call, &value, index, "expected_database"))),
        };
        if rows == 0 || columns == 0 {
            return Ok(Err(unsupported(call, &value, index, "expected_headers_and_records")));
        }
        Ok(Ok(Self { value, rows, columns }))
    }

    fn header(&self, column: usize) -> Value {
        match &self.value {
            Value::Table(table) => Value::text(&table.fields()[column].name),
            value => crate::ops::item(value, 0, column),
        }
    }

    pub(super) fn get(&self, row: usize, column: usize) -> Value {
        match &self.value {
            Value::Table(table) => table
                .get(row, table.fields()[column].id)
                .and_then(Slot::value)
                .cloned()
                .unwrap_or_default(),
            value => crate::ops::item(value, row + 1, column),
        }
    }

    pub(super) fn field(&self, call: &Call<'_, '_>, field: &Value, argument: usize) -> Result<usize, Value> {
        match field {
            Value::Error(_) => return Err(field.clone()),
            Value::Literal(Literal::Number(n)) if n.trunc() >= 1.0 && n.trunc() <= self.columns as f64 => {
                return Ok(n.trunc() as usize - 1);
            }
            Value::Literal(Literal::Text(name)) => {
                if let Some(column) = self.named_field(name)? {
                    return Ok(column);
                }
            }
            _ => {}
        }
        Err(unsupported(call, field, argument, "unknown_database_field"))
    }

    fn named_field(&self, name: &str) -> Result<Option<usize>, Value> {
        for column in 0..self.columns {
            match self.header(column) {
                Value::Literal(Literal::Text(header)) if crate::case::same(&header, name) => return Ok(Some(column)),
                error @ Value::Error(_) => return Err(error),
                _ => {}
            }
        }
        Ok(None)
    }
}

pub(super) struct DatabaseFilter(Vec<Vec<(usize, Criterion)>>);

impl DatabaseFilter {
    pub(super) fn read(call: &Call<'_, '_>, data: &DatabaseData, criteria: &DatabaseData) -> Result<Self, Value> {
        let mut rows = Vec::with_capacity(criteria.rows);
        for r in 0..criteria.rows {
            let mut row = Vec::new();
            for c in 0..criteria.columns {
                let value = criteria.get(r, c);
                if value.is_empty() {
                    continue;
                }
                let header = criteria.header(c);
                if let Value::Error(_) = header {
                    return Err(header);
                }
                // A criteria header always names a field, even if its value
                // happens to be a Number.
                let field = match &header {
                    Value::Literal(Literal::Text(name)) => data.named_field(name)?,
                    _ => None,
                };
                let Some(field) = field else {
                    return Err(call
                        .fail(ErrorKind::Value, "unsupported_computed_criteria")
                        .argument(3)
                        .with(header)
                        .into());
                };
                row.push((field, Criterion::read(call, value, 2)?));
            }
            rows.push(row);
        }
        Ok(Self(rows))
    }

    pub(super) fn matches(&self, call: &Call<'_, '_>, data: &DatabaseData, row: usize) -> Result<bool, Value> {
        let mut any = false;
        for conditions in &self.0 {
            let mut all = true;
            for (column, criterion) in conditions {
                all &= criterion.matches(call, &data.get(row, *column), 0)?;
            }
            any |= all;
        }
        Ok(any)
    }
}
