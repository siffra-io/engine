//! `Call::numbers` visits an argument's values in the order
//! `Call::each` does, with plain numbers handed over in runs. The functions
//! here are made up for the tests (R59): `TESTEACH`, `TESTRUNS` and
//! `TESTRUNLENS`.

use super::recalc::{Sheet, text_of};
use crate::functions::Body;
use crate::*;

fn trace(value: &Value) -> String {
    format!("{value:?}")
}

/// Every value `each` visits, written out in order.
fn testeach(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut seen = Vec::new();
    for index in 0..call.len() {
        call.each(index, &mut |value| seen.push(trace(value)))?;
    }
    Ok(Value::text(&seen.join(";")))
}

/// Every value `numbers` visits, written out in order the way `TESTEACH`
/// writes it.
fn testruns(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let seen = std::cell::RefCell::new(Vec::new());
    for index in 0..call.len() {
        call.numbers(
            index,
            &mut |run| {
                let mut seen = seen.borrow_mut();
                seen.extend(run.iter().map(|n| trace(&Value::number(*n))));
            },
            &mut |value| seen.borrow_mut().push(trace(value)),
        )?;
    }
    Ok(Value::text(&seen.into_inner().join(";")))
}

/// The runs and other values `numbers` visits: a run as its length in
/// brackets, anything else as `x`.
fn testrunlens(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let seen = std::cell::RefCell::new(Vec::new());
    for index in 0..call.len() {
        call.numbers(
            index,
            &mut |run| seen.borrow_mut().push(format!("[{}]", run.len())),
            &mut |_| seen.borrow_mut().push("x".to_string()),
        )?;
    }
    Ok(Value::text(&seen.into_inner().join(" ")))
}

fn sheet() -> Sheet {
    let mut s = Sheet::new();
    let reference = Param {
        takes: Takes::Reference,
        ..Param::default()
    };
    for (name, body) in [
        ("TESTEACH", testeach as Body),
        ("TESTRUNS", testruns),
        ("TESTRUNLENS", testrunlens),
    ] {
        s.functions
            .define(
                name,
                Definition {
                    min: 1,
                    params: vec![reference],
                    body: Some(body),
                    ..Definition::default()
                },
            )
            .unwrap();
    }
    s
}

/// `TESTEACH(arguments)` and `TESTRUNS(arguments)` see the same values, in
/// the same cell so errors start at the same place.
fn same(s: &mut Sheet, arguments: &str) -> String {
    let mut read = |function: &str| {
        s.put("Z1", &format!("={function}({arguments})"));
        s.recalculated();
        text_of(&s.value("Z1"))
    };
    let (each, runs) = (read("TESTEACH"), read("TESTRUNS"));
    assert_eq!(each, runs, "{arguments}");
    each
}

#[test]
fn numbers_sees_what_each_sees_in_one_column() {
    let mut s = sheet();
    for row in 1..=2100 {
        if row % 7 != 0 {
            s.put(&format!("B{row}"), &row.to_string());
        }
    }
    s.put("B5", "text");
    s.put_value("B6", Value::boolean(true));
    s.put("B1030", "=1/0");
    s.put("B1031", "=B1+1");
    s.put("B2000", "=TESTSEQ(2)");
    s.put_value("B2001", Value::Literal(Literal::Date(45000.0)));
    let all = same(&mut s, "B1:B2100");
    assert!(all.contains("Text") && all.contains("Error") && all.contains("List"));
    same(&mut s, "B3:B1029");
    same(&mut s, "B1025:B1025");
    same(&mut s, "$B$1:B6, B1030:B1031");
    same(&mut s, "B:B");
}

#[test]
fn numbers_sees_what_each_sees_elsewhere() {
    let mut s = sheet();
    for (cell, input) in [("A1", "1"), ("B1", "x"), ("A2", "2"), ("C2", "3"), ("B3", "=A1*10")] {
        s.put(cell, input);
    }
    s.put("D2", "=TESTSPILL(TESTSEQ(3))");
    s.put("D6", "4");
    same(&mut s, "A1:C3");
    same(&mut s, "D1:D10");
    same(&mut s, "D2#");
    same(&mut s, "A1");
    same(&mut s, "{1,2;\"a\",3}");
    same(&mut s, "5, \"b\", A2");
    same(&mut s, "Missing!A1:A3");
}

#[test]
fn numbers_ends_a_run_at_anything_else_and_after_256() {
    let mut s = sheet();
    for row in 1..=600 {
        s.put(&format!("B{row}"), "1");
    }
    s.put("B3", "x");
    s.put("B4", "");
    s.put("Z3", "=TESTRUNLENS(B1:B600)");
    s.recalculated();
    assert_eq!(text_of(&s.value("Z3")), "[2] x [256] [256] [84]");
}

