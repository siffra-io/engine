//! Gate 8: undo and redo the way an app's stack drives them. Random edits,
//! undos and redos, a new edit dropping the redo stack, and now and then an
//! undo or redo of any record ever made, out of order. A record that fits
//! must give back exactly the document it was made from (in stack order) or
//! a sound one (out of order: the namespace whole, the results those a
//! recalculation from scratch gives). One that doesn't answers
//! `record_mismatch` and changes nothing, counters included.
//!
//! `cargo test undo_stack` runs a short pass. Set `UNDO_STACK=<documents>`
//! for a longer one.

use super::fingerprint::{fingerprint, namespace_fits};
use super::recalc::functions;
use super::undo_fuzz::{KINDS, Random, World, add_and_fill, diff, feeds_back, on_every_core, start, with_new_ids};
use crate::*;

/// One record on the app's stack, with the documents before and after it.
struct Step {
    record: Record,
    before: String,
    after: String,
}

#[derive(Default)]
struct Tally {
    documents: u64,
    edits: u64,
    undos: u64,
    redos: u64,
    out_of_order: u64,
    refused: u64,
    /// Edits that touched a calculated field (R239).
    calculated: u64,
    mismatches: Vec<String>,
}

fn edit(random: &mut Random, world: &World, doc: &Document) -> Vec<Operation> {
    let mut operations = if random.chance(10) {
        add_and_fill(random, world)
    } else if random.chance(4) {
        world.row_operations(random, doc)
    } else {
        (0..random.below(4) + 1)
            .map(|_| {
                let kind = random.below(KINDS);
                world.operation(random, doc, kind)
            })
            .collect()
    };
    with_new_ids(random, &mut operations);
    operations
}

/// What a recalculation from scratch gives.
fn rebuilt(doc: &Document, functions: &Functions) -> String {
    let mut copy = doc.clone();
    copy.invalidate();
    copy.recalc(functions);
    fingerprint(&mut copy)
}

fn run_one(seed: u64, actions: u64, tally: &mut Tally) {
    let functions = functions();
    let mut random = Random(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
    let (mut doc, world) = start(&mut random);
    let mut undo: Vec<Step> = Vec::new();
    let mut redo: Vec<Step> = Vec::new();
    // Every record ever made, for undos and redos out of order.
    let mut all: Vec<Record> = Vec::new();
    for action in 0..actions {
        let now = fingerprint(&mut doc);
        if feeds_back(&now) {
            return;
        }
        let fail =
            |what: &str, want: &str, got: &str| format!("seed {seed} action {action}: {what}\n{}", diff(want, got));
        match random.below(10) {
            0..=3 => {
                let operations = edit(&mut random, &world, &doc);
                let counters = doc.counters();
                let calculated = world.touches_calculated(&doc, &operations);
                match doc.apply(Transaction::new(operations), &functions) {
                    Ok(applied) => {
                        tally.edits += 1;
                        tally.calculated += u64::from(calculated);
                        redo.clear();
                        all.push(applied.record.clone());
                        undo.push(Step {
                            record: applied.record,
                            before: now,
                            after: fingerprint(&mut doc),
                        });
                    }
                    Err(_) => {
                        let got = fingerprint(&mut doc);
                        if got != now || doc.counters() != counters {
                            tally
                                .mismatches
                                .push(fail("refused edit changed the document", &now, &got));
                            return;
                        }
                    }
                }
            }
            4..=5 => {
                let Some(step) = undo.pop() else { continue };
                tally.undos += 1;
                if let Err(error) = doc.undo(&step.record, &functions) {
                    tally
                        .mismatches
                        .push(format!("seed {seed} action {action}: undo refused: {error:?}"));
                    return;
                }
                let got = fingerprint(&mut doc);
                if got != step.before {
                    tally.mismatches.push(fail("undo", &step.before, &got));
                    return;
                }
                redo.push(step);
            }
            6..=7 => {
                let Some(step) = redo.pop() else { continue };
                tally.redos += 1;
                if let Err(error) = doc.redo(&step.record, &functions) {
                    tally
                        .mismatches
                        .push(format!("seed {seed} action {action}: redo refused: {error:?}"));
                    return;
                }
                let got = fingerprint(&mut doc);
                if got != step.after {
                    tally.mismatches.push(fail("redo", &step.after, &got));
                    return;
                }
                undo.push(step);
            }
            _ => {
                if all.is_empty() {
                    continue;
                }
                tally.out_of_order += 1;
                let record = &all[random.below(all.len() as u64) as usize];
                let counters = doc.counters();
                let answer = if random.chance(2) {
                    doc.undo(record, &functions)
                } else {
                    doc.redo(record, &functions)
                };
                let got = fingerprint(&mut doc);
                match answer {
                    Err(EngineError::RecordMismatch) => {
                        tally.refused += 1;
                        if got != now || doc.counters() != counters {
                            tally
                                .mismatches
                                .push(fail("refused record changed the document", &now, &got));
                            return;
                        }
                    }
                    Err(error) => {
                        tally
                            .mismatches
                            .push(format!("seed {seed} action {action}: answered {error:?}"));
                        return;
                    }
                    Ok(_) => {
                        // The document moved off the stack: an app drops it.
                        undo.clear();
                        redo.clear();
                        if !namespace_fits(&doc) {
                            tally
                                .mismatches
                                .push(format!("seed {seed} action {action}: namespace {:?}", doc.namespace()));
                            return;
                        }
                        let fresh = rebuilt(&doc, &functions);
                        if got != fresh {
                            tally
                                .mismatches
                                .push(fail("out of order, against a rebuild", &fresh, &got));
                            return;
                        }
                    }
                }
            }
        }
    }
    tally.documents += 1;
}

#[test]
fn r104_an_apps_undo_stack_with_new_edits_and_records_out_of_order() {
    let documents = std::env::var("UNDO_STACK")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40);
    let mut tally = Tally::default();
    for part in on_every_core(documents, |seed, tally| run_one(seed, 40, tally)) {
        tally.documents += part.documents;
        tally.edits += part.edits;
        tally.undos += part.undos;
        tally.redos += part.redos;
        tally.out_of_order += part.out_of_order;
        tally.refused += part.refused;
        tally.calculated += part.calculated;
        tally.mismatches.extend(part.mismatches);
    }
    if documents > 40 {
        eprintln!(
            "undo stack: {} documents, {} edits, {} undos, {} redos, {} out of order ({} refused as record_mismatch), \
             {} edits touching a calculated field, {} mismatches",
            tally.documents,
            tally.edits,
            tally.undos,
            tally.redos,
            tally.out_of_order,
            tally.refused,
            tally.calculated,
            tally.mismatches.len()
        );
        for mismatch in &tally.mismatches {
            eprintln!("  {}", mismatch.lines().next().unwrap_or(""));
        }
    }
    let shown = &tally.mismatches[..tally.mismatches.len().min(2)];
    assert!(tally.mismatches.is_empty(), "{}", shown.join("\n"));
    assert!(tally.refused > 0 && tally.out_of_order > tally.refused);
}
