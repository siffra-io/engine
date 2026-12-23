//! Step 7 "done when": every command and answer round-trips through bytes,
//! and bytes that don't read answer an error, never a panic.
//!
//! The round trip runs step 8's random transactions (`undo_fuzz`) through
//! the language: each request is written, read back and written again to
//! the same bytes; the engine answers it from the bytes, and the document it
//! ends with equals, exactly, one that took the transaction directly. Every
//! answer is read back and written again to the same bytes too. Then every
//! sealed record is undone and redone through bytes. Between transactions,
//! every question is asked at random places.
//!
//! `cargo test wire_fuzz` runs a short pass. `WIRE_FUZZ=<documents>` runs a
//! longer one; `WIRE_DECODE=<messages>` sets the decoder fuzz's count.

use super::fingerprint::fingerprint;
use super::recalc::functions;
use super::undo_fuzz::{KINDS, Random, add_and_fill, diff, feeds_back, start, with_new_ids};
use crate::address::Keys;
use crate::document::DATA;
use crate::wire::codes::{find, lane};
use crate::wire::reply::{read_reply, write_reply};
use crate::wire::request::{read_request, write_request};
use crate::*;

fn clock() -> f64 {
    0.0
}

#[derive(Default)]
struct Tally {
    documents: u64,
    requests: u64,
    unwritable: u64,
    applied: u64,
    refused: u64,
    questions: [u64; 7],
    undone: u64,
    /// Applied transactions that touched a calculated field (R239).
    calculated: u64,
    mismatches: Vec<String>,
}

/// Writes a request, reads it back and writes it again: the same bytes.
fn round_trip_request(request: &Request, id: u32, keys: &Keys, tally: &mut Tally) -> Option<Vec<u8>> {
    let bytes = match write_request(request, id, keys) {
        Ok(bytes) => bytes,
        Err(_) => {
            tally.unwritable += 1;
            return None;
        }
    };
    let mut copy = keys.clone();
    let (read_id, read) = read_request(&bytes, &mut copy).expect("a written request reads");
    assert_eq!(read_id, id);
    let again = write_request(&read, id, &copy).expect("a read request writes");
    if again != bytes {
        tally
            .mismatches
            .push(format!("request bytes differ after a round trip:\n{request:?}"));
    }
    tally.requests += 1;
    Some(bytes)
}

/// Reads an answer back and writes it again: the same bytes.
fn round_trip_answer(bytes: &[u8], id: u32, keys: &Keys, tally: &mut Tally) -> Reply {
    let mut copy = keys.clone();
    let (read_id, reply) = read_reply(bytes, &mut copy).expect("an answer reads");
    assert_eq!(read_id, id, "the answer carries its request's id");
    if write_reply(&reply, id, &copy).ok().as_deref() != Some(bytes) {
        tally
            .mismatches
            .push(format!("answer bytes differ after a round trip:\n{reply:?}"));
    }
    reply
}

fn questions(random: &mut Random, doc: &Document) -> Vec<Asked> {
    let blocks: Vec<BlockId> = doc.blocks().map(|(id, _)| id).collect();
    let block = blocks
        .get(random.below(blocks.len() as u64 + 1) as usize)
        .copied()
        .unwrap_or(BlockId(3));
    let data = doc.keys().id(DATA).unwrap_or(KeyId(0));
    let cell = Address::block(block)
        .then(Step::Key(data))
        .then(Step::Cell(random.below(7) as u32, random.below(5) as u32));
    let r = random.below(5) as u32;
    let c = random.below(4) as u32;
    vec![
        Asked::Outline,
        Asked::Window(WindowAsk {
            block,
            rows: (r, r + random.below(8) as u32),
            columns: (c, c + random.below(4) as u32),
            lanes: random.below(u64::from(lane::ALL) + 1) as u8,
        }),
        Asked::CellInfo(cell.clone()),
        Asked::Resolve {
            text: ["A1:B4", "Beta!A1", "Gamma.orders[Qty]", "Rates", "Nope", "B3#", "1+"][random.below(7) as usize]
                .to_string(),
            at: cell.clone(),
        },
        Asked::Evaluate {
            text: [
                "=A1+1",
                "=TESTSUM(A1:B4)",
                "=Gamma.score",
                "=1/0",
                "=(",
                "=TESTSEQ(3)",
                "=[\"a\", 2, TRUE]",
            ][random.below(7) as usize]
                .to_string(),
            // R160: now and then with a trial value in the cell.
            overrides: if random.chance(3) {
                vec![(cell.clone(), Value::number(random.below(9) as f64))]
            } else {
                Vec::new()
            },
            at: cell,
        },
        Asked::Find(FindAsk {
            text: ["t", "n", "A1", "x", ""][random.below(5) as usize].to_string(),
            options: random.below(u64::from(find::ALL) + 1) as u8,
            within: random.chance(2).then(|| Address::block(block)),
        }),
        // R147: a validation that may not be there.
        Asked::Uses(crate::slot::ValidationId(random.below(4) as u32)),
    ]
}

