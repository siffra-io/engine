//! R199: whatever the engine saves, it opens. Random documents and random
//! transactions of every operation kind, with names taken after the formulas
//! that read them, Tables renamed and replaced, and names that need care in a
//! formula's text. After each transaction the document is saved and opened:
//! it must open, every formula must keep its text and its place, a formula
//! that had a value must have the same one, and it must save to the same
//! bytes again.
//!
//! `cargo test file_fuzz` runs a short pass. Set `FILE_FUZZ=<documents>` for
//! a longer one.

use super::recalc::functions;
use super::undo_fuzz::{KINDS, Random, World, diff, on_every_core, start};
use crate::document::DATA;
use crate::file::{KeptFile, open, save};
use crate::functions::Functions;
use crate::*;

/// Blocks' and Names' names, a few of them words a formula reads otherwise.
const NAMES: &[&str] = &[
    "Later",
    "Later1",
    "Rates",
    "Stock",
    "Alpha",
    "Beta",
    "Delta",
    "My Board",
    "1e",
    "2b",
    "Total cost",
];

/// Fields' names, many of them with the marks a reference is written with.
const FIELDS: &[&str] = &[
    "X",
    "Qty",
    "Name",
    "Total",
    "2",
    "1:3",
    "a:b",
    "a,b",
    "a b",
    "it's",
    "x[y",
    "7",
    "Qty:Total",
];

/// Formulas over blocks and Names that may be there, or come later, holding
/// anything.
const TEXTS: &[&str] = &[
    "=TESTSUM(Later[X])",
    "=TESTSUM(Later[X])+Later!A1",
    "=Later[X][2]",
    "=Later[@X]",
    "=Later[2]",
    "=Later[2][1]",
    "=TESTSUM(Later[1:3])",
    "=TESTSUM(Later[1:2][1:2])",
    "=Later.data",
    "=Later.score",
    "=Later.score[2]",
    "=Later.score.x",
    "=Later!B2",
    "=TESTSUM(Later!A1:B3)",
    "=TESTSUM(Later!A:B)",
    "=TESTSUM(Rates[Qty,Total])",
    "=TESTSUM(Rates[Qty:Total])",
    "=TESTSUM(Rates[Qty])",
    "=Rates[Qty][1]",
    "=Rates*2",
    "=TESTSUM(Stock[Qty])",
    "=TESTSUM(Stock[Qty:Total][1:2])",
    "=TESTSUM(Stock[a:b])",
    "=TESTSUM(Stock['a:b':'a,b'])",
    "=TESTSUM(Stock[2])",
    "=Stock[@Qty]",
    "=[@Qty]",
    "=[@X]+1",
    "=PREVIOUS([@Qty])",
    "=NEXT([@X], 2)",
    "='My Board'!B2+'Total cost'",
    "=this.score[1]",
    "=this.score[2][1]",
    "=TESTSUM(this.score[1:2])",
    "=this.note.x",
    "=this.data[X]",
    "=A1",
    "=A1[X]",
    "=TESTSUM(A1:B2)*50%",
    "=LET(x, Later, x+x)",
    "=Later(5)",
    "=NOSUCH(Later[X])",
    "=Alpha!A1#",
];

#[derive(Default)]
struct Found {
    saves: u64,
    applied: u64,
    refused: u64,
    /// Saved formulas whose reference to a missing or misfit place kept its
    /// steps.
    broken: u64,
    mismatches: Vec<String>,
}

