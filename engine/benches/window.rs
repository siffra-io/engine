//! Step 7: answering a window of 1,000 rows × 20 columns, every cell filled
//! (numbers, text and formulas in turn), all lanes. Manual and local only:
//! `cargo bench --features bench --bench window` (or `cargo bench --features bench --bench
//! window` in `engine/`). It never runs in `cargo test` or CI.
//!
//! Three numbers: the whole answer from request bytes to answer bytes, the
//! window worked out as typed data, and that data written as bytes.

use std::hint::black_box;
use std::time::Instant;

use siffra_engine::wire::codes::lane;
use siffra_engine::wire::reply::write_reply;
use siffra_engine::wire::request::write_request;
use siffra_engine::{Address, Asked, Document, Engine, Functions, Grid, Reply, Request, Slot, Step, Value, WindowAsk};

const ROWS: u32 = 1_000;
const COLUMNS: u32 = 20;
const RUNS: usize = 30;

fn clock() -> f64 {
    0.0
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn main() {
    let functions = Functions::new();
    let mut doc = Document::new();
    let block = doc.add_block_for_bench();
    let data = doc.key_for_bench("data");
    let grid = Address::block(block).then(Step::Key(data));
    doc.set_slot_for_bench(&grid, Slot::new(Grid::new().into())).unwrap();
    let words = ["North", "South", "East", "West"];
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let at = grid.clone().then(Step::Cell(row, column));
            let slot = match column % 3 {
                0 => Slot::new(Value::number(f64::from(row * COLUMNS + column))),
                1 => Slot::new(Value::text(words[(row as usize + column as usize) % words.len()])),
                _ => {
                    let text = format!("=A{}+1", row + 1);
                    Slot::from(doc.compile_for_bench(&text, &at, &functions).unwrap())
                }
            };
            doc.set_slot_for_bench(&at, slot).unwrap();
        }
    }
    doc.recalc_for_bench(&functions);
    let mut engine = Engine::over_for_bench(doc, functions, clock);
    let ask = Asked::Window(WindowAsk {
        block,
        rows: (0, ROWS - 1),
        columns: (0, COLUMNS - 1),
        lanes: lane::ALL,
    });
    let request = write_request(&Request::Ask(vec![ask.clone()]), 1, engine.document().keys()).unwrap();

    let (mut whole, mut worked, mut written) = (Vec::new(), Vec::new(), Vec::new());
    let mut size = 0;
    for _ in 0..RUNS {
        let started = Instant::now();
        let answer = engine.answer(&request);
        whole.push(started.elapsed().as_secs_f64() * 1000.0);
        size = answer.len();
        black_box(answer);

        let started = Instant::now();
        let reply = engine.reply(Request::Ask(vec![ask.clone()]));
        worked.push(started.elapsed().as_secs_f64() * 1000.0);

        let started = Instant::now();
        let bytes = write_reply(&reply, 1, engine.document().keys()).unwrap();
        written.push(started.elapsed().as_secs_f64() * 1000.0);
        assert!(matches!(reply, Reply::Ask(ref answers) if answers[0].1.is_ok()));
        black_box(bytes);
    }
    let cells = ROWS * COLUMNS;
    println!("window of {ROWS} rows × {COLUMNS} columns, {cells} filled cells, all lanes, median of {RUNS} runs");
    println!("{:<24}{:>10}", "", "ms");
    println!("{:<24}{:>10.2}", "answer (bytes to bytes)", median(whole));
    println!("{:<24}{:>10.2}", "work out the window", median(worked));
    println!("{:<24}{:>10.2}", "write it as bytes", median(written));
    println!(
        "answer size: {size} bytes ({:.1} per cell)",
        size as f64 / f64::from(cells)
    );
}
