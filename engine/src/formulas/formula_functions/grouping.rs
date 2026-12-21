//! R205: summarize typed row/column groups through the existing call machine.
use super::group_axis::GroupAxis;
use super::group_data::{GroupData, filtered};
use super::group_functions::GroupFunctions;
use super::group_run::Grouping;
use super::group_settings::GroupSettings;
use super::lookup::fail;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn grouping(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let pivot = call.name() == "PIVOTBY";
    let values_at = if pivot { 2 } else { 1 };
    let rows = match GroupData::read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let cols = if pivot {
        match GroupData::read(call, 1)? {
            Ok(d) => d,
            Err(e) => return Ok(e),
        }
    } else {
        GroupData {
            rows: rows.rows,
            columns: 0,
            values: Vec::new(),
        }
    };
    let values = match GroupData::read(call, values_at)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    if rows.rows != values.rows || (pivot && cols.rows != rows.rows) {
        return Ok(fail(call, values_at, "sizes_differ"));
    }
    if values.columns == 0 {
        return Ok(fail(call, values_at, "missing_group_values"));
    }
    let functions = match GroupFunctions::read(call, values_at + 1)? {
        Ok(f) => f,
        Err(e) => return Ok(e),
    };
    let settings = match GroupSettings::read(call, &rows, &cols, &values, &functions, pivot)? {
        Ok(s) => s,
        Err(e) => return Ok(e),
    };
    let filter_at = if pivot { 9 } else { 6 };
    let mut keep = match filtered(call, filter_at, rows.rows)? {
        Ok(k) => k,
        Err(e) => return Ok(e),
    };
    keep.retain(|&r| r >= settings.first);
    if keep.is_empty() {
        return Ok(call.fail(ErrorKind::Value, "no_grouping_data").into());
    }
    let row_axis = match GroupAxis::new(
        call,
        &rows,
        &keep,
        0,
        settings.row_depth,
        settings.row_sort.clone(),
        settings.table,
    ) {
        Ok(a) => a,
        Err(e) => return Ok(e),
    };
    let col_axis = if pivot {
        match GroupAxis::new(
            call,
            &cols,
            &keep,
            1,
            settings.col_depth,
            settings.col_sort.clone(),
            false,
        ) {
            Ok(a) => a,
            Err(e) => return Ok(e),
        }
    } else {
        GroupAxis::total(rows.rows, keep)
    };
    let run = Grouping::new(
        call.teller(),
        row_axis,
        col_axis,
        rows,
        cols,
        values,
        functions,
        settings,
        pivot,
    )?;
    call.drive(Box::new(run))
}
