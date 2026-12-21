//! R136: calculation is strictly typed. Text and
//! TRUE/FALSE never turn into numbers, different kinds never compare in
//! order, and a condition takes only TRUE/FALSE. Joining, Empty and dates stay
//! as they were.

use super::arithmetic::{boolean, error, eval, number, shown};
use super::recalc::{Sheet, text_of};
use super::wire::Page;
use crate::*;

/// The items of a List or an Array result, row by row, as text.
fn items(s: &mut Sheet, formula: &str) -> Vec<String> {
    let value = eval(s, formula).unwrap();
    let values: Vec<Value> = match &value {
        Value::List(list) => list.iter().map(|slot| slot.value().unwrap().clone()).collect(),
        Value::Array(array) => (0..array.rows())
            .flat_map(|row| (0..array.columns()).map(move |column| (row, column)))
            .map(|(row, column)| array.get(row, column).unwrap().value().unwrap().clone())
            .collect(),
        other => panic!("{formula}: {other:?}"),
    };
    values.iter().map(shown).collect()
}

fn is_text(value: &Value, expected: &str) -> bool {
    matches!(value, Value::Literal(Literal::Text(text)) if &**text == expected)
}

#[test]
fn r136_text_never_turns_into_a_number() {
    let mut s = Sheet::new();
    // Quoted text, on every binary and unary path.
    for formula in [
        "=\"2\"+1",
        "=1+\"2\"",
        "=\"2\"-1",
        "=\"2\"*3",
        "=\"6\"/2",
        "=\"2\"^2",
        "=2^\"2\"",
        "=-\"2\"",
        "=\"2\"%",
        "=\"\"+1",
        "=\"abc\"*1",
    ] {
        assert_eq!(error(&mut s, formula), ErrorKind::Value, "{formula}");
    }
    // Text read from a reference.
    s.put("A1", "12");
    s.put_value("A2", Value::text("3"));
    s.put_value("A3", Value::text("007"));
    for formula in ["=A1/A2", "=A2+0", "=-A2", "=A2%", "=A3*1", "=A1+A3"] {
        assert_eq!(error(&mut s, formula), ErrorKind::Value, "{formula}");
    }
    // The stored values don't change: "007" stays text.
    assert!(is_text(&eval(&mut s, "=A3").unwrap(), "007"));
    assert!(is_text(&s.value("A3"), "007"));
    assert!(is_text(&s.value("A2"), "3"));
}

#[test]
fn r136_true_and_false_never_turn_into_numbers() {
    let mut s = Sheet::new();
    for formula in [
        "=TRUE+1",
        "=1+TRUE",
        "=TRUE+TRUE",
        "=FALSE*3",
        "=2^TRUE",
        "=-TRUE",
        "=FALSE%",
    ] {
        assert_eq!(error(&mut s, formula), ErrorKind::Value, "{formula}");
    }
    s.put_value("A1", Value::boolean(true));
    assert_eq!(error(&mut s, "=A1+1"), ErrorKind::Value);
    assert!(matches!(s.value("A1"), Value::Literal(Literal::Boolean(true))));
}

#[test]
fn r136_joining_still_writes_numbers_and_booleans_as_text() {
    let mut s = Sheet::new();
    assert_eq!(text_of(&eval(&mut s, "=\"Total: \"&5").unwrap()), "Total: 5");
    assert_eq!(text_of(&eval(&mut s, "=1&2").unwrap()), "12");
    assert_eq!(text_of(&eval(&mut s, "=TRUE&\"\"").unwrap()), "TRUE");
    s.put_value("A1", Value::text("007"));
    assert_eq!(text_of(&eval(&mut s, "=A1&1").unwrap()), "0071");
}

#[test]
fn r136_empty_still_counts_as_zero_and_as_empty_text() {
    let mut s = Sheet::new();
    assert_eq!(number(&mut s, "=A9+1"), 1.0);
    assert_eq!(number(&mut s, "=-A9"), 0.0);
    assert_eq!(number(&mut s, "=A9%"), 0.0);
    assert_eq!(text_of(&eval(&mut s, "=A9&\"x\"").unwrap()), "x");
}