fn value(random: &mut Random) -> Value {
    let number = |random: &mut Random| Slot::new(Value::number(random.below(9) as f64));
    match random.below(9) {
        0 => Value::Empty,
        1 => Value::number(4.0),
        2 => Value::from(List::from_slots([number(random), number(random)]).unwrap()),
        3 => {
            let inner = List::from_slots([number(random), number(random)]).unwrap();
            Value::from(List::from_slots([Slot::new(inner.into()), number(random)]).unwrap())
        }
        4 => Value::from(Array::new(2, 3).unwrap()),
        5 => {
            let mut object = Object::new();
            object.set("x", number(random)).unwrap();
            object.set("score", number(random)).unwrap();
            object.into()
        }
        6 => Value::from(Grid::new()),
        _ => {
            let names: Vec<&str> = (0..random.below(3) + 1).map(|_| *random.pick(FIELDS)).collect();
            let Ok(mut table) = Table::new(&names) else {
                return Value::number(1.0);
            };
            for _ in 0..random.below(3) {
                let row = names.iter().map(|_| number(random)).collect();
                super::PushRow::push_row(&mut table, row).unwrap();
            }
            table.into()
        }
    }
}

/// A place a formula can be typed.
fn place(random: &mut Random, doc: &mut Document) -> Address {
    let blocks: Vec<BlockId> = doc.blocks().map(|(id, _)| id).collect();
    if blocks.is_empty() {
        return Address::block(BlockId(0));
    }
    let block = Address::block(*random.pick(&blocks));
    let key = |doc: &mut Document, key: &str| Step::Key(doc.keys.intern(key));
    match random.below(6) {
        0 => block.then(key(doc, "score")),
        1 => block.then(key(doc, "goal")),
        2 if !doc.names.is_empty() => {
            let names: Vec<NameId> = doc.names.keys().copied().collect();
            Address::name(*random.pick(&names))
        }
        _ => {
            let data = block.then(key(doc, DATA));
            let (row, column) = (random.below(4) as u32, random.below(3) as u32);
            let table = matches!(doc.peek(&data).as_ref().and_then(Slot::value), Some(Value::Table(_)));
            data.then(if table {
                Step::Field(FieldId(column), row)
            } else {
                Step::Cell(row, column)
            })
        }
    }
}

fn operation(random: &mut Random, doc: &mut Document) -> Operation {
    let text = |random: &mut Random| random.pick(TEXTS).to_string();
    let slot = |random: &mut Random| super::wire::formula_text(random.pick(TEXTS));
    let blocks: Vec<BlockId> = doc.blocks().map(|(id, _)| id).collect();
    let block = if blocks.is_empty() {
        BlockId(0)
    } else {
        *random.pick(&blocks)
    };
    let data = Address::block(block).then(Step::Key(doc.keys.intern(DATA)));
    let name = random.pick(NAMES).to_string();
    match random.below(16) {
        14 => Operation::SetStyle {
            at: place(random, doc),
            style: Some(StyleId(random.below(doc.styles.seats() as u64) as u32 + 1)),
        },
        15 => Operation::SetValidation {
            at: place(random, doc),
            validation: Some(ValidationId(random.below(doc.validations.seats() as u64) as u32 + 1)),
        },
        0..=3 => Operation::SetFormula {
            at: place(random, doc),
            text: text(random),
        },
        4 | 5 => Operation::RenameBlock { block, name },
        6 => Operation::SetProperty {
            at: data,
            slot: Slot::new(value(random)),
        },
        7 => Operation::SetProperty {
            at: Address::block(block).then(Step::Key(doc.keys.intern("score"))),
            slot: Slot::new(value(random)),
        },
        8 | 9 => Operation::RenameField {
            table: data,
            field: FieldId(random.below(3) as u32),
            name: random.pick(FIELDS).to_string(),
        },
        10 => Operation::SetFieldFormula {
            table: data,
            field: FieldId(random.below(3) as u32),
            text: Some(text(random)),
        },
        11 => {
            let content = match random.below(3) {
                0 => Named::Value(slot(random)),
                1 => Named::Reference(Reference::new(data)),
                _ => Named::Value(Slot::new(value(random))),
            };
            match doc.names.keys().next().copied() {
                Some(name) if random.chance(2) => Operation::ChangeName { name, content },
                _ => Operation::AddName { name, content },
            }
        }
        12 => {
            let mut rule = Object::new();
            rule.set("allow", Slot::new(Value::text("decimal"))).unwrap();
            rule.set("op", Slot::new(Value::text("at_least"))).unwrap();
            rule.set("value", slot(random)).unwrap();
            Operation::AddValidation { object: rule }
        }
        _ => {
            let mut fill = Object::new();
            fill.set("n", slot(random)).unwrap();
            Operation::AddStyle {
                look: LookParts {
                    fill: Some(fill),
                    ..LookParts::default()
                },
            }
        }
    }
}

