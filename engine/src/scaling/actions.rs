//! One measured run: one book at one size, every action, each through
//! `Document::apply` as the app's transactions go (recalculation and the
//! changed list included). Prints `start`, `tick` and one JSON line per
//! action on stdout, which the parent watches for the 10 s cap.

use std::time::Instant;

use crate::address::{Address, Root, Step};
use crate::document::{BlockId, Document};
use crate::functions::Functions;
use crate::read::{Context, Place};
use crate::transaction::{Operation, Transaction};
use crate::value::Value;

use super::book::Book;
use super::load::{grid_of, load};
use super::sheets::Seeded;

/// The actions, in the order they run.
pub(crate) const ACTIONS: [&str; 15] = [
    "load",
    "cell",
    "area",
    "external",
    "chain",
    "add",
    "remove",
    "edit",
    "fill",
    "edit_fill",
    "rows_ins",
    "rows_del",
    "cols_ins",
    "cols_del",
    "undo_fill",
];

/// The bytes the process holds now: resident memory natively, linear memory
/// in wasm.
pub(crate) fn memory_now() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        core::arch::wasm32::memory_size(0) as u64 * 65_536
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|s| s.split_whitespace().nth(1).and_then(|p| p.parse::<u64>().ok()))
            .map_or(0, |pages| pages * 4096)
    }
}

pub(crate) struct Measured<'a> {
    pub(crate) doc: Document,
    pub(crate) functions: &'a Functions,
    pub(crate) blocks: Vec<BlockId>,
    pub(crate) grids: Vec<Address>,
    source: &'a str,
    n: usize,
    pub(crate) rng: Seeded,
    value: f64,
    /// Microseconds spent evaluating formulas in the applies since the last
    /// emit: the rest of an action's time is the graph, the order and the
    /// writes.
    pub(crate) eval_spent: f64,
    /// Microseconds spent ordering formulas (levels and cycles), likewise.
    pub(crate) order_spent: f64,
}

/// A place in the book: block index, row, column.
pub(crate) type Spot = (usize, u32, u32);

/// Enough samples of one action: 3 s spent (each sample is a whole edit, so
/// a slow action at a large size takes few samples).
pub(crate) fn enough(times: &[f64]) -> bool {
    times.iter().sum::<f64>() >= 3e6
}

fn median(times: &mut [f64]) -> (f64, f64) {
    times.sort_by(f64::total_cmp);
    if times.is_empty() {
        return (0.0, 0.0);
    }
    (times[times.len() / 2], times[times.len() - 1])
}

impl Measured<'_> {
    pub(crate) fn emit(&mut self, action: &str, times: &mut [f64], count: f64, extra: &str) {
        if times.is_empty() {
            return;
        }
        let (median, worst) = median(times);
        let eval = self.eval_spent / times.len() as f64;
        let order = self.order_spent / times.len() as f64;
        println!(
            "{{\"source\":\"{}\",\"n\":{},\"action\":\"{action}\",\"median_us\":{median:.1},\"worst_us\":{worst:.1},\"reps\":{},\"count\":{count:.1},\"eval_us\":{eval:.1},\"order_us\":{order:.1}{extra}}}",
            self.source,
            self.n,
            times.len()
        );
        self.eval_spent = 0.0;
        self.order_spent = 0.0;
    }

    pub(crate) fn at(&self, (block, row, column): Spot) -> Address {
        self.grids[block].clone().then(Step::Cell(row, column))
    }

    /// Applies one transaction: microseconds, and the cells the page reads
    /// again.
    pub(crate) fn apply(&mut self, operations: Vec<Operation>) -> (f64, f64, Option<crate::record::Record>) {
        let counted = self.doc.calc.counted;
        let evaluating = self.doc.calc.evaluating;
        let ordering = self.doc.calc.ordering;
        let started = Instant::now();
        let applied = self.doc.apply(Transaction::new(operations), self.functions);
        let spent = started.elapsed().as_secs_f64() * 1e6;
        self.eval_spent += self.doc.calc.evaluating - evaluating;
        self.order_spent += self.doc.calc.ordering - ordering;
        println!("tick");
        let count = (self.doc.calc.counted - counted) as f64;
        (spent, count, applied.ok().map(|applied| applied.record))
    }

    pub(crate) fn next_value(&mut self) -> Value {
        self.value += 1.0;
        Value::number(self.value)
    }

    /// Where the formulas' references point: (reader, target, area) for
    /// Grid cells and ranges of the book's blocks.
    fn reads(&mut self, formulas: &[Spot], limit: usize) -> Vec<(Spot, Spot, (u32, u32))> {
        let mut out = Vec::new();
        let by_root: std::collections::HashMap<Root, usize> = self
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| (Root::Block(*b), i))
            .collect();
        for _ in 0..limit.min(formulas.len() * 4) {
            let reader = formulas[self.rng.range(0, formulas.len() as u32 - 1) as usize];
            let at = self.at(reader);
            let Some(formula) = self.doc.formula_at(&at) else {
                continue;
            };
            for reference in formula.tree().references() {
                let target = match self.doc.place(reference, Context::of(&at)) {
                    Place::Slot(address) => match address.path.as_slice() {
                        [_, Step::Cell(row, column)] => (address.root, *row, *column, (1, 1)),
                        _ => continue,
                    },
                    Place::Range(address, _, rect) if address.path.len() == 1 => {
                        let size = (
                            (rect.rows.1 - rect.rows.0 + 1).min(10),
                            (rect.columns.1 - rect.columns.0 + 1).min(3),
                        );
                        (address.root, rect.rows.0, rect.columns.0, size)
                    }
                    _ => continue,
                };
                if let Some(&block) = by_root.get(&target.0) {
                    out.push((reader, (block, target.1, target.2), target.3));
                }
            }
            if out.len() >= limit {
                break;
            }
        }
        out
    }
}