#[test]
fn r136_comparing_different_kinds() {
    let mut s = Sheet::new();
    // `=` is FALSE and `<>` is TRUE.
    for formula in ["=\"2\"=2", "=2=\"2\"", "=TRUE=1", "=\"TRUE\"=TRUE"] {
        assert!(!boolean(&mut s, formula), "{formula}");
    }
    for formula in ["=\"2\"<>2", "=1<>TRUE"] {
        assert!(boolean(&mut s, formula), "{formula}");
    }
    // The ordering operators are #VALUE!.
    for formula in ["=\"2\"<1", "=1<\"a\"", "=\"z\">TRUE", "=1>=TRUE", "=FALSE<=0"] {
        assert_eq!(error(&mut s, formula), ErrorKind::Value, "{formula}");
    }
    // The same through references.
    s.put_value("A1", Value::text("2"));
    s.put("A2", "2");
    assert!(!boolean(&mut s, "=A1=A2"));
    assert!(boolean(&mut s, "=A1<>A2"));
    assert_eq!(error(&mut s, "=A1>A2"), ErrorKind::Value);
    // A date and a number are different kinds too.
    s.put_value("A3", Value::Literal(Literal::Date(100.0)));
    assert!(!boolean(&mut s, "=A3=100"));
    assert_eq!(error(&mut s, "=A3<1000"), ErrorKind::Value);
    // The same kinds compare as before, text without case (R87).
    assert!(boolean(&mut s, "=FALSE<TRUE"));
    assert!(boolean(&mut s, "=2<=2"));
    assert!(boolean(&mut s, "=3<>2"));
    assert!(boolean(&mut s, "=\"apple\"<\"Banana\""));
    assert!(boolean(&mut s, "=\"ABC\"=\"abc\""));
    // Empty still takes the other side's zero (R86).
    for formula in [
        "=A9=0",
        "=A9=\"\"",
        "=A9=FALSE",
        "=A9=A8",
        "=A9<1",
        "=A9<\"a\"",
        "=A9<TRUE",
        "=A9<A3",
    ] {
        assert!(boolean(&mut s, formula), "{formula}");
    }
}

#[test]
fn r136_a_type_error_stays_in_its_own_item() {
    let mut s = Sheet::new();
    assert_eq!(items(&mut s, "={1,\"2\",TRUE}+1"), ["2", "#VALUE!", "#VALUE!"]);
    assert_eq!(items(&mut s, "=-{1,\"a\"}"), ["-1", "#VALUE!"]);
    assert_eq!(items(&mut s, "={50,TRUE}%"), ["0.5", "#VALUE!"]);
    assert_eq!(items(&mut s, "={2,\"2\"}=2"), ["TRUE", "FALSE"]);
    assert_eq!(items(&mut s, "={2,\"2\"}<>2"), ["FALSE", "TRUE"]);
    assert_eq!(items(&mut s, "={1,\"a\"}<2"), ["TRUE", "#VALUE!"]);
    assert_eq!(items(&mut s, "={1,TRUE}&\"x\""), ["1x", "TRUEx"]);
    // A range read from cells.
    s.put("A1", "1");
    s.put_value("A2", Value::text("2"));
    assert_eq!(items(&mut s, "=A1:A2*2"), ["2", "#VALUE!"]);
    // A List.
    assert_eq!(items(&mut s, "=TESTSEQ(2)+{\"a\";1}"), ["#VALUE!", "3"]);
}

