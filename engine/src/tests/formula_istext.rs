//! FORMULAS.md ISTEXT and F1/F2: classify Text without conversion or descent.

use super::PushRow;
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
fn istext_distinguishes_empty_from_text_and_does_not_convert_or_search_values() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let mut object = Object::new();
    object.set("text", Slot::new(Value::text("word"))).unwrap();
    let mut table = Table::new(&["Text"]).unwrap();
    table.push_row(vec![Slot::new(Value::text("word"))]).unwrap();
    for (value, expected) in [
        (Value::Empty, false),
        (Value::number(0.0), false),
        (Value::number(-2.5), false),
        (Value::boolean(true), false),
        (Value::boolean(false), false),
        (Value::text(""), true),
        (Value::text(" "), true),
        (Value::text("\u{a0}"), true),
        (Value::text("\u{200b}"), true),
        (Value::text("😀"), true),
        (Value::text("1"), true),
        (Value::text("TRUE"), true),
        (Value::text("#N/A"), true),
        (Value::Literal(Literal::Date(45000.0)), false),
        (Value::Literal(Literal::Time(0.5)), false),
        (Value::Literal(Literal::DateTime(45000.5)), false),
        (Value::Literal(Literal::Duration(-1.0)), false),
        (Object::new().into(), false),
        (object.into(), false),
        (Table::new(&["Text"]).unwrap().into(), false),
        (table.into(), false),
    ] {
        sheet.put_value("A1", value.clone());
        sheet.put("B1", "=istext(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        let source = sheet.value("A1");
        assert_eq!(source.kind(), value.kind());
        if let Value::Literal(expected) = &value {
            assert!(matches!(source, Value::Literal(actual) if &actual == expected));
        }
    }
    for (at, formula, expected) in [
        ("C1", "=ISTEXT(1&\"\")", true),
        ("C2", "=ISTEXT(NOT(\"word\"))", false),
        ("C3", "=ISTEXT(ISNA(#N/A))", false),
        ("C4", "=NOT(ISTEXT(\"word\"))", false),
        ("C5", "=ISTEXT(ISTEXT(\"word\"))", false),
    ] {
        sheet.put(at, formula);
        assert!(sheet.recalc().done);
        boolean(&sheet.value(at), expected);
    }
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    let mut grid = Grid::new();
    grid.set(0, 0, Slot::new(Value::text("word"))).unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(grid.into()))
        .unwrap();
    sheet.put("C6", "=ISTEXT(Other.data)");
    assert!(sheet.recalc().done);
    boolean(&sheet.value("C6"), false);
}

#[test]
fn r89_istext_recognizes_every_error_as_nontext_without_changing_its_source() {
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
        sheet.put("B1", "=ISTEXT(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), false);
        let source = sheet.error("A1");
        assert_eq!(source.kind, kind);
        assert_eq!(source.origin.as_ref(), Some(&origin));
        assert_eq!(source.addresses.as_ref(), std::slice::from_ref(&related));
    }
}

#[test]
fn f1_f2_istext_checks_one_level_and_rejects_nested_containers_at_their_positions() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let slots: Vec<_> = [
            Value::Empty,
            Value::text(""),
            Value::error(ErrorKind::NotAvailable),
            Value::number(1.0),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Text"]).unwrap().into(),
            Value::text("word"),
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
                Array::from_rows(vec![slots[..5].to_vec(), slots[5..].to_vec()])
                    .unwrap()
                    .into()
            },
        );
        sheet.put("B1", "=ISTEXT(A1)");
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
                (0..10).map(|index| array.get(index / 5, index % 5).unwrap()).collect()
            }
            other => panic!("changed container kind: {other:?}"),
        };
        for (index, expected) in [(0, false), (1, true), (2, false), (3, false), (8, true), (9, false)] {
            boolean(slots[index].value().unwrap(), expected);
        }
        for slot in &slots[4..8] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
    }
}

