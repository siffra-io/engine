//! R80, R84, R85, R142: random documents with spills, edited at random. After
//! every edit, the results recalculated step by step must match a document
//! with the same inputs calculated from scratch (gate 6).
//!
//! `cargo test spill_fuzz` runs a short pass. Set `SPILL_FUZZ=<documents>`
//! for a longer one.

use std::collections::BTreeMap;

use super::recalc::Sheet;

/// A small deterministic random source (xorshift).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const ROWS: u64 = 6;
const COLUMNS: u64 = 5;

fn cell(random: &mut Random) -> String {
    let column = (b'A' + random.below(COLUMNS) as u8) as char;
    format!("{column}{}", random.below(ROWS) + 1)
}

/// One random input: a number, nothing, a spill down or across, a reader of
/// a cell, a range or a whole spill.
fn input(random: &mut Random) -> String {
    match random.below(9) {
        0 => String::new(),
        1 => format!("{}", random.below(9)),
        2 => format!("=TESTSPILL(TESTSEQ({}))", random.below(4)),
        3 => {
            let n = random.below(3) + 1;
            let items: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
            format!("=TESTSPILL({{{}}})", items.join(","))
        }
        4 => format!("={}+1", cell(random)),
        5 => format!("=TESTSUM({}:{})", cell(random), cell(random)),
        6 => format!("=TESTSUM({}#)", cell(random)),
        7 => format!("=TESTSPILL(TESTSEQ({}))", cell(random)),
        _ => format!("={}", cell(random)),
    }
}

/// Every cell's answer, written out to compare.
fn answers(s: &mut Sheet) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for row in 1..=ROWS + 3 {
        for column in 0..COLUMNS + 3 {
            let name = format!("{}{row}", (b'A' + column as u8) as char);
            let at = s.at(&name);
            let answer = match s.doc.result(&at) {
                Ok(computed) => format!("{:?}", computed.value),
                Err(error) => format!("{error:?}"),
            };
            found.insert(name, answer);
        }
    }
    found
}

/// What a run found: comparisons made, documents where a spill fed itself
/// back until the run gave up (`unspecified`; none since R142 closed ),
/// and mismatches.
struct Found {
    compared: u64,
    feedback: u64,
    mismatches: Vec<String>,
}

fn feeds_back(answers: &BTreeMap<String, String>) -> bool {
    answers.values().any(|answer| answer == "Unspecified(SpillEdges)")
}

fn run(seeds: std::ops::RangeInclusive<u64>, edits: u64) -> Found {
    let mut compared = 0;
    let mut feedback = 0;
    let mut mismatches = Vec::new();
    for seed in seeds {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut s = Sheet::new();
        let mut inputs: BTreeMap<String, String> = BTreeMap::new();
        for _ in 0..edits {
            let at = cell(&mut random);
            let typed = input(&mut random);
            s.put(&at, &typed);
            inputs.insert(at, typed);
            // Now and then several edits before one recalculation.
            if random.below(3) == 0 {
                continue;
            }
            assert!(s.recalc().done);
            let mut fresh = Sheet::new();
            for (at, typed) in &inputs {
                fresh.put(at, typed);
            }
            fresh.recalc();
            compared += 1;
            let (got, want) = (answers(&mut s), answers(&mut fresh));
            if feeds_back(&got) || feeds_back(&want) {
                feedback += 1;
                break;
            }
            if got != want {
                let cells: Vec<String> = got
                    .keys()
                    .filter(|name| got[*name] != want[*name])
                    .map(|name| format!("{name}: {} / {}", got[name], want[name]))
                    .collect();
                mismatches.push(format!("seed {seed}: {cells:?} after {inputs:?}"));
                break;
            }
        }
    }
    Found {
        compared,
        feedback,
        mismatches,
    }
}

#[test]
fn r84_spills_recalculated_step_by_step_match_a_recalculation_from_scratch() {
    let documents = std::env::var("SPILL_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40);
    let found = run(1..=documents, 40);
    if documents > 40 {
        eprintln!(
            "spill fuzz: {documents} documents, {} comparisons, {} gave up, {} mismatches",
            found.compared,
            found.feedback,
            found.mismatches.len()
        );
    }
    let shown = &found.mismatches[..found.mismatches.len().min(3)];
    assert!(found.mismatches.is_empty(), "{}", shown.join("\n"));
    assert_eq!(found.feedback, 0, "a spill fed itself back until the run gave up");
}

/// R142: documents `SPILL_FUZZ=3000` found on main: 60, 109 and
/// 229 answered by history, 1193 gave up (a spill reading a later spill
/// R85 blocks). Each now answers the same whatever the order.
fn seed_matches(seed: u64) {
    let found = run(seed..=seed, 40);
    assert!(found.mismatches.is_empty(), "{}", found.mismatches.join("\n"));
    assert_eq!(found.feedback, 0);
}

#[test]
fn r142_spill_fuzz_seed_60() {
    seed_matches(60);
}

#[test]
fn r142_spill_fuzz_seed_109() {
    seed_matches(109);
}

#[test]
fn r142_spill_fuzz_seed_229() {
    seed_matches(229);
}

#[test]
fn r142_spill_fuzz_seed_1193() {
    seed_matches(1193);
}
