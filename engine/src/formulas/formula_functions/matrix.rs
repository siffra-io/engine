//! Matrix calculations over strictly numeric, contained values.
use super::aggregate::invalid;
use super::numeric::{finish, number};
use super::pivoted_lu::{LuFailure, PivotedLu};
use super::reshape_data::read;
use crate::array::Array;
use crate::positions::Positional;
use crate::{Call, EngineError, ErrorKind, Literal, Slot, Value};

fn values(call: &Call<'_, '_>, data: &Positional<'_>, index: usize) -> Result<Result<Vec<f64>, Value>, EngineError> {
    let mut values = Vec::with_capacity(data.rows() * data.columns());
    for row in 0..data.rows() {
        for col in 0..data.columns() {
            match data.get(row, col)? {
                Value::Literal(Literal::Number(n)) if n.is_finite() => values.push(n),
                value => return Ok(Err(invalid(call, value, index))),
            }
        }
    }
    Ok(Ok(values))
}

pub(crate) fn munit(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    let size = match number(call, &value, 0) {
        Ok(n) if n >= 1.0 => n.trunc() as usize,
        Ok(_) => {
            return Ok(call
                .fail(ErrorKind::Value, "nonpositive_matrix_dimension")
                .argument(1)
                .into());
        }
        Err(error) => return Ok(error),
    };
    let mut matrix = Array::new(size, size)?;
    for row in 0..size {
        for col in 0..size {
            matrix.set(row, col, Slot::new(Value::number(f64::from(row == col))))?;
        }
    }
    Ok(matrix.into())
}

pub(crate) fn mmult(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let left = match read(call, 0)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let right = match read(call, 1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    if left.is_empty() || right.is_empty() || left.columns() != right.rows() {
        return Ok(call.fail(ErrorKind::Value, "matrix_dimensions_do_not_align").into());
    }
    let (rows, inner, cols) = (left.rows(), left.columns(), right.columns());
    let mut result = Array::new(rows, cols)?;
    let a = match values(call, &left, 0)? {
        Ok(a) => a,
        Err(error) => return Ok(error),
    };
    let b = match values(call, &right, 1)? {
        Ok(b) => b,
        Err(error) => return Ok(error),
    };
    let mut output_row = vec![0.0; cols];
    for (row, input) in a.chunks_exact(inner).enumerate() {
        output_row.fill(0.0);
        for (&factor, other) in input.iter().zip(b.chunks_exact(cols)) {
            if factor != 0.0 {
                for (output, &value) in output_row.iter_mut().zip(other) {
                    *output += factor * value;
                }
            }
        }
        for (col, &value) in output_row.iter().enumerate() {
            if !value.is_finite() {
                return Ok(finish(call, value));
            }
            result.set(row, col, Slot::new(finish(call, value)))?;
        }
    }
    Ok(result.into())
}

pub(crate) fn factor_matrix(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let size = data.rows();
    if size == 0 || size != data.columns() {
        return Ok(call
            .fail(ErrorKind::Value, "expected_nonempty_square_matrix")
            .argument(1)
            .into());
    }
    let a = match values(call, &data, 0)? {
        Ok(a) => a,
        Err(error) => return Ok(error),
    };
    let determinant = call.name() == "MDETERM";
    let lu = match PivotedLu::factor(a, size) {
        Ok(lu) => lu,
        Err(LuFailure::Singular) if determinant => return Ok(Value::number(0.0)),
        Err(LuFailure::Singular) => return Ok(call.fail(ErrorKind::Num, "singular_matrix").argument(1).into()),
        Err(LuFailure::NonFinite) => return Ok(finish(call, f64::NAN)),
    };
    if determinant {
        return Ok(finish(call, lu.determinant()));
    }
    let mut inverse = Array::new(size, size)?;
    let mut rhs = vec![0.0; size];
    let mut solution = vec![0.0; size];
    for col in 0..size {
        rhs[col] = 1.0;
        lu.solve(&rhs, &mut solution);
        rhs[col] = 0.0;
        for (row, &value) in solution.iter().enumerate() {
            if !value.is_finite() {
                return Ok(finish(call, value));
            }
            inverse.set(row, col, Slot::new(finish(call, value)))?;
        }
    }
    Ok(inverse.into())
}
