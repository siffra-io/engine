//! R209: INDEX, position, dimensions and reference metadata.
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::read::Place;
use crate::value::{Literal, Value};

pub(crate) fn setting(call: &mut Call<'_, '_>, index: usize, default: f64) -> Result<Result<f64, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(match value {
        Value::Literal(Literal::Number(n)) => Ok(n.trunc()),
        Value::Empty => Ok(0.),
        Value::Error(_) => Err(value),
        _ => Err(call
            .fail(ErrorKind::Value, "expected_number")
            .argument(index as u32 + 1)
            .received(&value)
            .into()),
    })
}

pub(crate) fn index(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let row = match setting(call, 1, 0.)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let column = match setting(call, 2, if call.len() > 2 { 0. } else { 1. })? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if let Some(place) = call.reference(0)? {
        let view = match call.reference_view(place) {
            Ok(view) => view,
            Err(error) => return Ok(error),
        };
        let (rows, columns) = (view.rows(), view.columns());
        if call.len() < 3 && rows > 1 && columns > 1 {
            return Ok(call.fail(ErrorKind::Ref, "index_column_required").into());
        }
        let (row, column) = if call.len() < 3 && rows == 1 {
            (1., row)
        } else {
            (row, column)
        };
        if row < 0. || column < 0. || row > f64::from(rows) || column > f64::from(columns) {
            return Ok(call.fail(ErrorKind::Ref, "index_out_of_bounds").into());
        }
        let axis = |n: f64, size: u32| {
            if n == 0. {
                (0, size - 1)
            } else {
                (n as u32 - 1, n as u32 - 1)
            }
        };
        return call.return_reference(view.select(axis(row, rows), axis(column, columns)));
    }
    let positions = match call.positions(0)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let (rows, columns) = (positions.rows(), positions.columns());
    let column = if call.len() < 3 && rows > 1 && !positions.is_list() {
        0.
    } else {
        column
    };
    let (row, column) = if call.len() < 3 && rows == 1 {
        (1., row)
    } else {
        (row, column)
    };
    if row < 0. || column < 0. || row > rows as f64 || column > columns as f64 || rows == 0 || columns == 0 {
        return Ok(call.fail(ErrorKind::Ref, "index_out_of_bounds").into());
    }
    if row == 0. && column == 0. {
        return call.value(0);
    }
    if row == 0. {
        return positions.column(column as usize - 1);
    }
    if column == 0. {
        if positions.is_list() {
            return crate::list::List::from_slots([crate::slot::Slot::new(positions.get(row as usize - 1, 0)?)])
                .map(Value::from);
        }
        return positions.row(row as usize - 1);
    }
    positions.get(row as usize - 1, column as usize - 1)
}

pub(crate) fn position(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let row = call.name() == "ROW";
    if call.is_empty() {
        return Ok(match call.eval.ctx.at.path.last() {
            Some(crate::address::Step::Cell(r, c)) => Value::number(f64::from(if row { *r } else { *c }) + 1.),
            _ => call.fail(ErrorKind::Value, "needs_grid_cell").into(),
        });
    }
    let Some(place) = call.reference(0)? else {
        if let Some(error) = call.reference_argument_error(0)? {
            return Ok(error);
        }
        return Ok(call.fail(ErrorKind::Value, "expected_reference").into());
    };
    call.eval.track_metadata(&place);
    let view = match call.reference_view(place) {
        Ok(v) => v,
        Err(error) => return Ok(error),
    };
    let first = if row {
        view.area.rows.0
    } else {
        // A field's column is where it stands in its Table; a range of
        // fields starts at its leftmost one (R235).
        let field = match view.part {
            Some(crate::formula::RangePart::Rows(..)) => Some(view.area.columns.0),
            Some(crate::formula::RangePart::Fields(..) | crate::formula::RangePart::List(..)) => {
                view.fields.first().map(|field| field.0)
            }
            _ => None,
        };
        if let Some(field) = field {
            match call.eval.doc.walk(&view.container) {
                Ok(crate::read::Here::Value(Value::Table(t))) => {
                    t.fields().iter().position(|f| f.id.0 == field).unwrap_or(0) as u32
                }
                _ => 0,
            }
        } else {
            view.area.columns.0
        }
    };
    let length = if row { view.rows() } else { view.columns() };
    if length == 1 {
        return Ok(Value::number(f64::from(first) + 1.));
    }
    // R236: a list's fields needn't stand side by side, so each answers
    // where it stands in its Table.
    let listed = match (&view.part, call.eval.doc.walk(&view.container)) {
        (Some(crate::formula::RangePart::List(..)), Ok(crate::read::Here::Value(Value::Table(t)))) if !row => view
            .fields
            .iter()
            .map(|field| t.fields().iter().position(|f| f.id == *field).map(|at| at as u32))
            .collect::<Option<Vec<u32>>>(),
        _ => None,
    };
    let mut array = crate::array::Array::new(
        if row { length as usize } else { 1 },
        if row { 1 } else { length as usize },
    )?;
    for n in 0..length {
        array.set(
            if row { n as usize } else { 0 },
            if row { 0 } else { n as usize },
            crate::slot::Slot::new(Value::number(
                f64::from(listed.as_ref().map_or(first + n, |listed| listed[n as usize])) + 1.,
            )),
        )?;
    }
    Ok(array.into())
}

