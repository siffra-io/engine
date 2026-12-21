//! The conditional aggregates read their ranges in place, and a
//! criteria range met again in a run through an index of each value's
//! positions (R171). Every answer must match what plain scans give, with
//! errors, nested values, spills, text in either case, edits and row
//! shifts.
//!
//! `cargo test criteria_index` runs a short pass. Set
//! `CRITERIA_FUZZ=<documents>` for a longer one.

use super::recalc::Sheet;
use crate::lines::{Axis, LineShift};
use crate::*;

/// A small deterministic random source (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

const ROWS: u64 = 40;
const FORMULAS: u64 = 10;

/// A criteria cell's input: a number, text in either case, a formula, an
/// error, a boolean, text of nothing, a spill or nothing.
fn key(random: &mut Random) -> String {
    match random.below(12) {
        0 | 1 => String::new(),
        2 if random.below(6) == 0 => "=1/0".into(),
        3 if random.below(10) == 0 => format!("=SEQUENCE({})", random.below(3) + 1),
        4 => format!("={}+0", random.below(5)),
        5 => "=1=1".into(),
        6 => "=\"\"".into(),
        7 => format!("K{}", random.below(5)),
        8 => format!("k{}", random.below(5)),
        _ => format!("{}", random.below(5)),
    }
}

/// A value cell's input: mostly numbers.
fn amount(random: &mut Random) -> String {
    match random.below(16) {
        0 => String::new(),
        1 if random.below(4) == 0 => "=1/0".into(),
        2 if random.below(4) == 0 => "text".into(),
        _ => format!("{}", random.below(100)),
    }
}

fn criterion(random: &mut Random) -> String {
    match random.below(10) {
        0 => format!("{}", random.below(6)),
        1 => format!("\"K{}\"", random.below(6)),
        2 => format!("\"k{}\"", random.below(6)),
        3 => format!("\">{}\"", random.below(5)),
        4 => format!("\"<>K{}\"", random.below(5)),
        5 => "\"K*\"".into(),
        6 => "TRUE".into(),
        7 => "\"\"".into(),
        _ => format!("$F${}", random.below(3) + 1),
    }
}

fn formula(random: &mut Random) -> String {
    let a = format!("$A$1:$A${ROWS}");
    let b = format!("$B$1:$B${ROWS}");
    let c = format!("$C$1:$C${ROWS}");
    let (x, y) = (criterion(random), criterion(random));
    match random.below(9) {
        0 => format!("=COUNTIF({a},{x})"),
        1 => format!("=SUMIF({a},{x},{b})"),
        2 => format!("=AVERAGEIF({a},{x},{b})"),
        3 => format!("=COUNTIFS({a},{x},{c},{y})"),
        4 => format!("=SUMIFS({b},{a},{x},{c},{y})"),
        5 => format!("=AVERAGEIFS({b},{c},{y},{a},{x})"),
        6 => format!("=MAXIFS({b},{a},{x})"),
        7 => format!("=MINIFS({b},{a},{x},{c},{y})"),
        _ => format!("=SUMIF({a},{x})"),
    }
}

/// The same inputs in two sheets: indexes on in the first, off in the
/// second.
struct Pair(Sheet, Sheet);

impl Pair {
    fn new() -> Pair {
        let mut pair = Pair(Sheet::new(), Sheet::new());
        pair.0.functions = crate::shapes::shaped();
        pair.1.functions = crate::shapes::shaped();
        pair.1.doc.calc.indexes.off = true;
        pair
    }

    fn put(&mut self, at: &str, input: &str) {
        self.0.put(at, input);
        self.1.put(at, input);
    }

    fn shift(&mut self, shift: LineShift) {
        for sheet in [&mut self.0, &mut self.1] {
            let block = sheet.sheet;
            let operation = match shift {
                LineShift::Insert { at, count } => Operation::InsertLines {
                    block,
                    axis: Axis::Rows,
                    at,
                    count,
                },
                LineShift::Delete { at, count } => Operation::DeleteLines {
                    block,
                    axis: Axis::Rows,
                    at,
                    count,
                },
            };
            sheet
                .doc
                .apply(Transaction::new(vec![operation]), &sheet.functions.clone())
                .unwrap();
        }
    }

