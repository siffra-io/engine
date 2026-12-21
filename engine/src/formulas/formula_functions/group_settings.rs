//! R205: the documented numeric controls and header detection.
use super::group_data::{GroupData, mode};
use super::group_functions::GroupFunctions;
use super::lambda_common::Walked;
use super::lookup::fail;
use super::numeric::number;
use crate::{Call, EngineError, Literal, Value};

pub(super) struct GroupSettings {
    pub(super) first: usize,
    pub(super) show: bool,
    pub(super) row_depth: i32,
    pub(super) col_depth: i32,
    pub(super) row_sort: Vec<i32>,
    pub(super) col_sort: Vec<i32>,
    pub(super) table: bool,
    pub(super) relative: i32,
}

impl GroupSettings {
    pub(super) fn read(
        call: &mut Call<'_, '_>,
        rows: &GroupData,
        cols: &GroupData,
        values: &GroupData,
        functions: &GroupFunctions,
        pivot: bool,
    ) -> Result<Result<Self, Value>, EngineError> {
        let h = if pivot { 4 } else { 3 };
        let headers = match mode(call, h, -1, -1, 3)? {
            Ok(n) => n,
            Err(e) => return Ok(Err(e)),
        };
        // -1 is an internal automatic mode, not a documented explicit setting.
        if headers == -1 && h < call.len() && !call.is_omitted(h) {
            return Ok(Err(fail(call, h, "invalid_grouping_mode")));
        }
        let automatic = values.rows > 1
            && values.columns > 0
            && matches!(values.get(0, 0), Value::Literal(Literal::Text(_)))
            && matches!(values.get(1, 0), Value::Literal(Literal::Number(_)));
        let first = usize::from(headers == 1 || headers == 3 || (headers == -1 && automatic));
        let count = functions.functions.len();
        let show = headers >= 2 || (headers == -1 && automatic && !functions.vertical && count > 1);
        let table = if pivot {
            false
        } else {
            match mode(call, 7, 0, 0, 1)? {
                Ok(n) => n == 1,
                Err(e) => return Ok(Err(e)),
            }
        };
        let row_default = 1;
        let row_depth = match mode(call, h + 1, row_default, -(rows.columns as i32), rows.columns as i32)? {
            Ok(n) => n,
            Err(e) => return Ok(Err(e)),
        };
        if table && row_depth.abs() > 1 {
            return Ok(Err(fail(call, h + 1, "table_subtotals")));
        }
        let col_depth = if pivot {
            match mode(call, 7, 1, -(cols.columns as i32), cols.columns as i32)? {
                Ok(n) => n,
                Err(e) => return Ok(Err(e)),
            }
        } else {
            0
        };
        let measures = if count > 1 { count } else { values.columns };
        let row_sort = match sort(call, h + 2, rows.columns, measures)? {
            Ok(sort) => sort,
            Err(e) => return Ok(Err(e)),
        };
        let col_sort = if pivot {
            match sort(call, 8, cols.columns, measures)? {
                Ok(sort) => sort,
                Err(e) => return Ok(Err(e)),
            }
        } else {
            vec![1]
        };
        let relative = if pivot {
            match mode(call, 10, 0, 0, 4)? {
                Ok(n) => n,
                Err(e) => return Ok(Err(e)),
            }
        } else {
            2
        };
        Ok(Ok(GroupSettings {
            first,
            show,
            row_depth,
            col_depth,
            row_sort,
            col_sort,
            table,
            relative,
        }))
    }
}

fn sort(
    call: &mut Call<'_, '_>,
    index: usize,
    keys: usize,
    values: usize,
) -> Result<Result<Vec<i32>, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(vec![1]));
    }
    let value = call.value(index)?;
    let vector = matches!(value, Value::Array(_) | Value::List(_));
    let data = match Walked::of(call, value, index) {
        Ok(data) => data,
        Err(e) => return Ok(Err(e)),
    };
    if data.rows() != 1 && data.columns() != 1 {
        return Ok(Err(fail(call, index, "expected_sort_vector")));
    }
    let mut result = Vec::new();
    for at in 0..data.rows() * data.columns() {
        let order = match number(call, &data.get(at / data.columns(), at % data.columns()), index) {
            Ok(n) => n,
            Err(e) => return Ok(Err(e)),
        };
        let max = if vector { keys } else { keys + values };
        if order != order.trunc()
            || order == 0.0
            || order.abs() > max as f64
            || result.iter().any(|n: &i32| n.unsigned_abs() as f64 == order.abs())
        {
            return Ok(Err(fail(call, index, "invalid_sort_index")));
        }
        result.push(order as i32);
    }
    if result.is_empty() {
        return Ok(Err(fail(call, index, "expected_sort_vector")));
    }
    Ok(Ok(result))
}
