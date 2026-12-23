//! R240: what a change to a Table's rows costs, and how big its record is.
//! See `benches/table_rows.rs`.

use std::time::Instant;

use crate::address::{Address, Step};
use crate::document::{BlockId, DATA, Document};
use crate::filters::{FilterOp, RowFilter};
use crate::grid::Grid;
use crate::slot::Slot;
use crate::table::{FieldId, Table};
use crate::transaction::{Operation, Transaction};
use crate::value::Value;
use crate::wire::engine::Engine;
use crate::wire::reply::{Changes, Reply, read_reply};
use crate::wire::request::{Request, write_request};

const RUNS: usize = 9;
const QTY: FieldId = FieldId(0);
const TOTAL: FieldId = FieldId(3);

fn clock() -> f64 {
    0.0
}

/// Sends a request through bytes and times the engine's part alone.
fn send(engine: &mut Engine, request: &Request) -> (Reply, f64) {
    let bytes = write_request(request, 1, engine.document().keys()).unwrap();
    let started = Instant::now();
    let answer = engine.answer(&bytes);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut keys = engine.document().keys().clone();
    (read_reply(&answer, &mut keys).unwrap().1, ms)
}

fn apply(engine: &mut Engine, operations: Vec<Operation>) -> (Changes, f64) {
    match send(engine, &Request::Apply(Transaction::new(operations))) {
        (Reply::Apply(Ok(changes)), ms) => (changes, ms),
        (other, _) => panic!("{other:?}"),
    }
}

/// Orders (Qty, Paid, Note, Total) with this many rows, and `=SUM(Orders[Total])`
/// in another block; with formulas, Total is `=[@Qty]*Rates!$A$1` in every row.
fn example(rows: usize, formulas: bool) -> (Engine, Address) {
    let mut doc = Document::new();
    let data = doc.keys.intern(DATA);
    let mut engine = Engine::over_for_bench(doc, crate::shapes::shaped(), clock);
    let mut table = Table::new(&["Qty", "Paid", "Note", "Total"]).unwrap();
    for row in 0..rows {
        let cells = vec![
            Slot::new(Value::number((row % 50) as f64)),
            Slot::new(Value::boolean(row % 3 != 0)),
            Slot::empty(),
            Slot::empty(),
        ];
        table.insert_row(row, cells).unwrap();
    }
    let (orders, rates) = (BlockId::made_by(0), BlockId::made_by(1));
    let place = |block: BlockId| Address::block(block).then(Step::Key(data));
    let name = |block: BlockId, name: &str| Operation::RenameBlock {
        block,
        name: name.into(),
    };
    let set = |block: BlockId, value: Value| Operation::SetProperty {
        at: place(block),
        slot: Slot::new(value),
    };
    let setup = vec![
        Operation::AddBlock,
        Operation::AddBlock,
        name(orders, "Orders"),
        name(rates, "Rates"),
        set(orders, table.into()),
        set(rates, Grid::new().into()),
        Operation::SetValue {
            at: place(rates).then(Step::Cell(0, 0)),
            value: Value::number(2.0),
        },
        Operation::SetFormula {
            at: place(rates).then(Step::Cell(4, 4)),
            text: "=SUM(Orders[Total])".into(),
        },
    ];
    let made = apply(&mut engine, setup).0.made;
    let crate::transaction::Made::Block(orders) = made[0] else {
        panic!("a block")
    };
    let at = place(orders);
    if formulas {
        let filled = (0..rows as u32).map(|row| Operation::SetFormula {
            at: at.clone().then(Step::Field(TOTAL, row)),
            text: "=[@Qty]*Rates!$A$1".into(),
        });
        apply(&mut engine, filled.collect());
    }
    (engine, at)
}

fn cases(table: &Address, rows: usize) -> Vec<(&'static str, Operation)> {
    let table = || table.clone();
    let row = || {
        vec![
            Slot::new(Value::number(7.0)),
            Slot::empty(),
            Slot::empty(),
            Slot::empty(),
        ]
    };
    let insert = |at: usize| Operation::InsertRows {
        table: table(),
        at,
        rows: vec![row()],
    };
    let delete = |at: usize, count: usize| Operation::DeleteRows {
        table: table(),
        at,
        count,
    };
    vec![
        ("insert 1 row at the end", insert(rows)),
        ("insert 1 row in the middle", insert(rows / 2)),
        ("delete 1 row in the middle", delete(rows / 2, 1)),
        ("delete half the rows", delete(0, rows / 2)),
        (
            "sort",
            Operation::SortRows {
                table: table(),
                field: QTY,
                descending: true,
            },
        ),
        (
            "reverse the rows",
            Operation::ReorderRows {
                table: table(),
                order: (0..rows).rev().collect(),
            },
        ),
        (
            "set a filter",
            Operation::SetFilters {
                table: table(),
                filters: vec![RowFilter {
                    field: QTY,
                    op: FilterOp::More,
                    value: Value::number(20.0),
                }],
            },
        ),
    ]
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

/// Runs the Table rows benchmark.
pub fn main() {
    println!("| Rows | Formulas | Operation | Apply ms | Undo ms | Redo ms | Record bytes |");
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for rows in [1_000usize, 10_000] {
        for formulas in [false, true] {
            let (mut engine, table) = example(rows, formulas);
            for (name, operation) in cases(&table, rows) {
                let (mut applied, mut undone, mut redone, mut size) = (vec![], vec![], vec![], 0);
                for _ in 0..RUNS {
                    let (changes, ms) = apply(&mut engine, vec![operation.clone()]);
                    applied.push(ms);
                    size = changes.record.len();
                    let undo = Request::Undo(changes.record.clone());
                    let (reply, ms) = send(&mut engine, &undo);
                    assert!(matches!(reply, Reply::Undo(Ok(_))));
                    undone.push(ms);
                    let (reply, ms) = send(&mut engine, &Request::Redo(changes.record));
                    assert!(matches!(reply, Reply::Redo(Ok(_))));
                    redone.push(ms);
                    send(&mut engine, &undo);
                }
                println!(
                    "| {rows} | {} | {name} | {:.1} | {:.1} | {:.1} | {size} |",
                    if formulas { "yes" } else { "no" },
                    median(applied),
                    median(undone),
                    median(redone)
                );
            }
        }
    }
}
