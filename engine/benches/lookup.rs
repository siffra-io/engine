//! Lookups over large ranges. Manual and local only
//! (`cargo bench --features bench --bench lookup`, or `cargo bench --features bench --bench
//! lookup` in `engine/`). It never runs in `cargo test` or CI.
//!
//! Column A holds 100,000 keys (A2:A100001) and column B their values. Each
//! sheet times a full calculation and the recalculation after one key edit
//! (every lookup reads column A, so every lookup runs again).
//!
//! The functions are made up here (R59). `VALUEFIND` is today's value path:
//! it reads the whole range as one Array with `Call::value`, then scans it.
//! `EACHFIND` visits the cells with `Call::each`, which can't stop early.

use std::hint::black_box;
use std::time::Instant;

use siffra_engine::{
    Address, Call, Definition, Document, EngineError, Found, Functions, Grid, Literal, Matching, Order, Param,
    Positional, Slot, Step, Takes, Track, Value,
};

const ROWS: u32 = 100_000;
const RUNS: usize = 5;

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Literal(Literal::Number(x)), Value::Literal(Literal::Number(y))) => x == y,
        (Value::Literal(Literal::Text(x)), Value::Literal(Literal::Text(y))) => x.eq_ignore_ascii_case(y),
        _ => false,
    }
}

/// Today's value path: the whole range as one value, then a scan.
fn valuefind(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let key = call.value(0)?;
    let Value::Array(array) = call.value(1)? else {
        return Ok(Value::number(-1.0));
    };
    for row in 0..array.rows() {
        if let Some(value) = array.get(row, 0).and_then(Slot::value)
            && same(value, &key)
        {
            return Ok(Value::number(row as f64 + 1.0));
        }
    }
    Ok(Value::number(0.0))
}

/// `Call::each`: no copy of the range, but every cell is visited.
fn eachfind(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let key = call.value(0)?;
    let (mut seen, mut found) = (0usize, None);
    call.each(1, &mut |value| {
        seen += 1;
        if found.is_none() && same(value, &key) {
            found = Some(seen);
        }
    })?;
    Ok(Value::number(found.map_or(0.0, |n| n as f64)))
}

/// `Call::numbers`: plain numbers in runs, read slice by slice.
fn numfind(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let Value::Literal(Literal::Number(key)) = call.value(0)? else {
        return Ok(Value::number(-1.0));
    };
    let seen = std::cell::Cell::new(0usize);
    let mut found = None;
    call.numbers(
        1,
        &mut |run| {
            if found.is_none()
                && let Some(i) = run.iter().position(|n| *n == key)
            {
                found = Some(seen.get() + i + 1);
            }
            seen.set(seen.get() + run.len());
        },
        &mut |_| seen.set(seen.get() + 1),
    )?;
    Ok(Value::number(found.map_or(0.0, |n| n as f64)))
}

/// The lookup groundwork: positions read in place, the shared search with
/// an early stop, and the matching value read from the second column.
fn find(call: &mut Call<'_, '_>, order: Order) -> Result<Value, EngineError> {
    let key = call.value(0)?;
    let positions: Positional<'_> = match call.positions(1)? {
        Ok(positions) => positions,
        Err(error) => return Ok(error),
    };
    Ok(
        match positions.search(Track::Column(0), &key, Matching::Exact, order)? {
            Found::At(at) => Value::number(at as f64 + 1.0),
            _ => Value::number(0.0),
        },
    )
}

fn posfind(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    find(call, Order::Forward)
}

fn sortfind(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    find(call, Order::Ascending)
}

