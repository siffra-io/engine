//! R86, R87, R89 and the step 6 brief: values in arithmetic, comparisons,
//! errors passing through, dates, and functions through the injected table.
//! Strict types (R136) are in `strict_types`.

use super::recalc::{Sheet, text_of};
use crate::*;

/// The value of one formula typed into `Sheet!Z1`.
pub(super) fn eval(s: &mut Sheet, formula: &str) -> Result<Value, EngineError> {
    s.put("Z1", formula);
    s.recalc();
    s.answer("Z1")
}

pub(super) fn number(s: &mut Sheet, formula: &str) -> f64 {
    match eval(s, formula) {
        Ok(Value::Literal(Literal::Number(n))) => n,
        other => panic!("{formula}: {other:?}"),
    }
}

pub(super) fn boolean(s: &mut Sheet, formula: &str) -> bool {
    match eval(s, formula) {
        Ok(Value::Literal(Literal::Boolean(b))) => b,
        other => panic!("{formula}: {other:?}"),
    }
}

pub(super) fn error(s: &mut Sheet, formula: &str) -> ErrorKind {
    match eval(s, formula) {
        Ok(Value::Error(error)) => error.kind,
        other => panic!("{formula}: {other:?}"),
    }
}

pub(super) fn open(s: &mut Sheet, formula: &str) -> Question {
    match eval(s, formula) {
        Err(EngineError::Unspecified(question)) => question,
        other => panic!("{formula}: {other:?}"),
    }
}

#[test]
fn r86_empty_counts_as_zero_in_maths_and_as_empty_text() {
    let mut s = Sheet::new();
    assert_eq!(number(&mut s, "=A9+1"), 1.0);
    assert_eq!(number(&mut s, "=-A9"), 0.0);
    assert_eq!(number(&mut s, "=A9*5"), 0.0);
    assert_eq!(text_of(&eval(&mut s, "=A9&\"x\"").unwrap()), "x");
    // A reference alone reads Empty: it is not maths.
    assert!(eval(&mut s, "=A9").unwrap().is_empty());
}

#[test]
fn r86_operators_follow_excel() {
    let mut s = Sheet::new();
    assert_eq!(number(&mut s, "=2^10"), 1024.0);
    assert_eq!(number(&mut s, "=50%"), 0.5);
    assert_eq!(number(&mut s, "=-2^2"), 4.0);
    assert_eq!(number(&mut s, "=7-2-1"), 4.0);
    assert_eq!(error(&mut s, "=1/0"), ErrorKind::Div0);
    assert_eq!(error(&mut s, "=0^0"), ErrorKind::Num);
    assert_eq!(error(&mut s, "=(-8)^0.5"), ErrorKind::Num);
    assert_eq!(error(&mut s, "=10^400"), ErrorKind::Num);
    assert_eq!(text_of(&eval(&mut s, "=1/4&\"\"").unwrap()), "0.25");
    assert_eq!(text_of(&eval(&mut s, "=1&2").unwrap()), "12");
}

#[test]
fn r87_text_comparison_ignores_case() {
    let mut s = Sheet::new();
    assert!(boolean(&mut s, "=\"ABC\"=\"abc\""));
    assert!(boolean(&mut s, "=\"ΟΔΟΣ\"=\"οδος\""));
    assert!(boolean(&mut s, "=\"apple\"<\"Banana\""));
}