/// Count, sum, least and most of the plain numbers, and how many other
/// values, read through `summaries`; and how many summaries came.
fn testsums(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let (mut count, mut sum, mut min, mut max, mut others, mut blocks) =
        (0u32, 0.0, f64::INFINITY, f64::NEG_INFINITY, 0, 0);
    for index in 0..call.len() {
        call.summaries(
            index,
            &mut |numbers| match numbers {
                Numbers::Run(run) => {
                    for n in run {
                        count += 1;
                        sum += n;
                        min = min.min(*n);
                        max = max.max(*n);
                    }
                }
                Numbers::Summary(summary) => {
                    blocks += 1;
                    count += summary.count;
                    sum += summary.sum;
                    min = min.min(summary.min);
                    max = max.max(summary.max);
                }
            },
            &mut |_| others += 1,
        )?;
    }
    Ok(Value::text(&format!("{count};{sum};{min};{max};{others};{blocks}")))
}

/// The same as `TESTSUMS`, read one value at a time through `each`, with no
/// summaries.
fn testplain(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let (mut count, mut sum, mut min, mut max, mut others) = (0u32, 0.0, f64::INFINITY, f64::NEG_INFINITY, 0);
    for index in 0..call.len() {
        call.each(index, &mut |value| match value {
            Value::Literal(Literal::Number(n)) => {
                count += 1;
                sum += n;
                min = min.min(*n);
                max = max.max(*n);
            }
            _ => others += 1,
        })?;
    }
    Ok(Value::text(&format!("{count};{sum};{min};{max};{others}")))
}

/// `TESTSUMS(range)` agrees with `TESTPLAIN(range)`; answers how many
/// summaries it took.
fn agrees(s: &mut Sheet, range: &str) -> usize {
    for (name, body) in [("TESTSUMS", testsums as Body), ("TESTPLAIN", testplain)] {
        if s.functions.id(name).is_none() {
            s.functions
                .define(
                    name,
                    Definition {
                        min: 1,
                        params: vec![Param {
                            takes: Takes::Reference,
                            ..Param::default()
                        }],
                        body: Some(body),
                        ..Definition::default()
                    },
                )
                .unwrap();
        }
    }
    s.put("Z1", &format!("=TESTSUMS({range})"));
    s.put("Z2", &format!("=TESTPLAIN({range})"));
    s.recalculated();
    let (sums, plain) = (text_of(&s.value("Z1")), text_of(&s.value("Z2")));
    let (sums, blocks) = sums.rsplit_once(';').unwrap();
    assert_eq!(sums, plain, "{range}");
    blocks.parse().unwrap()
}

#[test]
fn summaries_agree_with_reading_every_cell() {
    let mut s = sheet();
    for row in 1..=2100 {
        s.put(&format!("B{row}"), &((row * 37) % 101).to_string());
    }
    // Rows 1-2048 fill two dense slices: 64 summaries, the rest are cells.
    assert_eq!(agrees(&mut s, "B1:B2100"), 64);
    // A range that starts and ends inside a block reads those ends cell by cell.
    assert_eq!(agrees(&mut s, "B10:B1000"), 30);
    assert_eq!(agrees(&mut s, "B33:B64"), 1);
    assert_eq!(agrees(&mut s, "B34:B64"), 0);
    // Text, a formula or an error in a block makes it read cell by cell.
    s.put("B40", "text");
    s.put("B100", "=B1*1000");
    s.put("B200", "=1/0");
    assert_eq!(agrees(&mut s, "B1:B2048"), 61);
    // Empty cells inside a block are fine; a block with nothing is skipped.
    for row in 65..=96 {
        s.put(&format!("B{row}"), "");
    }
    s.put("B500", "");
    assert_eq!(agrees(&mut s, "B1:B2048"), 60);
    // Back to numbers only, the block is a summary again.
    s.put("B40", "-5");
    s.put("B100", "1e9");
    s.put("B200", "0.5");
    assert_eq!(agrees(&mut s, "B1:B2048"), 63);
}

#[test]
fn summaries_follow_rows_inserted_and_deleted() {
    let mut s = sheet();
    for row in 1..=1100 {
        s.put(&format!("B{row}"), &row.to_string());
    }
    let block = s.sheet;
    s.doc
        .shift_lines(block, Axis::Rows, LineShift::Insert { at: 10, count: 3 })
        .unwrap();
    agrees(&mut s, "B1:B1200");
    s.doc
        .shift_lines(block, Axis::Rows, LineShift::Delete { at: 0, count: 7 })
        .unwrap();
    agrees(&mut s, "B1:B1200");
    // Few enough cells left that the slice keeps only its filled cells: no
    // summaries, the same answer.
    s.doc
        .shift_lines(block, Axis::Rows, LineShift::Delete { at: 0, count: 900 })
        .unwrap();
    assert_eq!(agrees(&mut s, "B1:B1200"), 0);
}
