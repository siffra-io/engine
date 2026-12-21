//! R209: trim positional Empty outer edges, keeping a reference.
use super::reference::setting;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::read::Place;
use crate::value::Value;

pub(crate) fn trimrange(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let row_mode = match setting(call, 1, 3.)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let column_mode = match setting(call, 2, 3.)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if !(0. ..=3.).contains(&row_mode) || !(0. ..=3.).contains(&column_mode) {
        return Ok(call.fail(ErrorKind::Value, "invalid_trim_mode").into());
    }
    let Some(place) = call.reference(0)? else {
        if let Some(error) = call.reference_argument_error(0)? {
            return Ok(error);
        }
        return Ok(call.fail(ErrorKind::Value, "expected_reference").into());
    };
    if row_mode == 0. && column_mode == 0. {
        return if call.eval.doc.inspect_place(place.clone()).is_reference() {
            call.return_reference(place)
        } else {
            Ok(call.fail(ErrorKind::Ref, "invalid_reference").into())
        };
    }
    let view = match call.reference_view(place) {
        Ok(v) => v,
        Err(error) => return Ok(error),
    };
    let whole = view.whole();
    call.eval.track(&whole);
    if call.eval.blocked(&whole) {
        return Ok(Value::error_at(ErrorKind::Calc, call.eval.ctx.at));
    }
    let (mut first_row, mut last_row, mut first_column, mut last_column) = (None, None, None, None);
    let mut visit = |row: u32, column: u32, value: &Value| {
        if !value.is_empty() {
            first_row = Some(first_row.map_or(row, |r: u32| r.min(row)));
            last_row = Some(last_row.map_or(row, |r: u32| r.max(row)));
            first_column = Some(first_column.map_or(column, |c: u32| c.min(column)));
            last_column = Some(last_column.map_or(column, |c: u32| c.max(column)));
        }
        Ok(())
    };
    match view.whole() {
        Place::Range(at, part, area) => {
            let _ = call.eval.doc.range_cells(&at, &part, area, &mut visit)?;
        }
        place => {
            visit(0, 0, &call.eval.place_value(place)?)?;
        }
    }
    let (Some(a), Some(b), Some(c), Some(d)) = (first_row, last_row, first_column, last_column) else {
        return Ok(call.fail(ErrorKind::Ref, "empty_trim_range").into());
    };
    let rows = (
        if row_mode as u32 & 1 != 0 { a } else { 0 },
        if row_mode as u32 & 2 != 0 { b } else { view.rows() - 1 },
    );
    let columns = (
        if column_mode as u32 & 1 != 0 { c } else { 0 },
        if column_mode as u32 & 2 != 0 {
            d
        } else {
            view.columns() - 1
        },
    );
    call.return_reference(view.select(rows, columns))
}
