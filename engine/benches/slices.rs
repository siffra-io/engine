//! R71: picks the slice height and the fill threshold. Manual and local only:
//! `cargo bench --features bench --bench slices` (or `cargo bench --bench slices` in `engine/`). It
//! never runs in `cargo test` or CI.
//!
//! For each slice height and threshold, and several densities, it fills a
//! block of 8 columns × 131,072 rows at random positions in random order, then
//! measures:
//! - write: setting every filled cell, in random order;
//! - read: reading random cells, filled or not;
//! - scan: walking one column-wide range of 10,000 rows, and the whole block;
//! - memory: the bytes the slices hold, computed from their sizes and
//!   capacities, not measured from the allocator (cells point at shared values,
//!   R24, which are the same for every shape and aren't counted).
//!
//! Then, on a full grid of 1,048,576 cells in the default shape, it times one
//! column insert at the left, one row insert at the top and one row insert
//! near the bottom (R42). `cargo bench --bench slices -- inserts` runs only
//! these.

use std::hint::black_box;
use std::time::Instant;

use siffra_engine::{Axis, Grid, LineShift, Literal, Shape, Slot, Value};

const COLUMNS: u32 = 8;
const ROWS: u32 = 131_072;
const READS: usize = 1_000_000;

const HEIGHTS: [u32; 3] = [512, 1024, 2048];
const THRESHOLDS: [u32; 4] = [25, 50, 75, 100];
const DENSITIES: [f64; 7] = [0.001, 0.01, 0.1, 0.3, 0.6, 0.9, 1.0];

/// A fixed random sequence, so every shape sees the same cells.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

/// The filled cells for one density, shuffled.
fn cells(density: f64) -> Vec<(u32, u32)> {
    let mut random = Random(7);
    let mut cells: Vec<(u32, u32)> = (0..COLUMNS)
        .flat_map(|column| (0..ROWS).map(move |row| (row, column)))
        .filter(|_| (random.next() % 1_000_000) as f64 / 1_000_000.0 < density)
        .collect();
    for at in (1..cells.len()).rev() {
        let other = (random.next() % (at as u64 + 1)) as usize;
        cells.swap(at, other);
    }
    cells
}

fn number(slot: &Slot) -> f64 {
    match slot.value() {
        Some(Value::Literal(Literal::Number(n))) => *n,
        _ => 0.0,
    }
}

fn nanos_per(started: Instant, count: usize) -> f64 {
    started.elapsed().as_nanos() as f64 / count.max(1) as f64
}

/// The median time, in milliseconds, of one line change on a fresh copy of
/// the grid each run.
fn time_shift(grid: &Grid, axis: Axis, shift: LineShift) -> f64 {
    let mut times: Vec<f64> = (0..5)
        .map(|_| {
            let mut copy = grid.clone();
            let started = Instant::now();
            copy.shift_for_bench(axis, shift).expect("the change fits");
            let elapsed = started.elapsed().as_secs_f64() * 1_000.0;
            black_box(copy);
            elapsed
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

/// R42: line changes on a full grid of 1,048,576 cells.
fn inserts() {
    let mut grid = Grid::new();
    for column in 0..COLUMNS {
        for row in 0..ROWS {
            grid.set(row, column, Slot::new(Value::number(f64::from(row)))).unwrap();
        }
    }
    println!(
        "line changes on a full grid, {COLUMNS} columns x {ROWS} rows ({} cells), median of 5:",
        grid.len()
    );
    let cases = [
        (
            "column insert at the left",
            Axis::Columns,
            LineShift::Insert { at: 0, count: 1 },
        ),
        (
            "row insert at the top",
            Axis::Rows,
            LineShift::Insert { at: 0, count: 1 },
        ),
        (
            "row insert near the bottom",
            Axis::Rows,
            LineShift::Insert {
                at: ROWS - 10,
                count: 1,
            },
        ),
    ];
    for (name, axis, shift) in cases {
        println!("  {name:<28} {:>9.2} ms", time_shift(&grid, axis, shift));
    }
}

fn main() {
    inserts();
    if std::env::args().any(|arg| arg == "inserts") {
        return;
    }
    println!(
        "slot {} bytes, Option<slot> {} bytes; block {COLUMNS} columns x {ROWS} rows",
        size_of::<Slot>(),
        size_of::<Option<Slot>>()
    );
    println!(
        "{:>7} {:>6} {:>9} {:>9} {:>9} {:>9} {:>10} {:>11} {:>13}",
        "density",
        "height",
        "threshold",
        "write ns",
        "read ns",
        "scan ns",
        "scan all ns",
        "bytes/cell",
        "MB (computed)"
    );
    let mut probes = Random(11);
    let reads: Vec<(u32, u32)> = (0..READS)
        .map(|_| {
            (
                (probes.next() % u64::from(ROWS)) as u32,
                (probes.next() % u64::from(COLUMNS)) as u32,
            )
        })
        .collect();
    for density in DENSITIES {
        let cells = cells(density);
        for height in HEIGHTS {
            for percent in THRESHOLDS {
                let shape = Shape::new(height, percent).expect("a valid shape");
                let mut grid = Grid::with_shape(shape);

                let started = Instant::now();
                for (n, &(row, column)) in cells.iter().enumerate() {
                    grid.set(row, column, Slot::new(Value::number(n as f64))).unwrap();
                }
                let write = nanos_per(started, cells.len());

                let started = Instant::now();
                let mut sum = 0.0;
                for &(row, column) in &reads {
                    sum += grid.get(row, column).map_or(0.0, number);
                }
                black_box(sum);
                let read = nanos_per(started, reads.len());

                let started = Instant::now();
                let mut sum = 0.0;
                for column in 0..COLUMNS {
                    for (_, slot) in grid.range(50_000..60_000, column..column + 1) {
                        sum += number(slot);
                    }
                }
                black_box(sum);
                let scan = nanos_per(started, (COLUMNS * 10_000) as usize);

                let started = Instant::now();
                let mut sum = 0.0;
                for (_, slot) in grid.range(0..ROWS, 0..COLUMNS) {
                    sum += number(slot);
                }
                black_box(sum);
                let scan_all = started.elapsed().as_nanos() as f64 / 1_000.0;

                let bytes = grid.heap_bytes();
                println!(
                    "{:>6.1}% {:>6} {:>8}% {:>9.1} {:>9.1} {:>9.2} {:>10.0}us {:>11.1} {:>13.2}",
                    density * 100.0,
                    height,
                    percent,
                    write,
                    read,
                    scan,
                    scan_all,
                    bytes as f64 / cells.len().max(1) as f64,
                    bytes as f64 / 1_048_576.0
                );
                black_box(grid);
            }
        }
    }
}
