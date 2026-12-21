//! Captured rectangular output layout; calculation stays in group_run.
use super::group_data::GroupData;
use super::group_run::Grouping;
use crate::array::Array;
use crate::{EngineError, Slot, Value};

/// The output laid out before it becomes an Array, so each element is stored once.
pub(super) struct Cells {
    columns: usize,
    values: Vec<Value>,
}

impl Cells {
    pub(super) fn set(&mut self, row: usize, column: usize, value: Value) -> Result<(), EngineError> {
        if column >= self.columns {
            return Err(EngineError::OutOfRange);
        }
        let at = self
            .values
            .get_mut(row * self.columns + column)
            .ok_or(EngineError::OutOfRange)?;
        *at = value;
        Ok(())
    }
}

impl Grouping {
    pub(super) fn used_values(&self) -> usize {
        // Excel uses the first value field when a vector of aggregators is supplied.
        if self.functions.functions.len() > 1 {
            1
        } else {
            self.values.columns
        }
    }

    pub(super) fn vertical(&self) -> bool {
        self.functions.vertical && self.functions.functions.len() > 1
    }

    pub(super) fn horizontal(&self) -> bool {
        !self.vertical() && self.functions.functions.len() > 1
    }

    pub(super) fn body_heading(&self) -> bool {
        self.vertical() && self.settings.show && self.values.columns > 1
    }

    pub(super) fn headers(&self) -> usize {
        let caption = usize::from(self.pivot && self.settings.show);
        let bottom = usize::from(self.settings.show && !self.body_heading());
        if self.pivot {
            self.col.width + caption + bottom + usize::from(self.horizontal())
        } else {
            usize::from(self.settings.show) + usize::from(self.horizontal())
        }
    }

    pub(super) fn key_columns(&self) -> usize {
        self.row.width + usize::from(self.vertical()) + usize::from(self.body_heading())
    }

    pub(super) fn check_shape(&self, rows: usize, cols: usize) -> Result<Array, EngineError> {
        let count = self.functions.functions.len();
        let vertical = self.functions.vertical && count > 1;
        Array::new(
            self.headers()
                .saturating_add(rows.saturating_mul(if vertical { count } else { 1 })),
            self.key_columns()
                .saturating_add(cols.saturating_mul(self.used_values()).saturating_mul(if vertical {
                    1
                } else {
                    count
                })),
        )
    }

    pub(super) fn heading(&self, data: &GroupData, column: usize, generated: &str) -> Value {
        let column = column % data.columns;
        if self.settings.first == 1 {
            data.get(0, column).clone()
        } else {
            Value::text(&format!("{generated} {}", column + 1))
        }
    }

    pub(super) fn output(&self) -> Result<Value, EngineError> {
        let rows = self.row.ordered(|r, index| {
            let (v, f) = self.measure(index);
            if self.pivot && self.col.depth == 0 {
                Value::Empty
            } else {
                self.answer(r, 0, v, f)
            }
        });
        let cols = if self.pivot {
            self.col.ordered(|c, index| {
                let (v, f) = self.measure(index);
                self.answer(0, c, v, f)
            })
        } else {
            vec![0]
        };
        let shape = self.check_shape(rows.len(), cols.len())?;
        // Excel uses empty Text for structural blanks, distinct from an Empty group key.
        let mut out = Cells {
            columns: shape.columns(),
            values: vec![Value::text(""); shape.rows() * shape.columns()],
        };
        let count = self.functions.functions.len();
        let vertical = self.vertical();
        let values = self.used_values();
        let across = if vertical { values } else { values * count };
        let top = self.headers();
        let left = self.key_columns();
        self.write_headers(&mut out, &cols, across)?;
        for (ri, &r) in rows.iter().enumerate() {
            for f in 0..if vertical { count } else { 1 } {
                let rr = top + ri * if vertical { count } else { 1 } + f;
                for c in 0..self.row.width {
                    out.set(rr, c, self.row.label(r, c))?;
                }
                if vertical {
                    out.set(rr, self.row.width, Value::text(&self.functions.functions[f].name))?;
                }
                if self.body_heading() {
                    out.set(rr, self.row.width + 1, self.heading(&self.values, f, "Value"))?;
                }
                for (ci, &c) in cols.iter().enumerate() {
                    for v in 0..values {
                        for ff in 0..if vertical { 1 } else { count } {
                            let function = if vertical { f } else { ff };
                            let value = self.answer(r, c, v, function);
                            out.set(
                                rr,
                                left + ci * across + v * if vertical { 1 } else { count } + ff,
                                value,
                            )?;
                        }
                    }
                }
            }
        }
        let mut array = shape;
        // Every element is set once into an empty Array: an overwrite would recount its depth.
        for (at, value) in out.values.into_iter().enumerate() {
            array.set(at / out.columns, at % out.columns, Slot::new(value))?;
        }
        Ok(array.into())
    }
}