/// A named range of a random shape (gate 7): whole lines and fields (open
/// to the end), single positions and spans. Each must come back
/// exactly; a span of one element position can't go yet.
fn named_range(random: &mut Random, doc: &Document) -> Operation {
    let blocks: Vec<BlockId> = doc.blocks().map(|(id, _)| id).collect();
    let block = blocks.first().copied().unwrap_or(BlockId(0));
    let data = doc.keys().id(DATA).unwrap_or(KeyId(0));
    let span = |random: &mut Random| {
        let (a, b) = (random.below(6) as u32, random.below(6) as u32);
        (a.min(b), a.max(b))
    };
    let lines = |random: &mut Random| {
        let (a, b) = span(random);
        Extent::Lines(Coord::Absolute(a), Coord::Absolute(b))
    };
    // Every one/span mix on both axes, spans of one included.
    let bracket = |random: &mut Random, one: bool| {
        let (a, b) = span(random);
        match (one, random.below(3)) {
            (true, _) => Bracket::One(a),
            (false, 0) => Bracket::Span(a, a),
            (false, _) => Bracket::Span(a, b),
        }
    };
    let mut target = Address::block(block).then(Step::Key(data));
    let range = match random.below(9) {
        8 => {
            // A spill is of one cell (byte 3).
            target = target.then(Step::Cell(random.below(6) as u32, random.below(6) as u32));
            RangePart::Spill
        }
        6 => RangePart::Cells {
            rows: lines(random),
            columns: Extent::Whole,
        },
        7 => RangePart::Cells {
            rows: Extent::Whole,
            columns: Extent::Whole,
        },
        0 => RangePart::Cells {
            rows: lines(random),
            columns: lines(random),
        },
        1 => RangePart::Cells {
            rows: Extent::Whole,
            columns: lines(random),
        },
        2 => RangePart::Items(span(random).0, span(random).1.max(5)),
        3 => {
            let (rows_one, columns_one) = [(true, false), (false, true), (false, false)][random.below(3) as usize];
            RangePart::Elements(bracket(random, rows_one), bracket(random, columns_one))
        }
        4 => RangePart::Rows(FieldId(1), Some(span(random))),
        _ => RangePart::Rows(FieldId(1), None),
    };
    Operation::AddName {
        name: ["Picked", "Chosen"][random.below(2) as usize].to_string(),
        content: Named::Reference(Reference {
            target,
            range: Some(range),
            deleted: false,
        }),
    }
}

/// A formula's text inside a value: in a validation object or a look
/// (checked against a cell), a block property or a named value. Some don't compile, and refuse the
/// transaction.
fn formula_inside(random: &mut Random, doc: &Document, key: KeyId) -> Operation {
    let text = [
        "=A1*2",
        "=Gamma.score+1",
        "=TESTSUM(A1:B4)",
        "=(",
        "=1/0",
        "=Nowhere",
        "=B1>0",
    ][random.below(7) as usize];
    let slot = Slot {
        input: crate::slot::Input::Text(text.to_string()),
        style: None,
        validation: None,
    };
    let mut object = Object::new();
    object.set("allow", Slot::new(Value::text("custom"))).unwrap();
    object.set("custom", slot.clone()).unwrap();
    let block = doc.blocks().map(|(id, _)| id).next().unwrap_or(BlockId(0));
    match random.below(4) {
        0 => Operation::AddValidation { object },
        // A look's formula is checked against a cell too.
        3 => Operation::AddStyle {
            look: crate::styles::LookParts {
                font: Some(object),
                ..Default::default()
            },
        },
        1 => Operation::SetProperty {
            at: Address::block(block).then(Step::Key(key)),
            slot: Slot::new(Value::from(List::from_slots(vec![slot]).unwrap())),
        },
        _ => Operation::AddName {
            name: "Rule".to_string(),
            content: Named::Value(slot),
        },
    }
}

