//! R145: a
//! List or Array as a condition is read item by item. `TESTIF` and `TESTNOT`
//! give one answer per item; `TESTALL` reads every item for one answer, as
//! AND and OR will. Every case goes through the byte API.

use super::wire::{Page, formula_text};
use crate::array::Array;
use crate::list::List;
use crate::*;

/// Scores (70, 40, Empty, "n/a", =1/0) and Flags (TRUE, Empty, 5), and an
/// empty Sheet.
fn example() -> (Page, BlockId) {
    let mut page = Page::new();
    let scores = List::from_slots([
        Slot::new(Value::number(70.0)),
        Slot::new(Value::number(40.0)),
        Slot::new(Value::Empty),
        Slot::new(Value::text("n/a")),
        formula_text("=1/0"),
    ])
    .unwrap();
    let flags = List::from_slots([
        Slot::new(Value::boolean(true)),
        Slot::new(Value::Empty),
        Slot::new(Value::number(5.0)),
    ])
    .unwrap();
    for (name, value) in [("Scores", Value::from(scores)), ("Flags", Value::from(flags))] {
        block(&mut page, name, value);
    }
    let sheet = page.grid("Sheet", &[]);
    (page, sheet)
}

fn block(page: &mut Page, name: &str, value: Value) {
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value),
        },
        Operation::RenameBlock {
            block: new,
            name: name.into(),
        },
    ]);
}

/// A value as the test reads it: a number, text, TRUE/FALSE, the error's
/// kind, or `[..]` for a List or Array, row by row.
fn plain(value: &Value) -> String {
    match value {
        Value::Literal(Literal::Number(n)) => format!("{n}"),
        Value::Literal(Literal::Text(t)) => t.to_string(),
        Value::Literal(Literal::Boolean(b)) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Error(error) => format!("{:?}", error.kind),
        Value::Empty => "Empty".into(),
        Value::List(list) => {
            let items: Vec<String> = list
                .iter()
                .map(|slot| plain(slot.value().unwrap_or(&Value::Empty)))
                .collect();
            format!("[{}]", items.join(", "))
        }
        Value::Array(array) => {
            let rows: Vec<String> = (0..array.rows())
                .map(|row| {
                    let items: Vec<String> = (0..array.columns())
                        .map(|column| plain(array.get(row, column).and_then(Slot::value).unwrap_or(&Value::Empty)))
                        .collect();
                    items.join(", ")
                })
                .collect();
            format!("[{}]", rows.join("; "))
        }
        other => format!("{other:?}"),
    }
}

fn result(page: &mut Page, sheet: BlockId, formula: &str) -> String {
    let a1 = page.cell(sheet, 0, 0);
    page.apply(vec![Operation::SetFormula {
        at: a1.clone(),
        text: formula.into(),
    }]);
    match page.engine.document().result(&a1) {
        Ok(computed) => plain(&computed.value),
        Err(error) => format!("{error:?}"),
    }
}

#[test]
fn r145_a_list_condition_gives_one_answer_per_item() {
    let (mut page, sheet) = example();
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Scores.data>50, \"pass\", \"fail\")"),
        "[pass, fail, fail, Value, Div0]"
    );
    // The List itself as the condition: Empty is FALSE, 5 is #VALUE! (R136).
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Flags.data, \"yes\", \"no\")"),
        "[yes, no, Value]"
    );
}

#[test]
fn r145_an_answer_that_is_a_list_is_matched_item_by_item() {
    let (mut page, sheet) = example();
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Scores.data>50, Scores.data, 0)"),
        "[70, 0, 0, Value, Div0]"
    );
    // A single value is used for every item; a shorter List gives #N/A past
    // its end, as maths does (R86).
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Scores.data>0, {1;2}, 9)"),
        "[1, 2, 9, Value, Div0]"
    );
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Flags.data, {1;2}, {7;8})"),
        "[1, 8, Value]"
    );
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Scores.data>0, {1;2}, {7;8})"),
        "[1, 2, NotAvailable, Value, Div0]"
    );
}

#[test]
fn r145_an_array_condition_gives_an_array_of_the_same_size() {
    let mut page = Page::new();
    let array = Array::from_rows(vec![
        vec![Slot::new(Value::number(1.0)), Slot::new(Value::number(60.0))],
        vec![Slot::new(Value::number(80.0)), Slot::new(Value::text("x"))],
    ])
    .unwrap();
    block(&mut page, "Grades", array.into());
    let sheet = page.grid("Sheet", &[]);
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Grades.data>50, \"pass\", \"fail\")"),
        "[fail, pass; pass, Value]"
    );
    // One row of answers is repeated down the rows.
    assert_eq!(
        result(&mut page, sheet, "=TESTIF(Grades.data>50, {\"a\",\"b\"}, \"-\")"),
        "[-, b; a, Value]"
    );
}

#[test]
fn r145_not_goes_item_by_item_and_all_gives_one_answer() {
    let (mut page, sheet) = example();
    assert_eq!(
        result(&mut page, sheet, "=TESTNOT(Scores.data>50)"),
        "[FALSE, TRUE, TRUE, Value, Div0]"
    );
    assert_eq!(result(&mut page, sheet, "=TESTALL(Scores.data>50)"), "Value");
    assert_eq!(result(&mut page, sheet, "=TESTALL({TRUE;TRUE})"), "TRUE");
    assert_eq!(result(&mut page, sheet, "=TESTALL({TRUE;FALSE}, TRUE)"), "FALSE");
    // A single value still reads as one condition.
    assert_eq!(result(&mut page, sheet, "=TESTNOT(FALSE)"), "TRUE");
}

#[test]
fn r145_the_answers_spill_through_spill() {
    // R84: nothing spills by itself; a spilling function lays the answers
    // down the column.
    let (mut page, sheet) = example();
    result(
        &mut page,
        sheet,
        "=TESTSPILL(TESTIF(Scores.data>50, \"pass\", \"fail\"))",
    );
    let shown: Vec<String> = (0..5)
        .map(|row| {
            let at = page.cell(sheet, row, 0);
            match page.engine.document().result(&at) {
                Ok(computed) => plain(&computed.value),
                Err(error) => format!("{error:?}"),
            }
        })
        .collect();
    assert_eq!(shown[1..], ["fail", "fail", "Value", "Div0"]);
}