#[test]
fn r89_errors_pass_through_and_the_leftmost_wins() {
    let mut s = Sheet::new();
    assert_eq!(error(&mut s, "=#N/A+#DIV/0!"), ErrorKind::NotAvailable);
    assert_eq!(error(&mut s, "=1/0+#N/A"), ErrorKind::Div0);
    assert_eq!(error(&mut s, "=\"a\"+#N/A"), ErrorKind::Value);
    assert_eq!(error(&mut s, "=#REF!&\"x\""), ErrorKind::Ref);
    assert_eq!(error(&mut s, "=-#NAME?"), ErrorKind::Name);
    assert_eq!(error(&mut s, "=#NULL!=1"), ErrorKind::Null);
    assert_eq!(error(&mut s, "=1<#CALC!"), ErrorKind::Calc);
    assert_eq!(error(&mut s, "=#SPILL!%"), ErrorKind::Spill);
    assert_eq!(error(&mut s, "=1+#NUM!"), ErrorKind::Num);
    // An error the leftmost operand gives wins over an open question on its
    // right.
    assert_eq!(error(&mut s, "=#N/A+{1,2}"), ErrorKind::NotAvailable);
    // An error starts where it is made.
    let Ok(Value::Error(made)) = eval(&mut s, "=1/0") else {
        panic!()
    };
    assert_eq!(made.origin, Some(s.at("Z1")));
}

#[test]
fn r89_references_to_nothing_are_ref_and_unknown_names_name() {
    let mut s = Sheet::new();
    assert_eq!(error(&mut s, "=Nowhere!A1"), ErrorKind::Name);
    assert_eq!(error(&mut s, "=NOSUCH(1)"), ErrorKind::Name);
    let chart = s.doc.add_block();
    s.doc.set_block_name(chart, "Chart1").unwrap();
    assert_eq!(error(&mut s, "=Chart1.missing"), ErrorKind::Ref);
}

#[test]
fn r86_a_date_moves_by_whole_days() {
    let mut s = Sheet::new();
    s.put_value("A1", Value::Literal(Literal::Date(100.0)));
    s.put_value("A2", Value::Literal(Literal::Date(90.0)));
    let date = |s: &mut Sheet, formula: &str| match eval(s, formula) {
        Ok(Value::Literal(Literal::Date(day))) => day,
        other => panic!("{formula}: {other:?}"),
    };
    assert_eq!(date(&mut s, "=A1+3"), 103.0);
    assert_eq!(date(&mut s, "=3+A1"), 103.0);
    assert_eq!(date(&mut s, "=A1-1"), 99.0);
    assert_eq!(number(&mut s, "=A1-A2"), 10.0);
    assert!(boolean(&mut s, "=A2<A1"));
    // The plain side is a number, never text or TRUE/FALSE (R136).
    assert_eq!(error(&mut s, "=A1+TRUE"), ErrorKind::Value);
    assert_eq!(error(&mut s, "=A1+\"3\""), ErrorKind::Value);
    assert_eq!(error(&mut s, "=\"x\"+A1"), ErrorKind::Value);
    // A date and a number are different kinds (R136).
    assert_eq!(error(&mut s, "=1000<A1"), ErrorKind::Value);
    assert!(!boolean(&mut s, "=A1=100"));
}

