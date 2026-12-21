//! Array formulas over several cells (Ctrl+Shift+Enter, `{=...}`). Excel
//! keeps the formula in the top-left cell and shows one value of its answer
//! in each cell of the range. Grid shows a whole answer in one cell, so each
//! cell of the range gets `INDEX(formula, row, column)`: the same values,
//! each one live. calamine doesn't say which formulas are array formulas,
//! so their ranges are read from the sheet parts (`parts.rs`).

use crate::regions::Box2;

/// The formula for one cell of an array formula's range.
pub fn one_cell(formula: &str, area: &Box2, row: u32, column: u32) -> String {
    format!(
        "INDEX({formula},{},{})",
        row - area.rows.0 + 1,
        column - area.columns.0 + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_one_cell() {
        let area = Box2 {
            rows: (1, 2),
            columns: (1, 2),
        };
        assert_eq!(
            one_cell("TRANSPOSE(A1:B2)", &area, 2, 1),
            "INDEX(TRANSPOSE(A1:B2),2,1)"
        );
    }
}