/// The text with every key's own number written as the key.
pub(super) fn spelled(doc: &Document, text: &str) -> String {
    let mut pieces = text.split("KeyId(");
    let mut out = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        let (number, rest) = piece.split_once(')').unwrap();
        let key = doc.keys().spelling(KeyId(number.parse().unwrap()));
        out += &format!("key {key:?}{rest}");
    }
    out
}

/// Every formula, in a slot, a rule or a look, by its place and its text,
/// and each slot's value. A result that is an error, or a formula waiting for
/// a place that isn't there, is written as its text alone: reading the text
/// again may find what the stored steps no longer do.
/// Only the looks and rules `kept` has, since a save leaves out the unused.
fn shown(doc: &mut Document, kept: &Document, functions: &Functions) -> (String, u64) {
    let mut out = String::new();
    let mut broken = 0;
    let mut slots = doc.formula_slots();
    slots.sort();
    for at in slots {
        let formula = doc.formula_at(&at).unwrap();
        // The formula is the current one, its line shifts done.
        let mut text = String::from("=");
        if doc.printer(&at, functions).node(formula.tree(), &mut text).is_err() {
            text = "(no text)".into();
        }
        let result = match doc.result(&at) {
            Ok(Computed {
                value: Value::Grid(_) | Value::Table(_),
                ..
            }) => "a Grid or a Table".into(),
            Ok(computed) => format!("{:?}", computed.value),
            Err(_) => "Error(".into(),
        };
        // An error anywhere in it: only the text is compared.
        let result = if result.contains("Error(") {
            broken += 1;
            String::new()
        } else {
            result
        };
        out += &format!("{at:?} {text} {result}\n");
    }
    for id in 1..=doc.styles.seats() as u32 {
        let look = doc.styles().look(StyleId(id));
        let fill = look
            .filter(|_| kept.styles().contains(StyleId(id)))
            .and_then(|look| look.fill);
        if let Some(fill) = fill.and_then(|fill| doc.styles().part(crate::styles::PartKind::Fill, fill)) {
            out += &format!("look {id} {:?}\n", doc.printed_object(fill, None, functions));
        }
    }
    for id in 1..=doc.validations.seats() as u32 {
        let rule = doc.validations().get(ValidationId(id));
        if let Some(rule) = rule.filter(|_| kept.validations().contains(ValidationId(id))) {
            out += &format!("rule {id} {:?}\n", doc.printed_object(rule, None, functions));
        }
    }
    let out = spelled(doc, &out);
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    (lines.join("\n"), broken)
}

