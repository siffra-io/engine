//! R240: what a change to a Table's rows costs, and how big its record is.
//! R239: the same with a calculated field, and what setting one costs, next to
//! a formula in each cell.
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
/// in another block; Total is `=[@Qty]*Rates!$A$1` in every row, or plain.
/// The third answer is the Rates block.
fn example(rows: usize, total: Total) -> (Engine, Address, BlockId) {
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
    let [
        crate::transaction::Made::Block(orders),
        crate::transaction::Made::Block(rates),
    ] = made[..]
    else {
        panic!("two blocks")
    };
    let at = place(orders);
    apply(&mut engine, total.set(&at, rows, "=[@Qty]*Rates!$A$1"));
    (engine, at, rates)
}

/// What Total holds.
#[derive(Clone, Copy, PartialEq)]
enum Total {
    Plain,
    /// A formula in each cell.
    Cells,
    /// A calculated field (R239).
    Calculated,
}

impl Total {
    fn name(self) -> &'static str {
        match self {
            Total::Plain => "no",
            Total::Cells => "in each cell",
            Total::Calculated => "calculated field",
        }
    }

    /// The operations that give every row this formula.
    fn set(self, table: &Address, rows: usize, text: &str) -> Vec<Operation> {
        match self {
            Total::Plain => Vec::new(),
            Total::Cells => (0..rows as u32)
                .map(|row| Operation::SetFormula {
                    at: table.clone().then(Step::Field(TOTAL, row)),
                    text: text.into(),
                })
                .collect(),
            Total::Calculated => vec![Operation::SetFieldFormula {
                table: table.clone(),
                field: TOTAL,
                text: Some(text.into()),
            }],
        }
    }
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

/// Applies, undoes and redoes the operations, and prints the row for them.
/// The document is as it was afterwards.
fn measure(engine: &mut Engine, label: &str, operations: &[Operation]) {
    let (mut applied, mut undone, mut redone, mut size) = (vec![], vec![], vec![], 0);
    for _ in 0..RUNS {
        let (changes, ms) = apply(engine, operations.to_vec());
        applied.push(ms);
        size = changes.record.len();
        let undo = Request::Undo(changes.record.clone());
        let (reply, ms) = send(engine, &undo);
        assert!(matches!(reply, Reply::Undo(Ok(_))));
        undone.push(ms);
        let (reply, ms) = send(engine, &Request::Redo(changes.record));
        assert!(matches!(reply, Reply::Redo(Ok(_))));
        redone.push(ms);
        send(engine, &undo);
    }
    println!(
        "| {label} | {:.1} | {:.1} | {:.1} | {size} |",
        median(applied),
        median(undone),
        median(redone)
    );
}

/// The file's size without results.
fn saved(engine: &mut Engine) -> usize {
    match send(engine, &Request::Save(false)).0 {
        Reply::Save(Ok(saved)) => saved.bytes.len(),
        other => panic!("{other:?}"),
    }
}

/// Setting and changing the formula of every row (R239), and a line inserted
/// in the Grid it reads.
fn formula_cases(rows: usize, total: Total) {
    let label = |what: &str| format!("{rows} | {} | {what}", total.name());
    let (mut engine, table, rates) = example(rows, Total::Plain);
    let set = total.set(&table, rows, "=[@Qty]*Rates!$A$1");
    measure(&mut engine, &label("set in an empty field"), &set);
    let typed = (0..rows as u32)
        .map(|row| Operation::SetValue {
            at: table.clone().then(Step::Field(TOTAL, row)),
            value: Value::number(f64::from(row) + 0.5),
        })
        .collect();
    let (typed, _) = apply(&mut engine, typed);
    measure(&mut engine, &label("set over typed values"), &set);
    send(&mut engine, &Request::Undo(typed.record));
    apply(&mut engine, set);
    let change = total.set(&table, rows, "=[@Qty]*Rates!$A$1+1");
    measure(&mut engine, &label("change the formula"), &change);
    let lines = Operation::InsertLines {
        block: rates,
        axis: crate::lines::Axis::Rows,
        at: 0,
        count: 3,
    };
    measure(&mut engine, &label("insert 3 lines in the Grid it reads"), &[lines]);
}

/// Runs the Table rows benchmark.
pub fn main() {
    println!("| Rows | Formulas | Operation | Apply ms | Undo ms | Redo ms | Record bytes |");
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    let mut files = Vec::new();
    for rows in [1_000usize, 10_000] {
        for total in [Total::Plain, Total::Cells, Total::Calculated] {
            let (mut engine, table, _) = example(rows, total);
            files.push((rows, total, saved(&mut engine)));
            for (name, operation) in cases(&table, rows) {
                measure(
                    &mut engine,
                    &format!("{rows} | {} | {name}", total.name()),
                    &[operation],
                );
            }
            if total != Total::Plain {
                formula_cases(rows, total);
            }
        }
    }
    println!();
    println!("| Rows | Formulas | File bytes |");
    println!("| --- | --- | --- |");
    for (rows, total, bytes) in files {
        println!("| {rows} | {} | {bytes} |", total.name());
    }
}
