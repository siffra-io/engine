//! R171: the index for repeated exact lookups. Two lookups over the same
//! column in one run build it; every answer must match what plain scans give
//! after edits, formula results that change, inserted and deleted rows,
//! sorts and undo.
//!
//! `cargo test lookup_index` runs a short pass. Set `INDEX_FUZZ=<documents>`
//! for a longer one.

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

const ROWS: u64 = 48;
const LOOKUPS: u64 = 6;

/// A key cell's input: a number, text in either case, a formula, an error,
/// TRUE, a spill down the column or nothing.
fn key(random: &mut Random) -> String {
    match random.below(9) {
        0 => String::new(),
        // Rarely: any spill in the column turns its index off.
        8 if random.below(16) == 0 => format!("=TESTSPILL(TESTSEQ({}))", random.below(3) + 1),
        1 => "=1/0".into(),
        2 => format!("={}+0", random.below(6)),
        3 => "TRUE".into(),
        4 => format!("K{}", random.below(6)),
        5 => format!("k{}", random.below(6)),
        _ => format!("{}", random.below(6)),
    }
}

/// A lookup reading the key column A1:A{ROWS}, forward or reverse, for a
/// number, text or a key in another cell.
fn lookup(random: &mut Random) -> String {
    let key = match random.below(4) {
        0 => format!("{}", random.below(7)),
        1 => format!("\"K{}\"", random.below(7)),
        2 => format!("B{}", random.below(3) + 1),
        _ => format!("{}+0", random.below(7)),
    };
    let order = if random.below(2) == 0 { 1 } else { -1 };
    format!("=TESTXMATCH({key}, $A$1:$A${ROWS}, 0, {order})")
}

/// The same inputs in two sheets: indexes on in the first, off in the
/// second.
struct Pair(Sheet, Sheet);

impl Pair {
    fn put(&mut self, at: &str, input: &str) {
        self.0.put(at, input);
        self.1.put(at, input);
    }

    fn shift(&mut self, shift: LineShift) {
        for sheet in [&mut self.0, &mut self.1] {
            let block = sheet.sheet;
            sheet
                .doc
                .apply(
                    Transaction::new(vec![match shift {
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
                    }]),
                    &sheet.functions.clone(),
                )
                .unwrap();
        }
    }

    #[track_caller]
    fn agree(&mut self, step: &str) {
        self.0.recalc();
        self.1.recalc();
        for row in 1..=LOOKUPS + 2 {
            let at = format!("D{row}");
            let (a, b) = (self.0.answer(&at), self.1.answer(&at));
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "{at} after {step}");
        }
    }
}

#[test]
fn r171_two_lookups_over_one_column_build_an_index_that_answers_as_a_scan() {
    let mut s = Sheet::new();
    for row in 1..=ROWS {
        s.put(&format!("A{row}"), &format!("K{}", row % 10));
    }
    s.put("A40", "=2+3");
    s.put("D1", &format!("=TESTXMATCH(\"k3\", A1:A{ROWS})"));
    s.put("D2", &format!("=TESTXMATCH(\"K3\", A1:A{ROWS}, 0, -1)"));
    s.put("D3", &format!("=TESTXMATCH(5, A1:A{ROWS})"));
    s.put("D4", &format!("=TESTXMATCH(\"none\", A1:A{ROWS})"));
    s.recalc();
    assert!(s.doc.calc.indexes.made >= 1);
    assert!(matches!(s.value("D1"), Value::Literal(Literal::Number(n)) if n == 3.0));
    assert!(matches!(s.value("D2"), Value::Literal(Literal::Number(n)) if n == 43.0));
    assert!(matches!(s.value("D3"), Value::Literal(Literal::Number(n)) if n == 40.0));
    assert_eq!(s.value("D4").error_kind(), Some(ErrorKind::NotAvailable));
    // Nothing is kept after the run.
    assert!(s.doc.calc.indexes.get_any().is_none());
    // An edit: the next run builds again from what is there now.
    s.put("A2", "k3");
    s.recalc();
    assert!(matches!(s.value("D1"), Value::Literal(Literal::Number(n)) if n == 2.0));
    // A key that a formula makes, changed by an edit it reads.
    s.put("B1", "7");
    s.put("A1", "=B1*1");
    s.put("D3", &format!("=TESTXMATCH(7, A1:A{ROWS})"));
    s.recalc();
    assert!(matches!(s.value("D3"), Value::Literal(Literal::Number(n)) if n == 1.0));
    s.put("B1", "8");
    s.recalc();
    assert_eq!(s.value("D3").error_kind(), Some(ErrorKind::NotAvailable));
}