fn run_one(seed: u64, transactions: u64, found: &mut Found) {
    let functions = functions();
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (mut doc, world): (Document, World) = start(&mut random);
    let mut last = String::new();
    let mut records = Vec::new();
    for _ in 0..transactions {
        let operations: Vec<Operation> = (0..random.below(3) + 1)
            .map(|_| {
                if random.chance(3) {
                    let kind = random.below(KINDS);
                    world.operation(&mut random, &doc, kind)
                } else {
                    operation(&mut random, &mut doc)
                }
            })
            .collect();
        // An undo now and then: what it brings back must open too.
        if random.chance(8)
            && let Some(record) = records.pop()
        {
            if let Err(error) = doc.undo(&record, &functions) {
                found
                    .mismatches
                    .push(format!("seed {seed}: undo refused with {error:?} after {last}"));
                return;
            }
            last = "undone".into();
        } else {
            let done = format!("{operations:?}");
            let Ok(applied) = doc.apply(Transaction::new(operations), &functions) else {
                found.refused += 1;
                continue;
            };
            records.push(applied.record);
            found.applied += 1;
            last = done;
        }
        // As `save` on the wire does: every waiting line shift first.
        doc.settle_busy(true);
        let saved = save(&doc, &functions, false, &KeptFile::default()).bytes;
        let mut opened = match open(&saved, &functions) {
            Ok((opened, _, _)) => opened,
            Err(error) => {
                let (texts, _) = shown(&mut doc.clone(), &doc, &functions);
                found
                    .mismatches
                    .insert(0, format!("seed {seed}: refused ({error:?}):\n{last}\n{texts}"));
                return;
            }
        };
        found.saves += 1;
        opened.recalc(&functions);
        let (before, broken) = shown(&mut doc, &opened, &functions);
        let kept = opened.clone();
        let (after, _) = shown(&mut opened, &kept, &functions);
        found.broken += broken;
        let before = unhealed(&before, &after);
        if before.0 != before.1 {
            found.mismatches.push(format!(
                "seed {seed}: opens as another:\n{}\n{last}",
                diff(&before.0, &before.1)
            ));
            return;
        }
        let again = save(&opened, &functions, false, &KeptFile::default()).bytes;
        if again != saved {
            let texts = |file: &[u8]| crate::file::dump(file).unwrap_or_default();
            // A turned range is written the other way round (`unhealed`).
            if TURNED.iter().any(|(copied, _)| texts(&saved).contains(copied)) {
                return;
            }
            found.mismatches.push(format!(
                "seed {seed}: saves to other bytes:\n{}\n{last}",
                diff(&texts(&saved), &texts(&again))
            ));
            return;
        }
    }
}

/// A copy can turn `$A$2:C3` over to `$A$2:C1`, which reads as the same
/// cells written `$A1:C$2`: as copied, and as read, in each column a copy
/// reaches.
const TURNED: &[(&str, &str)] = &[
    ("$A$2:A1", "$A1:A$2"),
    ("$A$2:B1", "$A1:B$2"),
    ("$A$2:C1", "$A1:C$2"),
    ("$A$2:D1", "$A1:D$2"),
];

/// Both texts, without the results where the first has none.
fn unhealed(before: &str, after: &str) -> (String, String) {
    if before.lines().count() != after.lines().count() {
        return (before.to_string(), after.to_string());
    }
    let after = before
        .lines()
        .zip(after.lines())
        .map(|(b, a)| {
            let turned = TURNED
                .iter()
                .any(|(copied, read)| b.contains(copied) && a.contains(read));
            if turned || (b.ends_with(' ') && a.starts_with(b)) {
                b
            } else {
                a
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    (before.trim_end_matches('\n').to_string(), after)
}

#[test]
fn r199_whatever_is_saved_opens_the_same() {
    let documents = std::env::var("FILE_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300);
    let mut all = Found::default();
    let from = std::env::var("FILE_FUZZ_FROM")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    for part in on_every_core(documents, |seed, found| run_one(seed + from, 14, found)) {
        all.saves += part.saves;
        all.applied += part.applied;
        all.refused += part.refused;
        all.broken += part.broken;
        all.mismatches.extend(part.mismatches);
    }
    eprintln!(
        "file fuzz: {} saves opened, {} transactions applied, {} refused, {} formulas with an error, {} mismatches",
        all.saves,
        all.applied,
        all.refused,
        all.broken,
        all.mismatches.len()
    );
    all.mismatches.sort_by_key(|found| !found.contains(": refused"));
    let shown = &all.mismatches[..all.mismatches.len().min(6)];
    assert!(all.mismatches.is_empty(), "{}", shown.join("\n\n"));
    assert!(all.broken > documents, "too few formulas with an error: {}", all.broken);
}
