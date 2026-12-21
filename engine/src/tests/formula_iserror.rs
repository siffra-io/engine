//! FORMULAS.md ISERROR and F1/F2: all Error values, one container level deep.

use super::recalc::Sheet;
use crate::kinds::ErrorKind;
use crate::shapes::shaped;
use crate::value::{Literal, Value};
use crate::{Array, Grid, List, Object, Slot, Table};

fn boolean(sheet: &mut Sheet, at: &str, expected: bool) {
    assert!(
        matches!(sheet.value(at), Value::Literal(Literal::Boolean(actual)) if actual == expected),
        "{at}"
    );
}

#[test]
fn r89_iserror_recognizes_every_error_including_na_without_changing_its_source() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let origin = sheet.at("C4");
    for &kind in ErrorKind::ALL {
        sheet.put_value("A1", Value::error_at(kind, &origin));
        sheet.put("B1", "=iserror(A1)");
        assert!(sheet.recalc().done);
        boolean(&mut sheet, "B1", true);
        assert_eq!(sheet.error("A1").kind, kind);
        assert_eq!(sheet.error("A1").origin.as_ref(), Some(&origin));
    }
}

#[test]
fn iserror_does_not_convert_non_errors_or_search_whole_objects_and_tables() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let mut object = Object::new();
    object
        .set("problem", Slot::new(Value::error(ErrorKind::NotAvailable)))
        .unwrap();
    for value in [
        Value::Empty,
        Value::number(0.0),
        Value::number(-2.0),
        Value::boolean(true),
        Value::boolean(false),
        Value::text(""),
        Value::text("#N/A"),
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
        Object::new().into(),
        object.into(),
        Table::new(&["Flag"]).unwrap().into(),
    ] {
        sheet.put_value("A1", value);
        sheet.put("B1", "=ISERROR(A1)");
        assert!(sheet.recalc().done);
        boolean(&mut sheet, "B1", false);
    }
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    sheet.put("B2", "=ISERROR(Other.data)");
    assert!(sheet.recalc().done);
    boolean(&mut sheet, "B2", false);
}

#[test]
fn f1_f2_iserror_checks_immediate_items_and_rejects_nested_containers() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let slots: Vec<_> = [
            Value::error(ErrorKind::Div0),
            Value::error(ErrorKind::NotAvailable),
            Value::Empty,
            Value::text("#N/A"),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Flag"]).unwrap().into(),
            Value::boolean(false),
            Value::error(ErrorKind::Cycle),
        ]
        .into_iter()
        .map(Slot::new)
        .collect();
        sheet.put_value(
            "A1",
            if list {
                List::from_slots(slots).unwrap().into()
            } else {
                Array::from_rows(vec![slots[..5].to_vec(), slots[5..].to_vec()])
                    .unwrap()
                    .into()
            },
        );
        sheet.put("B1", "=ISERROR(A1)");
        sheet.put("C1", "=7*3");
        assert!(sheet.recalc().done);
        assert_eq!(sheet.number("C1"), 21.0);
        let result = sheet.value("B1");
        let slots: Vec<&Slot> = match &result {
            Value::List(items) if list => {
                assert_eq!(items.len(), 10);
                items.iter().collect()
            }
            Value::Array(array) if !list => {
                assert_eq!((array.rows(), array.columns()), (2, 5));
                (0..10).map(|i| array.get(i / 5, i % 5).unwrap()).collect()
            }
            other => panic!("ISERROR changed the outer container: {other:?}"),
        };
        for (index, expected) in [(0, true), (1, true), (2, false), (3, false), (8, false), (9, true)] {
            assert!(
                matches!(slots[index].value(), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
            );
        }
        for slot in &slots[4..8] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
    }
}

#[test]
fn f1_iserror_keeps_empty_singleton_and_range_shapes() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put("B1", "=ISERROR(A1)");
    sheet.put("B2", "=ISERROR(A2)");
    sheet.put("B3", "=ISERROR({#N/A})");
    sheet.put("B4", "=ISERROR(C1:C3)");
    sheet.put("C2", "=#N/A");
    sheet.put("C3", "=1/0");
    assert!(sheet.recalc().done);
    assert!(matches!(sheet.value("B1"), Value::List(list) if list.is_empty()));
    assert!(matches!(sheet.value("B2"), Value::Array(a) if (a.rows(), a.columns()) == (0, 3)));
    let Value::Array(singleton) = sheet.value("B3") else {
        panic!("lost singleton array")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    assert!(matches!(
        singleton.get(0, 0).and_then(Slot::value),
        Some(Value::Literal(Literal::Boolean(true)))
    ));
    let Value::Array(range) = sheet.value("B4") else {
        panic!("lost range shape")
    };
    assert_eq!((range.rows(), range.columns()), (3, 1));
    for (row, expected) in [false, true, true].into_iter().enumerate() {
        assert!(
            matches!(range.get(row, 0).and_then(Slot::value), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
        );
    }
}

#[test]
fn iserror_recalculates_after_edits_and_inspects_cycles_from_outside() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISERROR(A1)");
    sheet.put("C1", "=NOT(ISERROR(A1))");
    for (input, expected) in [
        ("=1/0", true),
        ("=#N/A", true),
        ("0", false),
        ("", false),
        ("=A1", true),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        boolean(&mut sheet, "B1", expected);
        boolean(&mut sheet, "C1", !expected);
    }
    assert_eq!(sheet.error("A1").kind, ErrorKind::Cycle);
}

#[test]
fn r84_iserror_transforms_spills_and_preserves_a_singleton_spill_as_an_array() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=SPILL({10,#DIV/0!;#N/A,\"\"})");
    sheet.put("J1", "=ISERROR(A1#)");
    assert!(sheet.recalc().done);
    let Value::Array(result) = sheet.value("J1") else {
        panic!("lost spill shape")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
    for (index, expected) in [false, true, true, false].into_iter().enumerate() {
        assert!(
            matches!(result.get(index / 2, index % 2).and_then(Slot::value), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
        );
    }
    for (input, expected) in [("=SPILL({10})", false), ("=SPILL({#N/A})", true)] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        let Value::Array(singleton) = sheet.value("J1") else {
            panic!("collapsed singleton spill")
        };
        assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
        assert!(
            matches!(singleton.get(0, 0).and_then(Slot::value), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
        );
    }
    sheet.put("A1", "=SPILL({1;2})");
    sheet.put("A2", "blocked");
    sheet.put("J2", "=ISERROR(A1)");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::Spill);
    boolean(&mut sheet, "J1", true);
    boolean(&mut sheet, "J2", true);
    sheet.put("A1", "10");
    assert!(sheet.recalc().done);
    boolean(&mut sheet, "J1", true);
    boolean(&mut sheet, "J2", false);
}
