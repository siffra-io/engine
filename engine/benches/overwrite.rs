//! Overwriting every element of a large Array or List. Manual and
//! local only: `cargo bench --features bench --bench overwrite` (or `cargo bench --features
//! bench --bench overwrite` in `engine/`). It never runs in `cargo test` or CI.
//!
//! Each size fills every element with a Number, then overwrites every element
//! with another Number, and reports the overwrite pass. The time should grow
//! linearly with the size. A size is skipped once the previous one took over
//! 5 seconds.

use std::hint::black_box;
use std::time::Instant;

use siffra_engine::{Array, List, Slot, Value};

const RUNS: usize = 5;
const SLOW_MS: f64 = 5_000.0;

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn number(n: usize) -> Slot {
    Slot::new(Value::number(n as f64))
}

fn array(side: usize) -> f64 {
    let mut array = Array::new(side, side).unwrap();
    for row in 0..side {
        for column in 0..side {
            array.set(row, column, number(row + column)).unwrap();
        }
    }
    let started = Instant::now();
    for row in 0..side {
        for column in 0..side {
            array.set(row, column, number(row * column)).unwrap();
        }
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    black_box(array);
    ms
}

fn list(length: usize) -> f64 {
    let mut list = List::new();
    for index in 0..length {
        list.push(number(index)).unwrap();
    }
    let started = Instant::now();
    for index in 0..length {
        list.set(index, number(index + 1)).unwrap();
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    black_box(list);
    ms
}

fn run(name: &str, sizes: &[usize], elements: &dyn Fn(usize) -> usize, time: &dyn Fn(usize) -> f64) {
    println!("{name}");
    let mut last = 0.0;
    for &size in sizes {
        if last > SLOW_MS {
            println!("  {:>9} elements: skipped (previous size over 5 s)", elements(size));
            continue;
        }
        let runs = if last > 500.0 { 1 } else { RUNS };
        last = median((0..runs).map(|_| time(size)).collect());
        let count = elements(size);
        println!(
            "  {count:>9} elements: {last:>10.2} ms, {:>7.1} ns per element",
            last * 1e6 / count as f64
        );
    }
}

fn main() {
    run(
        "Array, overwrite every cell",
        &[64, 128, 256, 512, 1024],
        &|side| side * side,
        &array,
    );
    run(
        "List, overwrite every item",
        &[4_096, 16_384, 65_536, 262_144, 1_048_576],
        &|length| length,
        &list,
    );
}
