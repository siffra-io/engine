//! R240: adding, removing, sorting, reordering and filtering a Table's rows,
//! at 1,000 and 10,000 rows, plain and with a formula in every row: the time
//! to apply, undo and redo each, and the size of its change record. The same
//! for a calculated field (R239), with setting and changing its formula next to
//! a formula in each cell, and the size of the file. Manual
//! and local only: `cargo bench --features bench --bench table_rows`. It never
//! runs in `cargo test` or CI.

fn main() {
    siffra_engine::table_rows_bench();
}
