//! Captured header rows and function labels, separate from aggregation.
use super::group_output::Cells;
use super::group_run::Grouping;
use super::text_convert::serialize;
use crate::{EngineError, ErrorKind, Value};

impl Grouping {
    pub(super) fn write_headers(&self, out: &mut Cells, cols: &[usize], across: usize) -> Result<(), EngineError> {
        let left = self.key_columns();
        let show = self.settings.show;
        if self.pivot {
            let start = usize::from(show);
            if show {
                out.set(0, left, self.column_caption())?;
            }
            for (ci, &c) in cols.iter().enumerate() {
                for level in 0..self.col.width {
                    for offset in 0..across {
                        out.set(start + level, left + ci * across + offset, self.col.label(c, level))?;
                    }
                }
            }
        }
        if self.horizontal() {
            let row = if self.pivot {
                self.col.width + usize::from(show)
            } else {
                0
            };
            for ci in 0..cols.len() {
                for (f, function) in self.functions.functions.iter().enumerate() {
                    out.set(row, left + ci * across + f, Value::text(&function.name))?;
                }
            }
        }
        if show {
            let row = self.headers() - 1;
            for c in 0..self.row.width {
                out.set(row, c, self.heading(&self.row_data, c, "Row Field"))?;
            }
            if !self.body_heading() {
                for ci in 0..cols.len() {
                    for offset in 0..across {
                        out.set(
                            row,
                            left + ci * across + offset,
                            self.heading(&self.values, offset, "Value"),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn column_caption(&self) -> Value {
        let mut fields = Vec::with_capacity(self.col.width);
        for c in 0..self.col.width {
            match serialize(&self.heading(&self.col_data, c, "Column Field"), false) {
                Ok(text) => fields.push(text),
                Err(code) => return self.teller().fail(ErrorKind::Value, code).into(),
            }
        }
        Value::text(&fields.join(", "))
    }
}