pub(crate) fn dimensions(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let row = call.name() == "ROWS";
    if let Some(place) = call.reference(0)? {
        call.eval.track_metadata(&place);
        let view = match call.reference_view(place.clone()) {
            Ok(v) => v,
            Err(error) => {
                if error.error_kind() == Some(ErrorKind::Ref) {
                    let empty = match &place {
                        Place::Slot(at) => match call.eval.doc.walk(at) {
                            Ok(crate::read::Here::Value(Value::List(v))) if v.is_empty() => {
                                Some(if row { 0. } else { 1. })
                            }
                            Ok(crate::read::Here::Value(Value::Array(v))) if v.rows() == 0 || v.columns() == 0 => {
                                Some(if row { v.rows() as f64 } else { v.columns() as f64 })
                            }
                            _ => None,
                        },
                        Place::Range(at, crate::formula::RangePart::Rows(_, None), _) => match call.eval.doc.walk(at) {
                            Ok(crate::read::Here::Value(Value::Table(v))) if v.row_count() == 0 => {
                                Some(if row { 0. } else { 1. })
                            }
                            _ => None,
                        },
                        Place::Range(
                            at,
                            part @ (crate::formula::RangePart::Fields(_, _, None)
                            | crate::formula::RangePart::List(_, None)),
                            _,
                        ) => match call.eval.doc.walk(at) {
                            Ok(crate::read::Here::Value(Value::Table(v))) if v.row_count() == 0 => {
                                let fields = v.covered(part).map_or(1, |fields| fields.len());
                                Some(if row { 0. } else { fields as f64 })
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(count) = empty {
                        return Ok(Value::number(count));
                    }
                }
                return Ok(error);
            }
        };
        return Ok(Value::number(f64::from(if row { view.rows() } else { view.columns() })));
    }
    let value = call.value(0)?;
    Ok(match value {
        Value::List(v) => Value::number(if row { v.len() as f64 } else { 1. }),
        Value::Array(v) => Value::number(if row { v.rows() as f64 } else { v.columns() as f64 }),
        Value::Error(_) => value,
        _ => call
            .fail(ErrorKind::Value, "expected_reference_or_iterable")
            .received(&value)
            .into(),
    })
}

pub(crate) fn areas(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    if call.inspect(0)?.is_reference() {
        Ok(Value::number(1.))
    } else if let Some(error) = call.reference_argument_error(0)? {
        Ok(error)
    } else {
        Ok(call.fail(ErrorKind::Value, "expected_reference").into())
    }
}

pub(crate) fn formula_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let place = call.reference(0)?;
    if place.is_none()
        && let Some(error) = call.reference_argument_error(0)?
    {
        return Ok(error);
    }
    if let Some(place) = &place {
        call.eval.track_metadata(place);
    }
    if let Some(Place::Slot(at)) = place {
        return printed(call, &at);
    }
    if let Some(place) = place {
        let view = match call.reference_view(place) {
            Ok(view) => view,
            Err(error) => return Ok(error),
        };
        if view.rows() == 1
            && view.columns() == 1
            && let Place::Slot(at) = view.whole()
        {
            return printed(call, &at);
        }
        // Refuse a result too large to hold before reading any cell, as
        // Array::new would after (R20, R90): A:Z must not walk 26M cells.
        let (rows, columns) = (view.rows() as usize, view.columns() as usize);
        if !crate::array::Array::fits(rows, columns) {
            return Err(EngineError::OutOfRange);
        }
        let none: Value = call.fail(ErrorKind::NotAvailable, "no_formula").into();
        let mut values = Vec::with_capacity(rows * columns);
        for row in 0..view.rows() {
            for column in 0..view.columns() {
                let value = match view.select((row, row), (column, column)) {
                    Place::Slot(at) if call.eval.doc.formula_at(&at).is_some() => printed(call, &at)?,
                    _ => none.clone(),
                };
                values.push(value);
            }
        }
        if matches!(
            view.part,
            Some(crate::formula::RangePart::Items(..) | crate::formula::RangePart::Rows(..))
        ) {
            return crate::list::List::from_slots(values.into_iter().map(crate::slot::Slot::new)).map(Value::from);
        }
        return crate::ops::gather(values, rows, columns, false);
    }
    Ok(call.fail(ErrorKind::NotAvailable, "no_formula").into())
}

fn printed(call: &Call<'_, '_>, at: &crate::address::Address) -> Result<Value, EngineError> {
    if let Some(formula) = call.eval.doc.formula_at(at) {
        let mut text = String::from("=");
        call.eval
            .doc
            .printer(at, call.eval.functions)
            .node(formula.tree(), &mut text)?;
        return Ok(Value::text(&text));
    }
    Ok(call.fail(ErrorKind::NotAvailable, "no_formula").into())
}