#[test]
fn f1_istext_preserves_empty_singleton_range_and_formula_item_shapes() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put_value("A3", Array::new(3, 0).unwrap().into());
    let at = sheet.at("A4");
    let formula = sheet.doc.compile("=\"\"", &at, &sheet.functions).unwrap();
    sheet.put_value("A4", List::from_slots([Slot::formula(formula)]).unwrap().into());
    for (at, formula) in [
        ("B1", "=ISTEXT(A1)"),
        ("B2", "=ISTEXT(A2)"),
        ("B3", "=ISTEXT(A3)"),
        ("B4", "=ISTEXT({\"\"})"),
        ("B5", "=ISTEXT(C1:C3)"),
        ("B6", "=ISTEXT(A4)"),
        ("C2", "=\"\""),
        ("C3", "=#N/A"),
    ] {
        sheet.put(at, formula);
    }
    assert!(sheet.recalc().done);
    assert!(matches!(sheet.value("B1"), Value::List(list) if list.is_empty()));
    assert!(matches!(sheet.value("B2"), Value::Array(array) if (array.rows(), array.columns()) == (0, 3)));
    assert!(matches!(sheet.value("B3"), Value::Array(array) if (array.rows(), array.columns()) == (3, 0)));
    let Value::Array(singleton) = sheet.value("B4") else {
        panic!("lost singleton")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), true);
    let Value::Array(range) = sheet.value("B5") else {
        panic!("lost range")
    };
    assert_eq!((range.rows(), range.columns()), (3, 1));
    for (row, expected) in [false, true, false].into_iter().enumerate() {
        boolean(range.get(row, 0).and_then(Slot::value).unwrap(), expected);
    }
    let Value::List(formulas) = sheet.value("B6") else {
        panic!("lost list")
    };
    boolean(formulas.get(0).and_then(Slot::value).unwrap(), true);
}

#[test]
fn r84_istext_transforms_spills_and_requires_an_explicit_spill_for_hash_references() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=SPILL({1,\"word\";\"\",#N/A})");
    sheet.put("J1", "=ISTEXT(A1#)");
    assert!(sheet.recalc().done);
    let Value::Array(result) = sheet.value("J1") else {
        panic!("lost spill")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
    for (index, expected) in [false, true, true, false].into_iter().enumerate() {
        boolean(
            result.get(index / 2, index % 2).and_then(Slot::value).unwrap(),
            expected,
        );
    }
    assert!(sheet.value("J2").is_empty(), "the transform must stay contained");
    for (input, expected) in [
        ("=SPILL({\"word\"})", true),
        ("=SPILL({\"\"})", true),
        ("=SPILL({1})", false),
        ("=SPILL({#N/A})", false),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        let Value::Array(singleton) = sheet.value("J1") else {
            panic!("collapsed singleton")
        };
        assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
        boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), expected);
    }
    sheet.put("A1", "=SPILL({\"word\";\"next\"})");
    sheet.put("A2", "blocked");
    sheet.put("J2", "=ISTEXT(A1)");
    sheet.put("J3", "=A1#");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::Spill);
    assert_eq!(sheet.error("J3").kind, ErrorKind::Ref);
    boolean(&sheet.value("J1"), false);
    boolean(&sheet.value("J2"), false);
    // Excel reads Text through A1# here; Grid's locked R84/ reads #REF!.
    for input in ["=\"word\"", "=\"\""] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        assert_eq!(sheet.error("J3").kind, ErrorKind::Ref);
        boolean(&sheet.value("J1"), false);
        boolean(&sheet.value("J2"), true);
    }
}

#[test]
fn istext_recalculates_and_classifies_cycle_errors_from_outside_the_cycle() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISTEXT(A1)");
    sheet.put("C1", "=NOT(ISTEXT(A1))");
    for (input, expected) in [
        ("word", true),
        ("", false),
        ("1", false),
        ("=1/0", false),
        ("=\"\"", true),
        ("=A1", false),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        boolean(&sheet.value("C1"), !expected);
    }
    assert_eq!(sheet.error("A1").kind, ErrorKind::Cycle);
}
