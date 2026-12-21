//! FORMULAS.md ISLOGICAL and F1/F2: recognize Boolean values without conversion.

use super::recalc::Sheet;
use crate::kinds::ErrorKind;
use crate::shapes::shaped;
use crate::value::{Literal, Value};
use crate::{Array, Grid, List, Object, Slot, Table};

fn boolean(value: &Value, expected: bool) {
    assert!(
        matches!(value, Value::Literal(Literal::Boolean(actual)) if *actual == expected),
        "expected {expected}, got {value:?}"
    );
}

#[test]
fn islogical_recognizes_both_booleans_without_converting_numbers_text_or_empty() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let mut object = Object::new();
    object.set("flag", Slot::new(Value::boolean(true))).unwrap();
    for (value, expected) in [
        (Value::boolean(true), true),
        (Value::boolean(false), true),
        (Value::number(1.0), false),
        (Value::number(0.0), false),
        (Value::number(-2.9), false),
        (Value::text("TRUE"), false),
        (Value::text("false"), false),
        (Value::text("1"), false),
        (Value::text(""), false),
        (Value::text(" "), false),
        (Value::Empty, false),
        (Value::Literal(Literal::Date(0.0)), false),
        (Value::Literal(Literal::Time(0.0)), false),
        (Value::Literal(Literal::DateTime(0.0)), false),
        (Value::Literal(Literal::Duration(0.0)), false),
        (Object::new().into(), false),
        (object.into(), false),
        (Table::new(&["Flag"]).unwrap().into(), false),
    ] {
        sheet.put_value("A1", value.clone());
        sheet.put("B1", "=islogical(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        let source = sheet.value("A1");
        assert_eq!(source.kind(), value.kind());
        if let Value::Literal(expected) = &value {
            assert!(matches!(source, Value::Literal(actual) if &actual == expected));
        }
    }
    sheet.put("C1", "=ISLOGICAL(FALSE())");
    sheet.put("C2", "=ISLOGICAL(1=1)");
    sheet.put("C3", "=ISLOGICAL(TRUE+0)");
    sheet.put("C4", "=ISLOGICAL(ISERROR(#N/A))");
    assert!(sheet.recalc().done);
    for at in ["C1", "C2", "C4"] {
        boolean(&sheet.value(at), true);
    }
    boolean(&sheet.value("C3"), false);
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    sheet.put("C5", "=ISLOGICAL(Other.data)");
    assert!(sheet.recalc().done);
    boolean(&sheet.value("C5"), false);
}

#[test]
fn r89_islogical_returns_false_for_every_error_and_preserves_its_source() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let origin = sheet.at("C4");
    let related = sheet.at("C5");
    for &kind in ErrorKind::ALL {
        let Value::Error(mut error) = Value::error_at(kind, &origin) else {
            unreachable!()
        };
        crate::shared::Shared::make_mut(&mut error).addresses = vec![related.clone()].into();
        sheet.put_value("A1", Value::Error(error));
        sheet.put("B1", "=ISLOGICAL(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), false);
        let source = sheet.error("A1");
        assert_eq!(source.kind, kind);
        assert_eq!(source.origin.as_ref(), Some(&origin));
        assert_eq!(source.addresses.as_ref(), std::slice::from_ref(&related));
    }
}

#[test]
fn f1_f2_islogical_transforms_one_level_and_rejects_nested_containers_at_their_positions() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let slots: Vec<_> = [
            Value::boolean(true),
            Value::boolean(false),
            Value::number(1.0),
            Value::text("TRUE"),
            Value::Empty,
            Value::error(ErrorKind::NotAvailable),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Flag"]).unwrap().into(),
            Value::number(2.0),
            Value::boolean(false),
        ]
        .into_iter()
        .map(Slot::new)
        .collect();
        sheet.put_value(
            "A1",
            if list {
                List::from_slots(slots).unwrap().into()
            } else {
                Array::from_rows(vec![slots[..6].to_vec(), slots[6..].to_vec()])
                    .unwrap()
                    .into()
            },
        );
        sheet.put("B1", "=ISLOGICAL(A1)");
        sheet.put("C1", "=7*3");
        assert!(sheet.recalc().done);
        assert_eq!(sheet.number("C1"), 21.0);
        let result = sheet.value("B1");
        let slots: Vec<&Slot> = match &result {
            Value::List(items) if list => {
                assert_eq!(items.len(), 12);
                items.iter().collect()
            }
            Value::Array(array) if !list => {
                assert_eq!((array.rows(), array.columns()), (2, 6));
                (0..12).map(|index| array.get(index / 6, index % 6).unwrap()).collect()
            }
            other => panic!("changed container kind: {other:?}"),
        };
        for (index, expected) in [
            (0, true),
            (1, true),
            (2, false),
            (3, false),
            (4, false),
            (5, false),
            (10, false),
            (11, true),
        ] {
            boolean(slots[index].value().unwrap(), expected);
        }
        for slot in &slots[6..10] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
    }
}