fn run_one(seed: u64, transactions: u64, tally: &mut Tally) {
    let functions = functions();
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (mut doc, world) = start(&mut random);
    // A property key for formulas inside values.
    let extra = doc.keys.intern("extra");
    // The opening row's keys (R242), so the twin knows them by the same ids:
    // the questions below, which only the engine is asked, can name them first.
    for name in ["_opening", "f0", "f1", "f2"] {
        doc.keys.intern(name);
    }
    let mut twin = doc.clone();
    let mut engine = Engine::over(doc, functions.clone(), clock);
    let mut prints = vec![fingerprint(engine.document_mut())];
    let mut records = Vec::new();
    let mut id = 0u32;
    for _ in 0..transactions {
        let mut operations = Vec::new();
        for _ in 0..random.below(4) + 1 {
            let kind = random.below(KINDS);
            operations.push(world.operation(&mut random, engine.document(), kind));
        }
        if random.chance(10) {
            operations = add_and_fill(&mut random, &world);
        }
        if random.chance(5) {
            operations.push(named_range(&mut random, engine.document()));
        }
        if random.chance(5) {
            operations.push(formula_inside(&mut random, engine.document(), extra));
        }
        with_new_ids(&mut random, &mut operations);
        let calculated = world.touches_calculated(engine.document(), &operations);
        let request = Request::Apply(Transaction::new(operations.clone()));
        id += 1;
        let keys = engine.document().keys().clone();
        let Some(bytes) = round_trip_request(&request, id, &keys, tally) else {
            continue;
        };
        let answer = engine.answer(&bytes);
        let reply = round_trip_answer(&answer, id, &engine.document().keys().clone(), tally);
        let direct = twin.apply(Transaction::new(operations), &functions);
        let applied = match (reply, direct) {
            (Reply::Apply(Ok(changes)), Ok(_)) => {
                tally.applied += 1;
                tally.calculated += u64::from(calculated);
                records.push(changes.record);
                true
            }
            (Reply::Apply(Err(a)), Err(b)) if a.kind() == b.kind() => {
                tally.refused += 1;
                false
            }
            (got, want) => {
                tally
                    .mismatches
                    .push(format!("seed {seed}: through bytes {got:?}, directly {want:?}"));
                return;
            }
        };
        let now = fingerprint(engine.document_mut());
        let want = fingerprint(&mut twin);
        if now != want {
            tally
                .mismatches
                .push(format!("seed {seed}: documents differ:\n{}", diff(&want, &now)));
            return;
        }
        if applied {
            prints.push(now);
        }
        // Every question, at random places.
        let asked = questions(&mut random, engine.document());
        id += 1;
        let keys = engine.document().keys().clone();
        if let Some(bytes) = round_trip_request(&Request::Ask(asked), id, &keys, tally) {
            let answer = engine.answer(&bytes);
            let keys = engine.document().keys().clone();
            if let Reply::Ask(answers) = round_trip_answer(&answer, id, &keys, tally) {
                for (kind, told) in answers {
                    if told.is_ok() {
                        tally.questions[usize::from(kind.number() - 1)] += 1;
                    }
                }
            }
        }
    }
    if prints.iter().any(|print| feeds_back(print)) {
        return;
    }
    tally.documents += 1;
    for (n, record) in records.iter().enumerate().rev() {
        id += 1;
        let keys = engine.document().keys().clone();
        let bytes = round_trip_request(&Request::Undo(record.clone()), id, &keys, tally).expect("undo writes");
        let answer = engine.answer(&bytes);
        match round_trip_answer(&answer, id, &engine.document().keys().clone(), tally) {
            Reply::Undo(Ok(_)) => tally.undone += 1,
            other => {
                tally
                    .mismatches
                    .push(format!("seed {seed}: undo {n} through bytes: {other:?}"));
                return;
            }
        };
        let now = fingerprint(engine.document_mut());
        if now != prints[n] {
            tally
                .mismatches
                .push(format!("seed {seed}: undo {n}:\n{}", diff(&prints[n], &now)));
            return;
        }
    }
    for (n, record) in records.iter().enumerate() {
        id += 1;
        let keys = engine.document().keys().clone();
        let bytes = round_trip_request(&Request::Redo(record.clone()), id, &keys, tally).expect("redo writes");
        let answer = engine.answer(&bytes);
        if !matches!(
            round_trip_answer(&answer, id, &engine.document().keys().clone(), tally),
            Reply::Redo(Ok(_))
        ) {
            tally
                .mismatches
                .push(format!("seed {seed}: redo {n} refused through bytes"));
            return;
        }
        let now = fingerprint(engine.document_mut());
        if now != prints[n + 1] {
            tally
                .mismatches
                .push(format!("seed {seed}: redo {n}:\n{}", diff(&prints[n + 1], &now)));
            return;
        }
    }
}

