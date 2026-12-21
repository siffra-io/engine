//! R73: the order a Table sorts in by a field.

use super::PushRow;
use crate::*;

fn slot(value: Value) -> Slot {
    Slot::new(value)
}

fn literal(literal: Literal) -> Value {
    Value::Literal(literal)
}

/// A one-field table: `v` holds the values, `tag` their labels.
fn table_of(values: Vec<(&str, Value)>) -> (Table, FieldId, FieldId) {
    let mut table = Table::new(&["v", "tag"]).unwrap();
    for (tag, value) in values {
        table.push_row(vec![slot(value), slot(Value::text(tag))]).unwrap();
    }
    let v = table.field_id("v").unwrap();
    let tag = table.field_id("tag").unwrap();
    (table, v, tag)
}

fn tags(table: &Table, tag: FieldId) -> Vec<String> {
    (0..table.row_count())
        .map(|row| match table.get(row, tag).and_then(Slot::value) {
            Some(Value::Literal(Literal::Text(t))) => t.to_string(),
            other => panic!("not text: {other:?}"),
        })
        .collect()
}

fn every_kind() -> Vec<(&'static str, Value)> {
    vec![
        ("empty", Value::Empty),
        ("list", List::from_slots([slot(Value::number(1.0))]).unwrap().into()),
        ("error", Value::error(ErrorKind::Div0)),
        ("true", Value::boolean(true)),
        ("false", Value::boolean(false)),
        ("text", Value::text("b")),
        ("duration", literal(Literal::Duration(5.0))),
        ("time", literal(Literal::Time(5.0))),
        ("date", literal(Literal::Date(1.0))),
        ("number", Value::number(1e9)),
    ]
}

#[test]
fn r73_ascending_follows_excel_with_empty_last() {
    let (mut table, v, tag) = table_of(every_kind());
    table.sort_rows(v, false, &[]).unwrap();
    assert_eq!(
        tags(&table, tag),
        [
            "number", "date", "time", "duration", "text", "false", "true", "error", "list", "empty"
        ]
    );
}

#[test]
fn r73_descending_reverses_everything_but_empty() {
    let (mut table, v, tag) = table_of(every_kind());
    table.sort_rows(v, true, &[]).unwrap();
    assert_eq!(
        tags(&table, tag),
        [
            "list", "error", "true", "false", "text", "duration", "time", "date", "number", "empty"
        ]
    );
}

#[test]
fn r73_dates_and_datetimes_share_one_timeline() {
    let day = 86_400_000.0;
    let (mut table, v, tag) = table_of(vec![
        ("day 2 noon", literal(Literal::DateTime(2.0 * day + day / 2.0))),
        ("day 2", literal(Literal::Date(2.0))),
        ("day 1 noon", literal(Literal::DateTime(day + day / 2.0))),
        ("day 3", literal(Literal::Date(3.0))),
    ]);
    table.sort_rows(v, false, &[]).unwrap();
    assert_eq!(tags(&table, tag), ["day 1 noon", "day 2", "day 2 noon", "day 3"]);
}

#[test]
fn r73_text_sorts_case_folded_and_the_sort_is_stable() {
    let (mut table, v, tag) = table_of(vec![
        ("B", Value::text("b")),
        ("a1", Value::text("A")),
        ("ß", Value::text("ss")),
        ("a2", Value::text("a")),
        ("Straße", Value::text("STRASSE")),
        ("first error", Value::error(ErrorKind::Ref)),
        ("second error", Value::error(ErrorKind::Div0)),
    ]);
    table.sort_rows(v, false, &[]).unwrap();
    assert_eq!(
        tags(&table, tag),
        ["a1", "a2", "B", "ß", "Straße", "first error", "second error"]
    );
}

#[test]
fn r73_containers_are_equal_to_each_other() {
    let object: Value = Object::new().into();
    let (mut table, v, tag) = table_of(vec![
        ("array", Array::new(1, 1).unwrap().into()),
        ("empty", Value::Empty),
        ("object", object),
        ("table", Table::new(&["x"]).unwrap().into()),
    ]);
    table.sort_rows(v, true, &[]).unwrap();
    assert_eq!(tags(&table, tag), ["array", "object", "table", "empty"]);
}

#[test]
fn r73_numbers_compare_directly() {
    let (mut table, v, tag) = table_of(vec![
        ("ten", Value::number(10.0)),
        ("minus", Value::number(-1.0)),
        ("half", Value::number(0.5)),
        ("zero", Value::number(0.0)),
        ("minus zero", Value::number(-0.0)),
    ]);
    table.sort_rows(v, false, &[]).unwrap();
    assert_eq!(tags(&table, tag), ["minus", "zero", "minus zero", "half", "ten"]);
}
