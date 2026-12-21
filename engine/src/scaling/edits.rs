//! The editing actions of one measured run: add, remove and edit a formula,
//! fill down (and undo it), edit inside a fill, and insert and delete rows
//! and columns. Each edit that would change the book is undone afterwards,
//! untimed, so every sample sees the same document.

use std::collections::HashSet;
use std::time::Instant;

use crate::lines::Axis;
use crate::transaction::Operation;
use crate::value::Value;

use super::actions::{Measured, Spot};
use super::book::Book;
use super::sheets::cell;

fn text(row: u32, column: u32) -> String {
    cell(row, column, false, false)
}

impl Measured<'_> {
    fn undo(&mut self, record: Option<crate::record::Record>) -> f64 {
        let Some(record) = record else { return 0.0 };
        let started = Instant::now();
        let _ = self.doc.undo(&record, self.functions);
        started.elapsed().as_secs_f64() * 1e6
    }

    fn pick(&mut self, xs: &[Spot]) -> Spot {
        xs[self.rng.range(0, xs.len() as u32 - 1) as usize]
    }

    pub(crate) fn edits(
        &mut self,
        book: &Book,
        formulas: &[Spot],
        formula_set: &HashSet<Spot>,
        want: &dyn Fn(&str) -> bool,
    ) {
        // The block with the most formulas is where edits go.
        let mut per = vec![0usize; book.blocks.len()];
        for f in formulas {
            per[f.0] += 1;
        }
        let main = (0..per.len()).max_by_key(|&b| per[b]).unwrap_or(0);
        let mains: Vec<Spot> = formulas.iter().copied().filter(|f| f.0 == main).collect();
        let (rows, columns) = (book.blocks[main].rows, book.blocks[main].columns);
        let one = |run: &mut Measured<'_>, action: &str, make: &mut dyn FnMut(&mut Measured<'_>) -> Vec<Operation>| {
            println!("start {action}");
            let (mut times, mut total) = (Vec::new(), 0.0);
            for _ in 0..20 {
                let operations = make(run);
                let (t, count, record) = run.apply(operations);
                times.push(t);
                total += count;
                run.undo(record);
                if super::actions::enough(&times) {
                    break;
                }
            }
            let count = total / times.len().max(1) as f64;
            run.emit(action, &mut times, count, "");
        };
        if want("add") {
            one(self, "add", &mut |run| {
                let (_, r, c) = run.pick(&mains);
                let at = run.at((main, r, columns + 1));
                let text = format!("={}+{}", text(r, c), text(r, 0));
                vec![Operation::SetFormula { at, text }]
            });
        }
        if want("remove") {
            one(self, "remove", &mut |run| {
                let place = run.pick(&mains);
                let at = run.at(place);
                vec![Operation::SetValue {
                    at,
                    value: Value::Empty,
                }]
            });
        }
        if want("edit") {
            one(self, "edit", &mut |run| {
                let place = run.pick(&mains);
                let at = run.at(place);
                let text = format!("={}*2", text(place.1.saturating_sub(1), 0));
                vec![Operation::SetFormula { at, text }]
            });
        }
        if want("fill") || want("undo_fill") {
            println!("start fill");
            let length = (formulas.len() as u32 / 10).clamp(10, 1_000).min(rows.max(10));
            let (mut times, mut undos, mut total) = (Vec::new(), Vec::new(), 0.0);
            for k in 0..3 {
                let column = columns + 3 + k;
                let operations = (0..length)
                    .map(|r| Operation::SetFormula {
                        at: self.at((main, r, column)),
                        text: format!("=SUM($A$1:{})+{}", text(r, 0), text(r, 1)),
                    })
                    .collect();
                let (t, count, record) = self.apply(operations);
                times.push(t);
                total += count;
                undos.push(self.undo(record));
                println!("tick");
                if super::actions::enough(&times) {
                    break;
                }
            }
            if want("fill") {
                let count = total / times.len() as f64;
                self.emit("fill", &mut times, count, &format!(",\"rows\":{length}"));
            }
            if want("undo_fill") {
                self.emit("undo_fill", &mut undos, f64::from(length), "");
            }
        }
        if want("edit_fill") {
            let inside: Vec<Spot> = formulas
                .iter()
                .copied()
                .filter(|&(b, r, c)| {
                    r > 0 && formula_set.contains(&(b, r - 1, c)) && formula_set.contains(&(b, r + 1, c))
                })
                .collect();
            if !inside.is_empty() {
                one(self, "edit_fill", &mut |run| {
                    let place = run.pick(&inside);
                    let at = run.at(place);
                    let text = format!("=1+{}", text(0, 0));
                    vec![Operation::SetFormula { at, text }]
                });
            }
        }
        let block = self.blocks[main];
        for (action, back, axis, at) in [
            ("rows_ins", "rows_del", Axis::Rows, rows / 2),
            ("cols_ins", "cols_del", Axis::Columns, 1),
        ] {
            if !want(action) && !want(back) {
                continue;
            }
            println!("start {action}");
            let (mut inserts, mut deletes, mut counts) = (Vec::new(), Vec::new(), (0.0, 0.0));
            let (mut inserted, mut deleting) = (0.0, 0.0);
            let (mut ordered_in, mut ordered_out) = (0.0, 0.0);
            for _ in 0..3 {
                let (t, count, _) = self.apply(vec![Operation::InsertLines {
                    block,
                    axis,
                    at,
                    count: 1,
                }]);
                inserts.push(t);
                counts.0 += count;
                let inserting = std::mem::take(&mut self.eval_spent);
                ordered_in += std::mem::take(&mut self.order_spent);
                let (t, count, _) = self.apply(vec![Operation::DeleteLines {
                    block,
                    axis,
                    at,
                    count: 1,
                }]);
                deletes.push(t);
                counts.1 += count;
                deleting += std::mem::take(&mut self.eval_spent);
                ordered_out += std::mem::take(&mut self.order_spent);
                inserted += inserting;
                if super::actions::enough(&inserts) {
                    break;
                }
            }
            let reps = inserts.len() as f64;
            self.eval_spent = inserted;
            self.order_spent = ordered_in;
            if want(action) {
                self.emit(action, &mut inserts, counts.0 / reps, "");
            }
            self.eval_spent = deleting;
            self.order_spent = ordered_out;
            if want(back) {
                self.emit(back, &mut deletes, counts.1 / reps, "");
            }
            self.eval_spent = 0.0;
            self.order_spent = 0.0;
        }
    }
}
