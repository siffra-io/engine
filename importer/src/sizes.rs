//! Column widths and row heights (step 5). Grid's lines are taller and
//! wider than Excel's (a 32 px row and a 112 px column against Excel's
//! 20 px and 64 px), so a size is scaled by the same ratio as the sheet's
//! default, and put on Grid's 8 px grid. A sheet's default size is Grid's
//! default. Where each block sits on the board follows the scaled sizes too,
//! so wide columns never push one block over the next.

use crate::parts::SheetParts;

pub const COLUMN: f64 = 112.0;
pub const ROW: f64 = 32.0;
const MIN_COLUMN: f64 = 32.0;
const MIN_ROW: f64 = 16.0;

/// A column width as Excel's file stores it (characters of the default
/// font, padding included), in px: 9.140625 is Excel's 64 px default.
fn column_px(width: f64) -> f64 {
    (width * 7.0 + 0.49).trunc()
}

/// Excel's row height, in points, in px.
fn row_px(points: f64) -> f64 {
    points * 4.0 / 3.0
}

fn on_grid(px: f64, min: f64) -> f64 {
    ((px / 8.0).round() * 8.0).max(min)
}

/// One sheet's line sizes in Grid px.
#[derive(Clone, Debug, Default)]
pub struct Sizes {
    /// Columns whose size isn't the default: first, last, px. Sorted.
    columns: Vec<(u32, u32, f64)>,
    /// Rows whose size isn't the default, and the sum of the differences up
    /// to and including each. Sorted.
    rows: Vec<(u32, f64, f64)>,
}

impl Sizes {
    pub fn of(parts: &SheetParts) -> Sizes {
        let default_column = column_px(parts.default_column.unwrap_or(9.140625));
        let default_row = row_px(parts.default_row.unwrap_or(15.0));
        let mut columns: Vec<(u32, u32, f64)> = parts
            .columns
            .iter()
            .filter_map(|c| {
                let width = c.width?;
                let px = on_grid(column_px(width) * COLUMN / default_column, MIN_COLUMN);
                (px != COLUMN).then_some((c.first, c.last, px))
            })
            .collect();
        columns.sort_by_key(|c| c.0);
        let mut rows = Vec::new();
        let mut sum = 0.0;
        let mut custom: Vec<(u32, f64)> = parts
            .rows
            .iter()
            .filter_map(|r| {
                let px = on_grid(row_px(r.height?) * ROW / default_row, MIN_ROW);
                (px != ROW).then_some((r.row, px))
            })
            .collect();
        custom.sort_by_key(|r| r.0);
        for (row, px) in custom {
            sum += px - ROW;
            rows.push((row, px, sum));
        }
        Sizes { columns, rows }
    }

    pub fn column(&self, c: u32) -> f64 {
        self.columns
            .iter()
            .find(|&&(a, b, _)| a <= c && c <= b)
            .map_or(COLUMN, |&(_, _, px)| px)
    }

    pub fn row(&self, r: u32) -> f64 {
        match self.rows.binary_search_by_key(&r, |&(row, _, _)| row) {
            Ok(at) => self.rows[at].1,
            Err(_) => ROW,
        }
    }

    /// Where column `c` starts, in px from the sheet's left.
    pub fn x(&self, c: u32) -> f64 {
        let mut x = f64::from(c) * COLUMN;
        for &(a, b, px) in &self.columns {
            if a >= c {
                break;
            }
            let n = f64::from(b.min(c - 1) - a + 1);
            x += n * (px - COLUMN);
        }
        x
    }

    /// Where row `r` starts, in px from the sheet's top.
    pub fn y(&self, r: u32) -> f64 {
        let before = self.rows.partition_point(|&(row, _, _)| row < r);
        f64::from(r) * ROW + before.checked_sub(1).map_or(0.0, |i| self.rows[i].2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::{Columns, Row};

    #[test]
    fn sizes_scale_from_excels_default() {
        let parts = SheetParts {
            columns: vec![Columns {
                first: 1,
                last: 2,
                width: Some(17.0),
                hidden: false,
            }],
            rows: vec![Row {
                row: 3,
                height: Some(30.0),
                hidden: false,
            }],
            ..SheetParts::default()
        };
        let s = Sizes::of(&parts);
        // 17 is 119 px in Excel, against its 64 px default.
        assert_eq!(s.column(1), 208.0);
        assert_eq!(s.column(0), COLUMN);
        assert_eq!(s.x(3), COLUMN + 2.0 * 208.0);
        // 30 points is twice Excel's 15.
        assert_eq!(s.row(3), 64.0);
        assert_eq!(s.y(4), 3.0 * ROW + 64.0);
        assert_eq!(s.y(3), 3.0 * ROW);
    }
}