/// Runs `actions` on `book` at size `n` and prints the results.
pub(crate) fn run(source: &str, book: &Book, n: usize, actions: &[&str], functions: &Functions) {
    let book = book.sized(n);
    let before = memory_now();
    let mut loaded = load(&book, functions);
    println!("start load");
    let started = Instant::now();
    loaded.doc.rebuild();
    let filed = started.elapsed().as_secs_f64() * 1e6;
    let report = loaded.doc.recalc(functions);
    let total = started.elapsed().as_secs_f64() * 1e6;
    let after = memory_now();
    let refused = loaded.refused.len();
    let example = loaded
        .refused
        .first()
        .map(|(e, t)| format!("{e} {t}").replace(['"', '\\'], "'"))
        .unwrap_or_default();
    let mut grids = Vec::new();
    for &block in &loaded.blocks {
        grids.push(grid_of(block, &mut loaded.doc));
    }
    let mut run = Measured {
        doc: loaded.doc,
        functions,
        blocks: loaded.blocks,
        grids,
        source,
        n: book.formulas(),
        rng: Seeded::new(99),
        value: 1000.0,
        eval_spent: 0.0,
        order_spent: 0.0,
    };
    run.eval_spent = run.doc.calc.evaluating;
    run.order_spent = run.doc.calc.ordering;
    if actions.contains(&"load") {
        let (readers, groups, grouped, links, graph_bytes) = run.doc.calc.graph.summary();
        run.emit(
            "load",
            &mut [total],
            report.formulas.len() as f64,
            &format!(
                ",\"file_us\":{filed:.1},\"bytes\":{},\"refused\":{refused},\"refused_example\":\"{example}\",\
                 \"readers\":{readers},\"groups\":{groups},\"grouped\":{grouped},\"links\":{links},\"graph_bytes\":{graph_bytes}",
                after.saturating_sub(before)
            ),
        );
    }
    run.eval_spent = 0.0;
    run.order_spent = 0.0;
    let formulas: Vec<Spot> = book
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(b, block)| {
            block
                .cells
                .iter()
                .filter(|c| c.2.is_formula())
                .map(move |c| (b, c.0, c.1))
        })
        .collect();
    if formulas.is_empty() {
        return;
    }
    let want = |a: &str| actions.contains(&a);
    let reads = run.reads(&formulas, 400);
    let formula_set: std::collections::HashSet<Spot> = formulas.iter().copied().collect();
    let cells: Vec<Spot> = reads
        .iter()
        .map(|r| r.1)
        .filter(|t| !formula_set.contains(t))
        .take(50)
        .collect();
    let mut chain_start = None;
    if want("cell") || want("chain") {
        println!("start cell");
        let (mut times, mut total, mut best) = (Vec::new(), 0.0, (0.0, None));
        for &place in cells.iter().take(30) {
            let (at, value) = (run.at(place), run.next_value());
            let (t, count, _) = run.apply(vec![Operation::SetValue { at, value }]);
            times.push(t);
            total += count;
            if count > best.0 {
                best = (count, Some(place));
            }
            if enough(&times) {
                break;
            }
        }
        chain_start = best.1;
        let count = total / times.len().max(1) as f64;
        run.emit("cell", &mut times, count, "");
    }
    if want("area") {
        println!("start area");
        let (mut times, mut total) = (Vec::new(), 0.0);
        for &(_, (block, row, column), (h, w)) in reads.iter().filter(|r| r.2 != (1, 1)).take(10) {
            let mut operations = Vec::new();
            for r in 0..h.max(10) {
                for c in 0..w.max(3) {
                    let (at, value) = (run.at((block, row + r, column + c)), run.next_value());
                    operations.push(Operation::SetValue { at, value });
                }
            }
            let (t, count, record) = run.apply(operations);
            times.push(t);
            total += count;
            if let Some(record) = record {
                let _ = run.doc.undo(&record, run.functions);
            }
            if enough(&times) {
                break;
            }
        }
        let count = total / times.len().max(1) as f64;
        run.emit("area", &mut times, count, "");
    }
    if want("external") {
        println!("start external");
        let (mut times, mut total) = (Vec::new(), 0.0);
        for &(_, target, _) in reads.iter().filter(|r| r.0.0 != r.1.0).take(30) {
            if formula_set.contains(&target) {
                continue;
            }
            let (at, value) = (run.at(target), run.next_value());
            let (t, count, _) = run.apply(vec![Operation::SetValue { at, value }]);
            times.push(t);
            total += count;
            if enough(&times) {
                break;
            }
        }
        let count = total / times.len().max(1) as f64;
        run.emit("external", &mut times, count, "");
    }
    if want("chain")
        && let Some(place) = chain_start
    {
        println!("start chain");
        let (mut times, mut total) = (Vec::new(), 0.0);
        for _ in 0..3 {
            let (at, value) = (run.at(place), run.next_value());
            let (t, count, _) = run.apply(vec![Operation::SetValue { at, value }]);
            times.push(t);
            total += count;
            if enough(&times) {
                break;
            }
        }
        let count = total / times.len().max(1) as f64;
        run.emit("chain", &mut times, count, "");
    }
    run.edits(&book, &formulas, &formula_set, &want);
}