#[test]
fn r136_errors_pass_through_and_the_leftmost_wins() {
    let mut s = Sheet::new();
    // The type error on the left wins over an error on the right.
    assert_eq!(error(&mut s, "=\"a\"+#N/A"), ErrorKind::Value);
    assert_eq!(error(&mut s, "=TRUE*#DIV/0!"), ErrorKind::Value);
    assert_eq!(error(&mut s, "=#N/A+\"a\""), ErrorKind::NotAvailable);
    assert_eq!(error(&mut s, "=1+\"a\"+#N/A"), ErrorKind::Value);
    // A comparison sets kinds apart only after errors have passed through.
    assert_eq!(error(&mut s, "=\"a\"<#N/A"), ErrorKind::NotAvailable);
    assert_eq!(error(&mut s, "=#DIV/0!=\"a\""), ErrorKind::Div0);
    assert_eq!(error(&mut s, "=1<\"a\"<#N/A"), ErrorKind::Value);
    assert_eq!(error(&mut s, "=-#REF!"), ErrorKind::Ref);
}

#[test]
fn r136_a_condition_takes_only_true_or_false() {
    // TESTIF reads its first argument with the shared helper (`Call::condition`).
    let mut s = Sheet::new();
    assert_eq!(number(&mut s, "=TESTIF(TRUE, 1, 2)"), 1.0);
    assert_eq!(number(&mut s, "=TESTIF(FALSE, 1, 2)"), 2.0);
    assert_eq!(number(&mut s, "=TESTIF(1<2, 1, 2)"), 1.0);
    // Empty counts as FALSE, an omitted argument too.
    assert_eq!(number(&mut s, "=TESTIF(A9, 1, 2)"), 2.0);
    assert_eq!(number(&mut s, "=TESTIF(, 1, 2)"), 2.0);
    // Anything else is #VALUE!.
    s.put_value("A1", Value::text("TRUE"));
    s.put("A2", "1");
    s.put_value("A3", Value::Literal(Literal::Date(1.0)));
    for formula in [
        "=TESTIF(5, 1, 2)",
        "=TESTIF(0, 1, 2)",
        "=TESTIF(\"TRUE\", 1, 2)",
        "=TESTIF(\"\", 1, 2)",
        "=TESTIF(A1, 1, 2)",
        "=TESTIF(A2, 1, 2)",
        "=TESTIF(A3, 1, 2)",
    ] {
        assert_eq!(error(&mut s, formula), ErrorKind::Value, "{formula}");
    }
    // An error passes through.
    assert_eq!(error(&mut s, "=TESTIF(#N/A, 1, 2)"), ErrorKind::NotAvailable);
    assert_eq!(error(&mut s, "=TESTIF(\"a\"+1, 1, 2)"), ErrorKind::Value);
}

#[test]
fn r136_the_same_results_through_the_byte_api() {
    let mut page = Page::new();
    let block = page.grid("Sheet", &[(0, 1, "2")]);
    let a1 = page.cell(block, 0, 0);
    page.apply(vec![Operation::SetValue {
        at: a1.clone(),
        value: Value::text("007"),
    }]);
    let mut evaluate = |text: &str| match page.ask(Asked::Evaluate {
        text: text.into(),
        at: a1.clone(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(crate::wire::answer::Evaluation { value, .. })) => value,
        other => panic!("{text}: {other:?}"),
    };
    let value_error = |value: &Value| matches!(value, Value::Error(error) if error.kind == ErrorKind::Value);
    for formula in [
        "=\"2\"+1",
        "=TRUE+1",
        "=-\"2\"",
        "=\"2\"%",
        "=A1+1",
        "=\"2\"<1",
        "=A1>B1",
        "=TESTIF(5, 1, 2)",
        "=TESTIF(A1, 1, 2)",
    ] {
        assert!(value_error(&evaluate(formula)), "{formula}");
    }
    assert!(matches!(evaluate("=\"2\"=2"), Value::Literal(Literal::Boolean(false))));
    assert!(matches!(evaluate("=A1<>B1"), Value::Literal(Literal::Boolean(true))));
    assert!(matches!(evaluate("=TESTIF(C1, 1, 2)"), Value::Literal(Literal::Number(n)) if n == 2.0));
    assert!(matches!(evaluate("=C1+B1"), Value::Literal(Literal::Number(n)) if n == 2.0));
    assert!(is_text(&evaluate("=\"Total: \"&B1"), "Total: 2"));
    assert!(is_text(&evaluate("=A1"), "007"));
}