    #[track_caller]
    fn agree(&mut self, step: &str) {
        self.0.recalc();
        self.1.recalc();
        for row in 1..=FORMULAS {
            let at = format!("E{row}");
            let (a, b) = (self.0.answer(&at), self.1.answer(&at));
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "{at} after {step}");
        }
    }
}

#[test]
fn criteria_index_answers_as_a_scan() {
    let mut pair = Pair::new();
    for row in 1..=ROWS {
        pair.put(&format!("A{row}"), &format!("K{}", row % 4));
        pair.put(&format!("B{row}"), &format!("{row}"));
        pair.put(&format!("C{row}"), &format!("{}", row % 3));
    }
    pair.put("E1", &format!("=SUMIF(A1:A{ROWS},\"k1\",B1:B{ROWS})"));
    pair.put("E2", &format!("=COUNTIF(A1:A{ROWS},\"K2\")"));
    pair.put("E3", &format!("=SUMIFS(B1:B{ROWS},A1:A{ROWS},\"K3\",C1:C{ROWS},0)"));
    pair.agree("first run");
    assert!(pair.0.doc.calc.indexes.made >= 1);
    // 1+5+...+37 and the K2 rows.
    assert_eq!(pair.0.number("E1"), 190.0);
    assert_eq!(pair.0.number("E2"), 10.0);
    // An error after the matches: met where it is, after them.
    pair.put("B33", "x");
    pair.put("A35", "=1/0");
    pair.agree("an error in the criteria range");
    assert_eq!(pair.0.value("E1").error_kind(), Some(ErrorKind::Value));
    assert_eq!(pair.0.value("E2").error_kind(), Some(ErrorKind::Div0));
    // Before every match.
    pair.put("A1", "=1/0");
    pair.agree("an error first");
    assert_eq!(pair.0.value("E1").error_kind(), Some(ErrorKind::Div0));
}

/// Random criteria columns, criteria and edits: with indexes or without,
/// every conditional aggregate answers the same.
#[test]
fn criteria_index_fuzz() {
    let documents: u64 = std::env::var("CRITERIA_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(12);
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut indexed = 0;
    for document in 0..documents {
        let mut pair = Pair::new();
        for row in 1..=ROWS {
            let (a, b, c) = (key(&mut random), amount(&mut random), key(&mut random));
            pair.put(&format!("A{row}"), &a);
            pair.put(&format!("B{row}"), &b);
            pair.put(&format!("C{row}"), &c);
        }
        for row in 1..=3 {
            let input = key(&mut random);
            pair.put(&format!("F{row}"), &input);
        }
        for row in 1..=FORMULAS {
            let input = formula(&mut random);
            pair.put(&format!("E{row}"), &input);
        }
        pair.agree(&format!("document {document}"));
        for step in 0..10 {
            match random.below(6) {
                0 => {
                    let input = key(&mut random);
                    pair.put(&format!("F{}", random.below(3) + 1), &input);
                }
                1 => pair.shift(LineShift::Insert {
                    at: random.below(ROWS) as u32,
                    count: 1,
                }),
                2 => pair.shift(LineShift::Delete {
                    at: random.below(ROWS) as u32,
                    count: 1,
                }),
                3 => {
                    let input = amount(&mut random);
                    pair.put(&format!("B{}", random.below(ROWS) + 1), &input);
                }
                _ => {
                    let input = key(&mut random);
                    let column = if random.below(2) == 0 { "A" } else { "C" };
                    pair.put(&format!("{column}{}", random.below(ROWS) + 1), &input);
                }
            }
            pair.agree(&format!("document {document} step {step}"));
        }
        indexed += usize::from(pair.0.doc.calc.indexes.made > 0);
    }
    assert!(
        indexed * 2 > documents as usize,
        "{indexed} of {documents} documents built an index"
    );
}