#[test]
fn f1_islogical_keeps_empty_singleton_range_and_formula_item_shapes() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    let at = sheet.at("A3");
    let formula = sheet.doc.compile("=FALSE()", &at, &sheet.functions).unwrap();
    sheet.put_value("A3", List::from_slots([Slot::formula(formula)]).unwrap().into());
    sheet.put("B1", "=ISLOGICAL(A1)");
    sheet.put("B2", "=ISLOGICAL(A2)");
    sheet.put("B3", "=ISLOGICAL({FALSE})");
    sheet.put("B4", "=ISLOGICAL(C1:C3)");
    sheet.put("B5", "=ISLOGICAL(A3)");
    sheet.put("C1", "=TRUE()");
    sheet.put("C2", "=FALSE()");
    assert!(sheet.recalc().done);
    assert!(matches!(sheet.value("B1"), Value::List(list) if list.is_empty()));
    assert!(matches!(sheet.value("B2"), Value::Array(array) if (array.rows(), array.columns()) == (0, 3)));
    let Value::Array(singleton) = sheet.value("B3") else {
        panic!("lost singleton")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), true);
    let Value::Array(range) = sheet.value("B4") else {
        panic!("lost range")
    };
    assert_eq!((range.rows(), range.columns()), (3, 1));
    for (row, expected) in [true, true, false].into_iter().enumerate() {
        boolean(range.get(row, 0).and_then(Slot::value).unwrap(), expected);
    }
    let Value::List(formulas) = sheet.value("B5") else {
        panic!("lost list")
    };
    boolean(formulas.get(0).and_then(Slot::value).unwrap(), true);
}

#[test]
fn r84_islogical_transforms_actual_spills_and_preserves_singleton_shape() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=SPILL({TRUE;FALSE;1;\"TRUE\";#N/A})");
    sheet.put("J1", "=ISLOGICAL(A1#)");
    assert!(sheet.recalc().done);
    let Value::Array(result) = sheet.value("J1") else {
        panic!("lost spill")
    };
    assert_eq!((result.rows(), result.columns()), (5, 1));
    for (row, expected) in [true, true, false, false, false].into_iter().enumerate() {
        boolean(result.get(row, 0).and_then(Slot::value).unwrap(), expected);
    }
    assert!(sheet.value("J2").is_empty(), "the transform must stay contained");
    sheet.put("A1", "=SPILL({FALSE})");
    assert!(sheet.recalc().done);
    let Value::Array(singleton) = sheet.value("J1") else {
        panic!("collapsed singleton")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), true);
    sheet.put("A1", "=SPILL({TRUE;FALSE})");
    sheet.put("A2", "blocked");
    sheet.put("J2", "=ISLOGICAL(A1)");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::Spill);
    boolean(&sheet.value("J1"), false);
    boolean(&sheet.value("J2"), false);
    sheet.put("A1", "=TRUE()");
    assert!(sheet.recalc().done);
    boolean(&sheet.value("J1"), false);
    boolean(&sheet.value("J2"), true);
}

#[test]
fn islogical_recalculates_and_classifies_cycle_errors_from_outside_the_cycle() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISLOGICAL(A1)");
    sheet.put("C1", "=NOT(ISLOGICAL(A1))");
    for (input, expected) in [
        ("=TRUE()", true),
        ("=FALSE()", true),
        ("TRUE", false),
        ("1", false),
        ("", false),
        ("=1/0", false),
        ("=A1", false),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        boolean(&sheet.value("C1"), !expected);
    }
    assert_eq!(sheet.error("A1").kind, ErrorKind::Cycle);
}
