//! R185: LAMBDA work on the engine's own stack. Manual and local only:
//! `cargo bench --features bench --bench lambda` (or `cargo bench --features bench --bench
//! lambda` in `engine/`). It never runs in `cargo test` or CI.
//!
//! - shallow calls: 10,000 cells, each `=LET(f,LAMBDA(x,x*2+1),f(An))`;
//! - MAP: one cell, `=SUM(MAP(A1:A10000,LAMBDA(x,x*2)))`;
//! - plain formulas: 10,000 cells, each `=IF(An>5,An*2,An+1)`, for normal
//!   work through the same paths;
//! - deep: one cell, a LAMBDA calling itself 10,000 deep.

use std::hint::black_box;
use std::time::Instant;

use siffra_engine::{Address, Document, Functions, Grid, Literal, Slot, Step, Value, shaped_for_bench};

const ROWS: u32 = 10_000;
const RUNS: usize = 15;

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

/// A sheet with A1:A10000 = 1..10000 and `formula(row)` in column B of
/// `rows` rows; the milliseconds a full calculation takes, and B1's result.
fn time(functions: &Functions, rows: u32, formula: &dyn Fn(u32) -> String) -> (f64, Value) {
    let mut doc = Document::new();
    let block = doc.add_block_for_bench();
    let data = doc.key_for_bench("data");
    let grid = Address::block(block).then(Step::Key(data));
    doc.set_slot_for_bench(&grid, Slot::new(Grid::new().into())).unwrap();
    let cell = |row: u32, column: u32| grid.clone().then(Step::Cell(row, column));
    for row in 0..ROWS {
        doc.set_slot_for_bench(&cell(row, 0), Slot::new(Value::number(f64::from(row + 1))))
            .unwrap();
    }
    for row in 0..rows {
        let at = cell(row, 1);
        let compiled = doc.compile_for_bench(&formula(row + 1), &at, functions).unwrap();
        doc.set_slot_for_bench(&at, Slot::from(compiled)).unwrap();
    }
    let started = Instant::now();
    doc.recalc_for_bench(functions);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let value = doc.result(&cell(0, 1)).unwrap().value.clone();
    black_box(doc);
    (ms, value)
}

fn shown(value: &Value) -> String {
    match value {
        Value::Literal(Literal::Number(n)) => format!("{n}"),
        Value::Error(error) => format!("{:?} ({})", error.kind, error.reason.as_ref().map_or("", |r| &r.code)),
        other => format!("{other:?}"),
    }
}

fn main() {
    let functions = shaped_for_bench();
    let cases: [(&str, u32, &dyn Fn(u32) -> String); 5] = [
        ("plain formulas, 10k", ROWS, &|row| {
            format!("=IF(A{row}>5,A{row}*2,A{row}+1)")
        }),
        ("shallow calls, 10k", ROWS, &|row| {
            format!("=LET(f,LAMBDA(x,x*2+1),f(A{row}))")
        }),
        ("MAP over 10k", 1, &|_| "=SUM(MAP(A1:A10000,LAMBDA(x,x*2)))".to_string()),
        ("self-call 250 deep", 1, &|_| {
            "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,250))".to_string()
        }),
        ("self-call 10k deep", 1, &|_| {
            "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,10000))".to_string()
        }),
    ];
    println!("LAMBDA work, full calculation, median of {RUNS} runs");
    println!(
        "{:<22}{:>10}{:>10}  result of the first cell",
        "", "median ms", "best ms"
    );
    // LAMBDA_CASE=n runs only case n, once (for instruction counts).
    let only: Option<usize> = std::env::var("LAMBDA_CASE").ok().and_then(|n| n.parse().ok());
    for (index, (name, rows, formula)) in cases.into_iter().enumerate() {
        if only.is_some_and(|n| n != index) {
            continue;
        }
        let mut times = Vec::new();
        let mut last = Value::Empty;
        for _ in 0..if only.is_some() { 1 } else { RUNS } {
            let (ms, value) = time(&functions, rows, formula);
            times.push(ms);
            last = value;
        }
        let best = times.iter().copied().fold(f64::INFINITY, f64::min);
        println!("{:<22}{:>10.2}{:>10.2}  {}", name, median(times), best, shown(&last));
    }
}