#[test]
fn the_date_maths_table() {
    let mut s = Sheet::new();
    let hour = 3_600_000.0;
    s.put_value("A1", Value::Literal(Literal::Date(100.0)));
    s.put_value("A2", Value::Literal(Literal::DateTime(1_000.0 * hour)));
    s.put_value("A3", Value::Literal(Literal::DateTime(990.0 * hour)));
    s.put_value("A4", Value::Literal(Literal::Time(23.0 * hour)));
    s.put_value("A5", Value::Literal(Literal::Duration(2.0 * hour)));
    s.put_value("A6", Value::Literal(Literal::Duration(4.0 * hour)));
    let literal = |s: &mut Sheet, formula: &str| match eval(s, formula) {
        Ok(Value::Literal(literal)) => literal,
        other => panic!("{formula}: {other:?}"),
    };
    let cases = [
        // datetime ± duration = datetime; datetime − datetime = duration.
        ("=A2+A5", Literal::DateTime(1_002.0 * hour)),
        ("=A5+A2", Literal::DateTime(1_002.0 * hour)),
        ("=A2-A5", Literal::DateTime(998.0 * hour)),
        ("=A2-A3", Literal::Duration(10.0 * hour)),
        // time ± duration = time, wrapping at midnight.
        ("=A4+A5", Literal::Time(hour)),
        ("=A5+A4", Literal::Time(hour)),
        ("=A4-A6-A6-A6-A6-A6-A6", Literal::Time(23.0 * hour)),
        // duration ± duration, × or ÷ a number = duration.
        ("=A5+A6", Literal::Duration(6.0 * hour)),
        ("=A5-A6", Literal::Duration(-2.0 * hour)),
        ("=A5*3", Literal::Duration(6.0 * hour)),
        ("=3*A5", Literal::Duration(6.0 * hour)),
        ("=A6/2", Literal::Duration(2.0 * hour)),
        // duration ÷ duration = a number.
        ("=A6/A5", Literal::Number(2.0)),
    ];
    for (formula, expected) in cases {
        assert_eq!(literal(&mut s, formula), expected, "{formula}");
    }
    assert_eq!(error(&mut s, "=A5/0"), ErrorKind::Div0);
    assert_eq!(error(&mut s, "=A5/(A5-A5)"), ErrorKind::Div0);
    // Anything else is #VALUE!.
    for formula in [
        "=A1*2", "=A1+A2", "=A1+A1", "=3-A1", "=A1+0.5", "=-A1", "=A1%", "=A4+1", "=A2+1", "=A5+1", "=A2+A3", "=A4-A4",
        "=A4*2", "=A5^2", "=2/A5", "=A1+A5", "=A2*A5",
    ] {
        assert_eq!(error(&mut s, formula), ErrorKind::Value, "{formula}");
    }
    // Errors still pass through, the leftmost first.
    assert_eq!(error(&mut s, "=A5+#N/A"), ErrorKind::NotAvailable);
    // Joined as text it is #VALUE! too: TEXT is the way (R237).
    assert_eq!(error(&mut s, "=A1&\"\""), ErrorKind::Value);
}

#[test]
fn empty_against_a_date_counts_as_zero_of_that_kind() {
    let mut s = Sheet::new();
    s.put_value("A1", Value::Literal(Literal::Date(100.0)));
    s.put_value("A2", Value::Literal(Literal::Time(0.5)));
    s.put_value("A3", Value::Literal(Literal::Duration(0.0)));
    s.put("B1", "=A9<A1");
    s.put("B2", "=A2>A9");
    s.put("B3", "=A9=A3");
    s.put("B4", "=A1=A9");
    s.recalc();
    for (name, expected) in [("B1", true), ("B2", true), ("B3", true), ("B4", false)] {
        assert!(
            matches!(s.value(name), Value::Literal(Literal::Boolean(b)) if b == expected),
            "{name}"
        );
    }
}

/// A plain value as text, for checking items.
pub(super) fn shown(value: &Value) -> String {
    match value {
        Value::Literal(Literal::Number(n)) => number_text(*n),
        Value::Literal(Literal::Boolean(b)) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Value::Error(error) => error.kind.model_name().to_string(),
        other => text_of(other),
    }
}

