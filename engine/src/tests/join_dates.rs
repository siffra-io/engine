//! R237: a date, time, datetime or duration joined as text is
//! `#VALUE!` with the reason `use_text`. TEXT is the one way to turn one
//! into text.

use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

/// A Grid whose A1 to A4 hold a date, a time, a datetime and a duration,
/// A5 a number and A6 `#N/A`; and a cell to ask from.
fn page() -> (Page, Address) {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let grid = page.grid("Sheet", &[(5, 0, "=NA()")]);
    let values = [
        Literal::Date(20_807.0),
        Literal::Time(43_200_000.0),
        Literal::DateTime(1_800_000_000_000.0),
        Literal::Duration(5_400_000.0),
        Literal::Number(7.0),
    ];
    let operations = values
        .into_iter()
        .enumerate()
        .map(|(row, value)| Operation::SetValue {
            at: page.cell(grid, row as u32, 0),
            value: Value::Literal(value),
        })
        .collect();
    page.apply(operations);
    let at = page.cell(grid, 0, 8);
    (page, at)
}

fn reason(value: &Value) -> (ErrorKind, Option<String>) {
    match value {
        Value::Error(error) => (error.kind, error.reason.as_ref().map(|reason| reason.code.to_string())),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_date_joined_with_text_is_value_and_says_use_text() {
    let (mut page, at) = page();
    for text in [
        "=\"Due \"&A1",
        "=A1&\"\"",
        "=A1&A1",
        "=A5&A1",
        "=\"At \"&A2",
        "=A3&\" sharp\"",
        "=\"Took \"&A4",
    ] {
        assert_eq!(
            reason(&evaluate(&mut page, &at, text)),
            (ErrorKind::Value, Some("use_text".into())),
            "{text}"
        );
    }
    // Everything else joins as before.
    for (text, expected) in [("=\"n\"&A5", "n7"), ("=A5&TRUE", "7TRUE"), ("=A9&\"x\"", "x")] {
        assert!(
            matches!(evaluate(&mut page, &at, text), Value::Literal(Literal::Text(t)) if t.as_ref() == expected),
            "{text}"
        );
    }
    // An error passes through, the leftmost first.
    assert_eq!(reason(&evaluate(&mut page, &at, "=A6&A1")).0, ErrorKind::NotAvailable);
    assert_eq!(
        reason(&evaluate(&mut page, &at, "=A1&A6")),
        (ErrorKind::Value, Some("use_text".into()))
    );
}

#[test]
fn concat_concatenate_and_textjoin_say_the_same() {
    let (mut page, at) = page();
    for text in [
        "=CONCAT(\"Due \",A1)",
        "=CONCATENATE(\"Due \",A1)",
        "=TEXTJOIN(\", \",TRUE,\"Due\",A1)",
        "=CONCAT(A1:A5)",
        "=CONCAT(\"At \",A2)",
        "=TEXTJOIN(\"\",TRUE,A3)",
        "=CONCAT(A4)",
    ] {
        assert_eq!(
            reason(&evaluate(&mut page, &at, text)),
            (ErrorKind::Value, Some("use_text".into())),
            "{text}"
        );
    }
    assert!(matches!(
        evaluate(&mut page, &at, "=CONCAT(\"n\",A5)"),
        Value::Literal(Literal::Text(t)) if t.as_ref() == "n7"
    ));
}

#[test]
fn a_list_joined_with_text_says_it_for_each_date() {
    let (mut page, at) = page();
    let Value::Array(joined) = evaluate(&mut page, &at, "=A1:A5&\"!\"") else {
        panic!("an Array")
    };
    let cell = |row: usize| joined.get(row, 0).and_then(Slot::value).cloned().expect("a value");
    assert_eq!(reason(&cell(0)), (ErrorKind::Value, Some("use_text".into())));
    assert!(matches!(cell(4), Value::Literal(Literal::Text(t)) if t.as_ref() == "7!"));
}
