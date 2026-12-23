//! Siffra's document and calculation engine.
//!
//! The engine owns a workbook: sheets of blocks (Grids, Tables, Lists and
//! other values), names, styles, validation rules and comments, and the
//! formulas that tie them together. It recalculates what changed, keeps undo
//! records, and reads and writes `.grid` files. It doesn't format or draw
//! anything: it speaks machine data, and the app turns that into UI.
//!
//! The app talks to it in bytes ([`wire`], R110–R113): a request goes in, one
//! answer comes out, and the engine never sends anything unasked. In the
//! browser it runs as WebAssembly in a Web Worker through the exports in
//! [`entry`]; natively, [`Engine::answer`] takes the same bytes.
//!
//! Every rule the code follows is numbered in `SPEC.md` (P for principles, R
//! for rules), and comments cite those numbers. Functions that aren't built
//! yet return their first argument (R59a).
//!
//! No global state (R131): no statics, no thread locals. Everything lives in a
//! `Document` or in a value.

// P4: an item is public only when the root exports it; everything else is
// `pub(crate)` or less, and `p4_every_public_export_is_used_outside` checks
// the exports.
#![deny(unreachable_pub)]
#![deny(missing_docs)]

mod calc;
use calc::{calc_marks, calc_order, calc_shift, calc_slice, recalc_context};
mod document;
use document::{
    comments, content, copy, copy_block, error, field_formulas, fill, fill_series, fill_text, filters, kinds, limits,
    locks, named_styles, names, new_ids, new_ids_in_values, record, sort, table_rows, transaction,
};
pub mod entry;
mod file;
mod formulas;
use formulas::{
    calendar, conditions, day_count, eval, eval_local, eval_machine, eval_numbers, eval_pause, eval_reference,
    format_host, formula, formula_functions, formula_printer, formulas_as_text, functions, inspect, ops, parse,
    parse_local, shapes,
};
mod graph;
mod grid;
use grid::{grid_lag, line_validations, lines, slice, summary};
mod references;
use references::{
    address, lookup, lookup_index, move_refs, positions, reach, read, read_ranges, reference_reads, reference_view,
    shift,
};
// The scaling runner (`benches/scaling.rs`), local only.
#[cfg(feature = "bench")]
pub mod scaling;
#[cfg(feature = "bench")]
pub use shapes::shaped_for_bench;
mod styles;
use styles::{check, rule_shift, validations};
mod value;
use value::{array, case, depth_count, digest, fast_hash, list, object, same, shared, slot, table};
pub mod wire;

#[cfg(test)]
mod tests;

pub use address::{Address, Keys, Reference, Step};
pub use document::Document;
#[cfg(feature = "bench")]
pub use document::table_rows_bench::main as table_rows_bench;
pub use error::{EngineError, Question};
pub use eval::Call;
pub use eval_numbers::Numbers;
// The overwrite benchmark builds Arrays and Lists directly.
#[cfg(feature = "bench")]
pub use file::bench::main as file_bench;
pub use file::{OpenInfo, Saved, dump};
pub use fill::FillTo;
pub use fill_series::FillMode;
pub use functions::{Definition, Functions, Param, Takes};
pub use grid::{Grid, Removed};
pub use kinds::{CommandKind, EngineErrorKind, ErrorKind, LiteralKind, ValueKind};
pub use lines::{Axis, LineShift};
pub use locks::Access;
pub use lookup::{Found, Matching, Order};
pub use positions::{Positional, Track};
pub use recalc_context::RecalcContext;
pub use slice::Shape;
pub use slot::Slot;
pub use summary::Summary;
pub use value::{Literal, Value};
pub use wire::engine::Engine;
pub use wire::print::print;
pub use wire::reply::Reply;
pub use wire::request::{Asked, Request, WindowAsk};
pub use wire::window::Window;
#[cfg(all(feature = "bench", not(test)))]
pub use {array::Array, list::List};

// Crate-only: the rule tests in `src/tests/` read these from the root.
#[cfg(test)]
pub(crate) use {
    address::{KeyId, Root},
    array::Array,
    calc::{Budget, Computed, Recalculated},
    comments::CommentId,
    document::{BlockId, SheetId},
    fill_series::{civil, days_from_civil},
    formula::{Bracket, CellRef, Coord, Extent, Formula, FormulaRef, Node, Prefix, RangePart, RefStep, Target},
    formula_printer::number_text,
    functions::Timing,
    lines::{Shifted, SpanShifted},
    list::List,
    names::{NameId, Named},
    object::Object,
    reach::Reached,
    record::Record,
    slot::{Input, StyleId, ValidationId},
    styles::{LookParts, NamedStyleId, PartKind, format_sections},
    table::{FieldId, Table, TableRow},
    transaction::{Applied, BlockCopy, Made, Operation, Transaction},
    value::ErrorValue,
    wire::answer::Answer,
    wire::reply::Changes,
    wire::request::FindAsk,
    wire::window::Drawn,
};