#[test]
fn lists_and_arrays_work_item_by_item() {
    // As in Excel.
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("A2", "2");
    let items = |s: &mut Sheet, formula: &str| -> Vec<String> {
        let value = eval(s, formula).unwrap();
        let slots: Vec<Value> = match &value {
            Value::List(list) => list.iter().map(|slot| slot.value().unwrap().clone()).collect(),
            Value::Array(array) => (0..array.rows())
                .flat_map(|row| (0..array.columns()).map(move |column| (row, column)))
                .map(|(row, column)| array.get(row, column).unwrap().value().unwrap().clone())
                .collect(),
            other => panic!("{formula}: {other:?}"),
        };
        slots.iter().map(shown).collect()
    };
    // A range is an Array; a single value is repeated.
    assert_eq!(items(&mut s, "=A1:A2+1"), ["2", "3"]);
    assert_eq!(items(&mut s, "=10*A1:A2"), ["10", "20"]);
    assert_eq!(items(&mut s, "=TESTSEQ(3)*2"), ["2", "4", "6"]);
    assert!(matches!(eval(&mut s, "=TESTSEQ(3)*2").unwrap(), Value::List(_)));
    assert!(matches!(eval(&mut s, "={1,2}*2").unwrap(), Value::Array(_)));
    assert_eq!(items(&mut s, "={1,2}&\"x\""), ["1x", "2x"]);
    assert_eq!(items(&mut s, "={1,2}=1"), ["TRUE", "FALSE"]);
    assert_eq!(items(&mut s, "=-{1,2}"), ["-1", "-2"]);
    assert_eq!(items(&mut s, "={1,2}%"), ["0.01", "0.02"]);
    // Same sizes go item by item; one row or column is repeated across.
    assert_eq!(items(&mut s, "={1,2;3,4}+{10,20;30,40}"), ["11", "22", "33", "44"]);
    assert_eq!(items(&mut s, "={1,2;3,4}+{10,20}"), ["11", "22", "13", "24"]);
    assert_eq!(items(&mut s, "={1,2;3,4}+{10;20}"), ["11", "12", "23", "24"]);
    // Past the end of the shorter side: #N/A.
    assert_eq!(items(&mut s, "={1,2,3}+{10,20}"), ["11", "22", "#N/A"]);
    assert_eq!(items(&mut s, "=TESTSEQ(3)+TESTSEQ(2)"), ["2", "4", "#N/A"]);
    // An error inside stays where it is.
    assert_eq!(items(&mut s, "={1,#DIV/0!}+1"), ["2", "#DIV/0!"]);
    // Objects, Tables and Grids are still open.
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    s.doc
        .set_property(notes, "box", Slot::new(Value::from(Object::new())))
        .unwrap();
    assert_eq!(open(&mut s, "=Notes.box+1"), Question::Containers);
}

// --- Functions (step 6 brief) -----------------------------------------------

#[test]
fn functions_run_through_the_injected_table() {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("A2", "2");
    s.put_value("A3", Value::text("x"));
    assert_eq!(number(&mut s, "=TESTSUM(A1:A3, 10, A1)"), 14.0);
    assert_eq!(number(&mut s, "=TESTSUM({1,2;3,4})"), 10.0);
    // A function the table has no code for is not built (R59).
    assert_eq!(
        eval(&mut s, "=TESTNOCODE()").map(|_| ()).unwrap_err().kind(),
        EngineErrorKind::NotBuilt
    );
    // A tree compiled with a table that has an id this one lacks: `#REF!`.
    let mut other = Functions::new();
    for n in 0..20 {
        other.register(&format!("F{n}X"), 0, None).unwrap();
    }
    let at = s.at("Z2");
    let formula = s.doc.compile("=F19X()", &at, &other).unwrap();
    s.doc.set_slot(&at, Slot::from(formula)).unwrap();
    s.recalc();
    assert_eq!(s.error("Z2").kind, ErrorKind::Ref);
}

#[test]
fn functions_evaluate_lazy_arguments_only_when_asked() {
    let mut s = Sheet::new();
    // The branch not taken holds an open question; it is never asked.
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    s.doc
        .set_property(notes, "box", Slot::new(Value::from(Object::new())))
        .unwrap();
    assert_eq!(number(&mut s, "=TESTIF(TRUE, 1, Notes.box+1)"), 1.0);
    assert_eq!(open(&mut s, "=TESTIF(FALSE, 1, Notes.box+1)"), Question::Containers);
}

#[test]
fn functions_read_reference_arguments_where_they_are() {
    let mut s = Sheet::new();
    s.put("B1", "1");
    s.put("B1048576", "2");
    s.put("C5", "=1+1");
    assert_eq!(number(&mut s, "=TESTSUM(B:B, C:C)"), 5.0);
}
