//! Step 6: recalculation of running totals. Manual and local only:
//! `cargo bench --features bench --bench recalc` (or `cargo bench --bench recalc` in `engine/`).
//! It never runs in `cargo test` or CI.
//!
//! Column B holds 10,000 numbers (B2:B10001) and column C 10,000 running
//! totals, `C{n} = TESTSUM($B$2:B{n})`. `TESTSUM` is made up here (R59): it
//! takes its argument as a reference and adds the numbers it covers. The
//! benchmark times a full calculation, an edit of B2 (every total reads it)
//! and an edit of B10000 (only the last two do), each with its recalculation.

use std::hint::black_box;
use std::time::Instant;

use siffra_engine::{
    Address, Call, Definition, Document, EngineError, Functions, Grid, Literal, Numbers, Param, Slot, Step, Takes,
    Value,
};

const ROWS: u32 = 10_000;
const RUNS: usize = 5;

fn testsum(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut total = 0.0;
    for index in 0..call.len() {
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

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn main() {
    let mut functions = Functions::new();
    functions
        .define(
            "TESTSUM",
            Definition {
                min: 1,
                params: vec![Param {
                    takes: Takes::Reference,
                    ..Param::default()
                }],
                body: Some(testsum),
                ..Definition::default()
            },
        )
        .unwrap();

    let mut full = Vec::new();
    let mut first_edit = Vec::new();
    let mut last_edit = Vec::new();
    let mut counts = (0, 0, 0);
    for _ in 0..RUNS {
        let mut doc = Document::new();
        let block = doc.add_block_for_bench();
        let data = doc.key_for_bench("data");
        let grid = Address::block(block).then(Step::Key(data));
        doc.set_slot_for_bench(&grid, Slot::new(Grid::new().into())).unwrap();
        let cell = |row: u32, column: u32| grid.clone().then(Step::Cell(row, column));
        // Row n of the sheet is position n - 1: B2 is (1, 1).
        for row in 1..=ROWS {
            doc.set_slot_for_bench(&cell(row, 1), Slot::new(Value::number(1.0)))
                .unwrap();
            let at = cell(row, 2);
            let formula = doc
                .compile_for_bench(&format!("=TESTSUM($B$2:B{})", row + 1), &at, &functions)
                .unwrap();
            doc.set_slot_for_bench(&at, Slot::from(formula)).unwrap();
        }

        let started = Instant::now();
        let report = doc.recalc_for_bench(&functions);
        full.push(started.elapsed().as_secs_f64() * 1000.0);
        counts.0 = report.formulas.len();

        let started = Instant::now();
        doc.set_slot_for_bench(&cell(1, 1), Slot::new(Value::number(2.0)))
            .unwrap();
        let report = doc.recalc_for_bench(&functions);
        first_edit.push(started.elapsed().as_secs_f64() * 1000.0);
        counts.1 = report.formulas.len();

        let started = Instant::now();
        doc.set_slot_for_bench(&cell(ROWS - 1, 1), Slot::new(Value::number(2.0)))
            .unwrap();
        let report = doc.recalc_for_bench(&functions);
        last_edit.push(started.elapsed().as_secs_f64() * 1000.0);
        counts.2 = report.formulas.len();

        let last = doc.result(&cell(ROWS, 2)).unwrap();
        assert!(matches!(last.value, Value::Literal(Literal::Number(n)) if n == f64::from(ROWS) + 2.0));
        black_box(doc);
    }
    println!("running totals, {ROWS} rows of =TESTSUM($B$2:Bn), median of {RUNS} runs");
    println!("{:<16}{:>12}{:>14}", "", "ms", "recalculated");
    println!("{:<16}{:>12.2}{:>14}", "full calc", median(full), counts.0);
    println!("{:<16}{:>12.2}{:>14}", "edit B2", median(first_edit), counts.1);
    println!("{:<16}{:>12.2}{:>14}", "edit B10000", median(last_edit), counts.2);
}
