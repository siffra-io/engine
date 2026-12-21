//! Builds an engine document from a `Book`, and the function table the
//! runner calculates with.

use crate::address::{Address, Step};
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::eval::Call;
use crate::eval_numbers::Numbers;
use crate::functions::{Definition, Functions};
use crate::grid::Grid;
use crate::slot::Slot;
use crate::value::Value;

use super::book::{Book, CellContent};

/// Every function the app knows by name (R59a), each made up here (R59) to
/// add the numbers its arguments cover. Values then move through chains the
/// way real functions' do, and what is measured is the graph and the reads,
/// not the stub copying a whole range into its result.
pub(crate) fn functions() -> Functions {
    let mut functions = Functions::new();
    for &(name, min, max, params) in crate::shapes::SHAPES {
        let definition = Definition {
            min,
            max,
            // Every argument lazy: `add_up` reads ranges through their
            // summaries instead of having each one copied into an Array
            // first. A reference parameter stays one.
            params: if params.is_empty() {
                vec![crate::shapes::param('L')]
            } else {
                params
                    .chars()
                    .map(|c| crate::shapes::param(if c == 'R' { c } else { 'L' }))
                    .collect()
            },
            body: Some(add_up),
            ..Definition::default()
        };
        let _ = functions.define(name, definition);
    }
    functions
}

fn add_up(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut total = 0.0;
    for index in 0..call.len() {
        if call.is_omitted(index) {
            continue;
        }
        call.summaries(
            index,
            &mut |numbers| match numbers {
                Numbers::Run(run) => total += run.iter().sum::<f64>(),
                Numbers::Summary(summary) => total += summary.sum,
            },
            &mut |_| {},
        )?;
    }
    Ok(Value::number(total))
}

/// A loaded book: the document, its blocks in book order, and how many
/// formulas didn't compile (by error, with one example).
pub(crate) struct LoadedBook {
    pub(crate) doc: Document,
    pub(crate) blocks: Vec<BlockId>,
    pub(crate) refused: Vec<(String, String)>,
}

pub(crate) fn grid_of(block: BlockId, doc: &mut Document) -> Address {
    let data = doc.keys.intern(DATA);
    Address::block(block).then(Step::Key(data))
}

/// Writes the book into a new document. Nothing is filed or calculated:
/// the first recalculation does that (load).
pub(crate) fn load(book: &Book, functions: &Functions) -> LoadedBook {
    let mut doc = Document::new();
    let mut blocks = Vec::new();
    let mut refused = Vec::new();
    for block in &book.blocks {
        let id = doc.add_block();
        if let Err(error) = doc.set_block_name(id, &block.name) {
            refused.push((format!("name {error:?}"), block.name.clone()));
        }
        let grid = grid_of(id, &mut doc);
        doc.set_slot(&grid, Slot::new(Grid::new().into()))
            .expect("a new block takes a Grid");
        blocks.push(id);
    }
    for (block, &id) in book.blocks.iter().zip(&blocks) {
        let grid = grid_of(id, &mut doc);
        for (row, column, content) in &block.cells {
            let at = grid.clone().then(Step::Cell(*row, *column));
            let slot = match content {
                CellContent::Number(n) => Slot::new(Value::number(*n)),
                CellContent::Boolean(b) => Slot::new(Value::boolean(*b)),
                CellContent::Text(t) | CellContent::Error(t) => Slot::new(Value::text(t)),
                CellContent::Formula(text) => match doc.compile(text, &at, functions) {
                    Ok(formula) => Slot::from(formula),
                    Err(error) => {
                        refused.push((format!("{error:?}"), text.clone()));
                        continue;
                    }
                },
            };
            if let Err(error) = doc.set_slot(&at, slot) {
                refused.push((format!("{error:?}"), format!("{} {row} {column}", block.name)));
            }
        }
    }
    LoadedBook { doc, blocks, refused }
}