#[test]
fn r171_a_result_written_inside_an_indexed_column_drops_its_index() {
    let mut s = Sheet::new();
    for row in 1..=ROWS {
        s.put(&format!("A{row}"), &format!("{row}"));
    }
    s.put("D1", &format!("=TESTXMATCH(1, A1:A{ROWS})"));
    s.put("D2", &format!("=TESTXMATCH(2, A1:A{ROWS})"));
    s.recalc();
    let column = s.at("A1");
    let container = Address {
        root: column.root,
        path: column.path[..column.path.len() - 1].to_vec(),
    };
    // Build one by hand, then write a result in the column.
    let key = crate::lookup_index::IndexKey {
        container,
        table: false,
        column: 0,
        top: 0,
        rows: ROWS as u32,
        every: false,
    };
    s.doc.want_indexes(vec![key.clone(), key.clone()]);
    assert!(s.doc.calc.indexes.get(&key).is_some());
    // A result in another column, or below the rows, keeps it.
    for other in ["Z5", "A60"] {
        let other = s.at(other);
        s.doc.write(&other, Ok(Value::number(1.0)), None);
        assert!(s.doc.calc.indexes.get(&key).is_some());
    }
    // A result in the column drops it.
    let at = s.at("A5");
    s.doc.write(&at, Ok(Value::number(1.0)), None);
    assert!(s.doc.calc.indexes.get(&key).is_none());
    s.doc.want_indexes(vec![key.clone()]);
    assert!(s.doc.calc.indexes.get(&key).is_some());
    // A spill from another column may land in it: dropped.
    let at = s.at("Z6");
    let spill = crate::calc::Spill {
        area: crate::graph::Rect {
            rows: (5, 5),
            columns: (0, 25),
        },
        placed: true,
    };
    s.doc.write(&at, Ok(Value::number(1.0)), Some(spill));
    assert!(s.doc.calc.indexes.get(&key).is_none());
}

/// Random key columns, lookups and edits: with indexes or without, every
/// lookup answers the same.
#[test]
fn r171_index_fuzz() {
    let documents: u64 = std::env::var("INDEX_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(12);
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut indexed = 0;
    for document in 0..documents {
        let mut pair = Pair(Sheet::new(), Sheet::new());
        pair.1.doc.calc.indexes.off = true;
        for row in 1..=ROWS {
            let input = key(&mut random);
            pair.put(&format!("A{row}"), &input);
        }
        for row in 1..=3 {
            let input = format!("{}", random.below(6));
            pair.put(&format!("B{row}"), &input);
        }
        for row in 1..=LOOKUPS {
            let input = lookup(&mut random);
            pair.put(&format!("D{row}"), &input);
        }
        pair.agree(&format!("document {document}"));
        for step in 0..12 {
            match random.below(5) {
                0 => {
                    let input = format!("{}", random.below(6));
                    pair.put(&format!("B{}", random.below(3) + 1), &input);
                }
                1 => {
                    let at = LineShift::Insert {
                        at: random.below(ROWS) as u32,
                        count: 1,
                    };
                    pair.shift(at);
                }
                2 => {
                    let at = LineShift::Delete {
                        at: random.below(ROWS) as u32,
                        count: 1,
                    };
                    pair.shift(at);
                }
                _ => {
                    let input = key(&mut random);
                    pair.put(&format!("A{}", random.below(ROWS) + 1), &input);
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
