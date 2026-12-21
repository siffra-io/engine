//! R186: a recalculation in 4 ms slices against the same run in one go.
//! Manual and local only: `cargo bench --features bench --bench sliced` (or `cargo bench
//! --features bench --bench sliced` in `engine/`). It never runs in
//! `cargo test` or CI.
//!
//! Each case times one run whole, then the same run in 4 ms slices: the
//! total, how many slices, and the longest one (how long a question could
//! wait). The cases: running totals (10,000 `=SUM($A$1:An)` after an edit
//! of A1), 10,000 plain `=An*2+1`, one `REDUCE` over 300,000 items, and one
//! LAMBDA calling itself 90,000 deep (one formula cut into many slices).

use std::time::Instant;

use siffra_engine::{Address, Document, Functions, Grid, Slot, Step, Value, shaped_for_bench};

const SLICE: f64 = 4.0;
const RUNS: usize = 7;

fn clock() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

struct Case {
    name: &'static str,
    rows: u32,
    formula: fn(u32) -> String,
    /// An edit of A1 before the timed run, so it recalculates what reads A1.
    edit: bool,
}

/// One run: (total ms, slices, longest slice ms).
fn run(functions: &Functions, case: &Case, slice: Option<f64>) -> (f64, usize, f64) {
    let mut doc = Document::new();
    let block = doc.add_block_for_bench();
    let data = doc.key_for_bench("data");
    let grid = Address::block(block).then(Step::Key(data));
    doc.set_slot_for_bench(&grid, Slot::new(Grid::new().into())).unwrap();
    let cell = |row: u32, column: u32| grid.clone().then(Step::Cell(row, column));
    for row in 0..case.rows.max(1) {
        doc.set_slot_for_bench(&cell(row, 0), Slot::new(Value::number(f64::from(row + 1))))
            .unwrap();
    }
    for row in 0..case.rows {
        let at = cell(row, 1);
        let compiled = doc.compile_for_bench(&(case.formula)(row + 1), &at, functions).unwrap();
        doc.set_slot_for_bench(&at, Slot::from(compiled)).unwrap();
    }
    doc.slices_for_bench(None, clock);
    if case.edit {
        doc.recalc_for_bench(functions);
        doc.set_slot_for_bench(&cell(0, 0), Slot::new(Value::number(2.0)))
            .unwrap();
    }
    doc.slices_for_bench(slice, clock);
    let started = Instant::now();
    let mut last = Instant::now();
    let mut report = doc.recalc_for_bench(functions);
    let mut slices = 1;
    let mut longest = last.elapsed().as_secs_f64() * 1000.0;
    while !report.done {
        last = Instant::now();
        report = doc.continue_for_bench(functions);
        longest = longest.max(last.elapsed().as_secs_f64() * 1000.0);
        slices += 1;
    }
    let total = started.elapsed().as_secs_f64() * 1000.0;
    std::hint::black_box(doc);
    (total, slices, longest)
}

fn main() {
    let functions = shaped_for_bench();
    let cases = [
        Case {
            name: "running totals 10k",
            rows: 10_000,
            formula: |n| format!("=SUM($A$1:A{n})"),
            edit: true,
        },
        Case {
            name: "plain 10k",
            rows: 10_000,
            formula: |n| format!("=A{n}*2+1"),
            edit: false,
        },
        Case {
            name: "REDUCE 300k",
            rows: 1,
            formula: |_| "=REDUCE(0,SEQUENCE(300000),LAMBDA(a,v,a+v))".into(),
            edit: false,
        },
        Case {
            name: "self-call 90k deep",
            rows: 1,
            formula: |_| "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,90000))".into(),
            edit: false,
        },
    ];
    println!("R186: one run whole against the same run in {SLICE} ms slices, median of {RUNS}");
    println!(
        "{:<22}{:>12}{:>12}{:>10}{:>14}",
        "", "whole ms", "sliced ms", "slices", "longest ms"
    );
    for case in &cases {
        let whole = median((0..RUNS).map(|_| run(&functions, case, None).0).collect());
        let sliced: Vec<_> = (0..RUNS).map(|_| run(&functions, case, Some(SLICE))).collect();
        let total = median(sliced.iter().map(|r| r.0).collect());
        let slices = sliced.iter().map(|r| r.1).max().unwrap_or(0);
        let longest = sliced.iter().map(|r| r.2).fold(0.0, f64::max);
        println!(
            "{:<22}{:>12.2}{:>12.2}{:>10}{:>14.2}",
            case.name, whole, total, slices, longest
        );
    }
}