/// Reads the key only: what the calculation costs around the lookup.
fn noop(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    call.value(0)
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

struct Case {
    name: &'static str,
    function: &'static str,
    lookups: u32,
}

fn run(case: &Case, functions: &Functions) -> (f64, f64) {
    let mut full = Vec::new();
    let mut edit = Vec::new();
    for _ in 0..RUNS {
        let mut doc = Document::new();
        let block = doc.add_block_for_bench();
        let data = doc.key_for_bench("data");
        let grid = Address::block(block).then(Step::Key(data));
        doc.set_slot_for_bench(&grid, Slot::new(Grid::new().into())).unwrap();
        let cell = |row: u32, column: u32| grid.clone().then(Step::Cell(row, column));
        for row in 1..=ROWS {
            doc.set_slot_for_bench(&cell(row, 0), Slot::new(Value::number(f64::from(row))))
                .unwrap();
            doc.set_slot_for_bench(&cell(row, 1), Slot::new(Value::number(f64::from(row) * 10.0)))
                .unwrap();
        }
        for n in 0..case.lookups {
            // Keys spread evenly over the column; one lookup finds the last.
            let key = if case.lookups == 1 {
                ROWS
            } else {
                1 + (u64::from(n) * u64::from(ROWS) / u64::from(case.lookups)) as u32
            };
            let at = cell(n + 1, 3);
            let text = format!("={}({key}, $A$2:$A${})", case.function, ROWS + 1);
            let formula = doc.compile_for_bench(&text, &at, functions).unwrap();
            doc.set_slot_for_bench(&at, Slot::from(formula)).unwrap();
        }
        let started = Instant::now();
        doc.recalc_for_bench(functions);
        full.push(started.elapsed().as_secs_f64() * 1000.0);
        let started = Instant::now();
        doc.set_slot_for_bench(&cell(ROWS / 2, 0), Slot::new(Value::number(-1.0)))
            .unwrap();
        doc.recalc_for_bench(functions);
        edit.push(started.elapsed().as_secs_f64() * 1000.0);
        black_box(doc);
    }
    (median(full), median(edit))
}

fn main() {
    let mut functions = Functions::new();
    for (name, body) in [
        (
            "VALUEFIND",
            valuefind as fn(&mut Call<'_, '_>) -> Result<Value, EngineError>,
        ),
        ("EACHFIND", eachfind),
        ("NUMFIND", numfind),
        ("NOOP", noop),
        ("POSFIND", posfind),
        ("SORTFIND", sortfind),
    ] {
        functions
            .define(
                name,
                Definition {
                    min: 2,
                    max: Some(2),
                    // VALUEFIND reads the range as a value; the others walk
                    // the reference.
                    params: if name == "VALUEFIND" {
                        Vec::new()
                    } else {
                        vec![
                            Param::default(),
                            Param {
                                takes: Takes::Reference,
                                ..Param::default()
                            },
                        ]
                    },
                    body: Some(body),
                    ..Definition::default()
                },
            )
            .unwrap();
    }
    let cases: Vec<Case> = [
        ("1 lookup, nothing read", "NOOP", 1),
        ("1 lookup, value path", "VALUEFIND", 1),
        ("1 lookup, each", "EACHFIND", 1),
        ("1 lookup, numbers", "NUMFIND", 1),
        ("1 lookup, shared scan", "POSFIND", 1),
        ("1 lookup, shared sorted", "SORTFIND", 1),
        ("200 lookups, nothing read", "NOOP", 200),
        ("200 lookups, value", "VALUEFIND", 200),
        ("200 lookups, each", "EACHFIND", 200),
        ("200 lookups, numbers", "NUMFIND", 200),
        ("200 lookups, shared scan", "POSFIND", 200),
        ("200 lookups, shared sorted", "SORTFIND", 200),
        ("10000 lookups, shared scan", "POSFIND", 10_000),
        ("10000 lookups, shared sorted", "SORTFIND", 10_000),
    ]
    .into_iter()
    .map(|(name, function, lookups)| Case {
        name,
        function,
        lookups,
    })
    .collect();
    println!("lookups over {ROWS} keys, median of {RUNS} runs (ms)");
    println!("{:<32}{:>12}{:>12}", "", "full calc", "edit A");
    for case in &cases {
        let (full, edit) = run(case, &functions);
        println!("{:<32}{:>12.2}{:>12.2}", case.name, full, edit);
    }
}