#[test]
fn r112_random_transactions_and_questions_round_trip_through_bytes() {
    let documents = std::env::var("WIRE_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40);
    let mut tally = Tally::default();
    for seed in 1..=documents {
        run_one(seed, 12, &mut tally);
    }
    if documents > 40 {
        eprintln!(
            "wire fuzz: {} documents, {} requests round-tripped ({} not writable), {} applied, {} refused, \
             questions answered ok by kind {:?}, {} records undone and redone through bytes, \
             {} transactions touching a calculated field, {} mismatches",
            tally.documents,
            tally.requests,
            tally.unwritable,
            tally.applied,
            tally.refused,
            tally.questions,
            tally.undone,
            tally.calculated,
            tally.mismatches.len()
        );
    }
    assert!(tally.mismatches.is_empty(), "{}", tally.mismatches.join("\n\n"));
    assert!(tally.applied > documents, "too few transactions went through");
    assert!(tally.undone > 0, "no record was undone through bytes");
    assert!(
        tally.questions.iter().all(|&n| n > 0),
        "a question never answered ok: {:?}",
        tally.questions
    );
}

/// Mutates good messages and makes up bad ones: every one gets an answer
/// that reads, and nothing panics.
#[test]
fn bytes_that_dont_read_answer_an_error_and_never_panic() {
    let messages = std::env::var("WIRE_DECODE")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(4_000u64);
    let mut random = Random(0x5EED_CAFE);
    let (doc, world) = start(&mut random);
    let mut engine = Engine::over(doc.clone(), functions(), clock);
    let mut seeds: Vec<Vec<u8>> = Vec::new();
    for kind in 0..KINDS {
        let mut operation = world.operation(&mut random, engine.document(), kind);
        // Changed bytes can ask for far more than anyone would. A copy of
        // 2,000 rows by 4,000 fields makes eight million cells in a Table,
        // which stores every one, so copies go into a Grid, which stores
        // only the filled ones. A fill of 268 million rows is written out
        // before it is refused, so fills go to a block that isn't a Grid.
        match &mut operation {
            Operation::CopyCells { to, .. } | Operation::MoveCells { to, .. } => *to = BlockId(0),
            Operation::Fill { block, .. } => *block = BlockId(2),
            _ => {}
        }
        let request = Request::Apply(Transaction::new(vec![operation]));
        if let Ok(bytes) = write_request(&request, 7, engine.document().keys()) {
            seeds.push(bytes);
        }
    }
    let keys = engine.document().keys().clone();
    let asked = questions(&mut random, engine.document());
    seeds.push(write_request(&Request::Ask(asked), 8, &keys).unwrap());
    seeds.push(write_request(&Request::Undo(vec![1, 2, 3, 4, 5, 6, 7, 8, 9]), 9, &keys).unwrap());
    seeds.push(write_request(&Request::SetBudget(Some(5.0)), 10, &keys).unwrap());
    let mut answered = 0;
    for n in 0..messages {
        // A changed copy can still make a block thousands of lines longer: a
        // new document now and then keeps them from adding up.
        if n % 500 == 0 {
            engine = Engine::over(doc.clone(), functions(), clock);
        }
        let mut bytes = seeds[(n as usize) % seeds.len()].clone();
        match random.below(4) {
            // Flip some bytes.
            0 | 1 => {
                for _ in 0..random.below(4) + 1 {
                    let at = random.below(bytes.len() as u64) as usize;
                    bytes[at] ^= 1 << random.below(8);
                }
            }
            // Cut it short.
            2 => bytes.truncate(random.below(bytes.len() as u64) as usize),
            // Random bytes after a good header.
            _ => {
                let keep = 16.min(bytes.len());
                bytes.truncate(keep);
                for _ in 0..random.below(64) {
                    bytes.push(random.below(256) as u8);
                }
            }
        }
        let answer = engine.answer(&bytes);
        let mut copy = engine.document().keys().clone();
        read_reply(&answer, &mut copy).expect("every answer reads");
        answered += 1;
    }
    if messages > 4_000 {
        eprintln!("decoder fuzz: {answered} bad messages answered, none panicked");
    }
    assert_eq!(answered, messages);
}
