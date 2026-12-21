//! FORMULAS.md ISNA and F1/F2: inspect only #N/A at one container level.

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
fn r89_isna_recognizes_only_na_without_propagating_or_changing_any_source_error() {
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
        sheet.put("B1", "=isna(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), kind == ErrorKind::NotAvailable);
        let source = sheet.error("A1");
        assert_eq!(source.kind, kind);
        assert_eq!(source.origin.as_ref(), Some(&origin));
        assert_eq!(source.addresses.as_ref(), std::slice::from_ref(&related));
    }
}

#[test]
fn isna_does_not_convert_numbers_booleans_text_or_empty_to_an_error() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    for value in [
        Value::Empty,
        Value::number(0.0),
        Value::number(7.0),
        Value::number(2042.0),
        Value::boolean(true),
        Value::boolean(false),
        Value::text("#N/A"),
        Value::text("N/A"),
        Value::text("7"),
        Value::text(""),
        Value::text(" "),
    ] {
        sheet.put_value("A1", value.clone());
        sheet.put("B1", "=ISNA(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), false);
        let source = sheet.value("A1");
        assert_eq!(source.kind(), value.kind());
        if let Value::Literal(expected) = &value {
            assert!(matches!(source, Value::Literal(actual) if &actual == expected));
        }
    }
    for (at, formula, expected) in [
        ("C1", "=ISNA(#N/A+1)", true),
        ("C2", "=ISNA(ISNA(#N/A))", false),
        ("C3", "=NOT(ISNA(#N/A))", false),
        ("C4", "=ISLOGICAL(ISNA(#N/A))", true),
        ("C5", "=ISNA(NOT(\"word\"))", false),
    ] {
        sheet.put(at, formula);
        assert!(sheet.recalc().done);
        boolean(&sheet.value(at), expected);
    }
}

#[test]
fn isna_returns_false_for_temporals_and_whole_containers_without_searching_inside() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let mut object = Object::new();
    object
        .set("problem", Slot::new(Value::error(ErrorKind::NotAvailable)))
        .unwrap();
    let mut table = Table::new(&["Problem"]).unwrap();
    table
        .push_row(vec![Slot::new(Value::error(ErrorKind::NotAvailable))])
        .unwrap();
    for value in [
        Value::Literal(Literal::Date(45000.0)),
        Value::Literal(Literal::Time(0.5)),
        Value::Literal(Literal::DateTime(45000.5)),
        Value::Literal(Literal::Duration(-1.0)),
        Object::new().into(),
        object.into(),
        Table::new(&["Problem"]).unwrap().into(),
        table.into(),
    ] {
        sheet.put_value("A1", value.clone());
        sheet.put("B1", "=ISNA(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), false);
        assert_eq!(sheet.value("A1").kind(), value.kind());
    }
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    let mut grid = Grid::new();
    grid.set(0, 0, Slot::new(Value::error(ErrorKind::NotAvailable)))
        .unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(grid.into()))
        .unwrap();
    sheet.put("B2", "=ISNA(Other.data)");
    assert!(sheet.recalc().done);
    boolean(&sheet.value("B2"), false);
}

#[test]
fn f1_f2_isna_transforms_one_level_and_rejects_nested_containers_at_their_positions() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let slots: Vec<_> = [
            Value::error(ErrorKind::NotAvailable),
            Value::error(ErrorKind::Div0),
            Value::Empty,
            Value::text("#N/A"),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Problem"]).unwrap().into(),
            Value::error(ErrorKind::NotAvailable),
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
        sheet.put("B1", "=ISNA(A1)");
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
        for (index, expected) in [(0, true), (1, false), (2, false), (3, false), (8, true), (9, false)] {
            boolean(slots[index].value().unwrap(), expected);
        }
        for slot in &slots[4..8] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
    }
}

#[test]
fn f1_isna_preserves_empty_singleton_range_and_formula_item_shapes() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put_value("A3", Array::new(3, 0).unwrap().into());
    let at = sheet.at("A4");
    let formula = sheet.doc.compile("=#N/A", &at, &sheet.functions).unwrap();
    sheet.put_value("A4", List::from_slots([Slot::formula(formula)]).unwrap().into());
    for (at, formula) in [
        ("B1", "=ISNA(A1)"),
        ("B2", "=ISNA(A2)"),
        ("B3", "=ISNA(A3)"),
        ("B4", "=ISNA({#N/A})"),
        ("B5", "=ISNA(C1:C3)"),
        ("B6", "=ISNA(A4)"),
        ("C2", "=#N/A"),
        ("C3", "=1/0"),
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
fn r84_isna_transforms_real_spills_and_requires_an_explicit_spill_for_hash_references() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=SPILL({#N/A,1;\"#N/A\",#DIV/0!})");
    sheet.put("J1", "=ISNA(A1#)");
    assert!(sheet.recalc().done);
    let Value::Array(result) = sheet.value("J1") else {
        panic!("lost spill")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
    for (index, expected) in [true, false, false, false].into_iter().enumerate() {
        boolean(
            result.get(index / 2, index % 2).and_then(Slot::value).unwrap(),
            expected,
        );
    }
    assert!(sheet.value("J2").is_empty(), "the transform must stay contained");
    for (input, expected) in [
        ("=SPILL({#N/A})", true),
        ("=SPILL({1})", false),
        ("=SPILL({#DIV/0!})", false),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        let Value::Array(singleton) = sheet.value("J1") else {
            panic!("collapsed singleton")
        };
        assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
        boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), expected);
    }
    sheet.put("A1", "=SPILL({#N/A;1})");
    sheet.put("A2", "blocked");
    sheet.put("J2", "=ISNA(A1)");
    sheet.put("J3", "=A1#");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::Spill);
    assert_eq!(sheet.error("J3").kind, ErrorKind::Ref);
    boolean(&sheet.value("J1"), false);
    boolean(&sheet.value("J2"), false);
    // Excel reads #N/A through A1# here; Grid's locked R84/ reads #REF!.
    sheet.put("A1", "=#N/A");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::NotAvailable);
    assert_eq!(sheet.error("J3").kind, ErrorKind::Ref);
    boolean(&sheet.value("J1"), false);
    boolean(&sheet.value("J2"), true);
}

#[test]
fn isna_recalculates_and_classifies_cycle_errors_from_outside_the_cycle() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISNA(A1)");
    sheet.put("C1", "=NOT(ISNA(A1))");
    for (input, expected) in [
        ("=#N/A", true),
        ("=1/0", false),
        ("#N/A", false),
        ("", false),
        ("=A1", false),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        boolean(&sheet.value("C1"), !expected);
    }
    assert_eq!(sheet.error("A1").kind, ErrorKind::Cycle);
}
