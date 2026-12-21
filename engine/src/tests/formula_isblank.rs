//! FORMULAS.md ISBLANK, F1/F2: only Empty is blank; inspection does not coerce.

use super::recalc::Sheet;
use crate::kinds::ErrorKind;
use crate::shapes::shaped;
use crate::value::{Literal, Value};
use crate::{Array, Grid, List, Object, Slot, Table};

#[test]
fn isblank_recognizes_only_empty_and_never_coerces_literals() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    for (value, expected) in [
        (Value::Empty, true),
        (Value::number(0.0), false),
        (Value::number(-2.0), false),
        (Value::boolean(false), false),
        (Value::boolean(true), false),
        (Value::text(""), false),
        (Value::text(" "), false),
        (Value::Literal(Literal::Date(0.0)), false),
        (Value::Literal(Literal::Time(0.0)), false),
        (Value::Literal(Literal::DateTime(0.0)), false),
        (Value::Literal(Literal::Duration(0.0)), false),
    ] {
        sheet.put_value("A1", value);
        sheet.put("B1", "=isblank(A1)");
        assert!(sheet.recalc().done);
        assert!(matches!(sheet.value("B1"), Value::Literal(Literal::Boolean(actual)) if actual == expected));
    }
}

#[test]
fn r89_isblank_inspects_every_error_without_propagating_or_changing_it() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let origin = sheet.at("C4");
    for &kind in ErrorKind::ALL {
        sheet.put_value("A1", Value::error_at(kind, &origin));
        sheet.put("B1", "=ISBLANK(A1)");
        assert!(sheet.recalc().done);
        assert!(matches!(sheet.value("B1"), Value::Literal(Literal::Boolean(false))));
        assert_eq!(sheet.error("A1").kind, kind);
        assert_eq!(sheet.error("A1").origin.as_ref(), Some(&origin));
    }
}

#[test]
fn isblank_treats_whole_objects_tables_and_grids_as_present_values() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let mut object = Object::new();
    object
        .set("problem", Slot::new(Value::error(ErrorKind::NotAvailable)))
        .unwrap();
    for value in [
        Object::new().into(),
        object.into(),
        Table::new(&["Flag"]).unwrap().into(),
    ] {
        sheet.put_value("A1", value);
        sheet.put("B1", "=ISBLANK(A1)");
        assert!(sheet.recalc().done);
        assert!(matches!(sheet.value("B1"), Value::Literal(Literal::Boolean(false))));
    }
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    sheet.put("B2", "=ISBLANK(Other.data)");
    assert!(sheet.recalc().done);
    assert!(matches!(sheet.value("B2"), Value::Literal(Literal::Boolean(false))));
}

#[test]
fn f1_f2_isblank_maps_empty_items_and_rejects_nested_values_at_their_positions() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let slots = vec![
            Slot::new(Value::Empty),
            Slot::empty(),
            Slot::new(Value::number(0.0)),
            Slot::new(Value::text("")),
            Slot::new(Value::error(ErrorKind::Div0)),
            Slot::new(List::new().into()),
            Slot::new(Array::new(0, 2).unwrap().into()),
            Slot::new(Object::new().into()),
            Slot::new(Table::new(&["Flag"]).unwrap().into()),
            Slot::new(Value::boolean(false)),
        ];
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
        sheet.put("B1", "=ISBLANK(A1)");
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
            other => panic!("ISBLANK changed the outer container: {other:?}"),
        };
        for index in [0, 1] {
            assert!(matches!(
                slots[index].value(),
                Some(Value::Literal(Literal::Boolean(true)))
            ));
        }
        for index in [2, 3, 4, 9] {
            assert!(matches!(
                slots[index].value(),
                Some(Value::Literal(Literal::Boolean(false)))
            ));
        }
        for slot in &slots[5..9] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
    }
}

#[test]
fn f1_isblank_keeps_empty_singleton_and_range_shapes() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put_value("A3", Array::new(1, 1).unwrap().into());
    sheet.put("C2", "=\"\"");
    sheet.put("C3", "0");
    sheet.put("B1", "=ISBLANK(A1)");
    sheet.put("B2", "=ISBLANK(A2)");
    sheet.put("B3", "=ISBLANK(A3)");
    sheet.put("B4", "=ISBLANK(C1:C3)");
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
    for (row, expected) in [true, false, false].into_iter().enumerate() {
        assert!(
            matches!(range.get(row, 0).and_then(Slot::value), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
        );
    }
}

#[test]
fn r45_isblank_reads_evaluated_formula_items_inside_stored_containers() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        sheet.put("A2", "=\"\"");
        sheet.put("A3", "0");
        sheet.put("A4", "=1/0");
        let entries = sheet.doc.add_block();
        sheet.doc.set_block_name(entries, "Entries").unwrap();
        let value = if list {
            List::from_slots((0..4).map(|_| Slot::empty())).unwrap().into()
        } else {
            Array::new(2, 2).unwrap().into()
        };
        sheet
            .doc
            .set_property(entries, crate::document::DATA, Slot::new(value))
            .unwrap();
        for index in 0..4 {
            let text = if list {
                format!("Entries.data[{}]", index + 1)
            } else {
                format!("Entries.data[{}][{}]", index / 2 + 1, index % 2 + 1)
            };
            let at = sheet.at(&text);
            let formula = sheet
                .doc
                .compile(&format!("=Sheet!$A${}", index + 1), &at, &sheet.functions)
                .unwrap();
            sheet.doc.set_slot(&at, Slot::formula(formula)).unwrap();
        }
        sheet.put("B1", "=ISBLANK(Entries.data)");
        assert!(sheet.recalc().done);
        let result = sheet.value("B1");
        for (index, expected) in [true, false, false, false].into_iter().enumerate() {
            let slot = match &result {
                Value::List(items) if list => items.get(index).unwrap(),
                Value::Array(array) if !list => array.get(index / 2, index % 2).unwrap(),
                other => panic!("ISBLANK changed the outer container: {other:?}"),
            };
            assert!(matches!(slot.value(), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected));
        }
        sheet.put("A1", "present");
        assert!(sheet.recalc().done);
        let slot = match sheet.value("B1") {
            Value::List(items) => items.get(0).unwrap().clone(),
            Value::Array(array) => array.get(0, 0).unwrap().clone(),
            other => panic!("ISBLANK changed the outer container: {other:?}"),
        };
        assert!(matches!(slot.value(), Some(Value::Literal(Literal::Boolean(false)))));
    }
}

#[test]
fn isblank_recalculates_on_edits_and_inspects_cycles_from_outside() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISBLANK(A1)");
    sheet.put("C1", "=NOT(ISBLANK(A1))");
    for (input, expected) in [
        ("", true),
        ("=A2", true),
        ("=\"\"", false),
        ("0", false),
        ("=1/0", false),
        ("", true),
    ] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        assert!(matches!(sheet.value("B1"), Value::Literal(Literal::Boolean(actual)) if actual == expected));
        assert!(matches!(sheet.value("C1"), Value::Literal(Literal::Boolean(actual)) if actual != expected));
    }
    sheet.put("A1", "=A1");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::Cycle);
    assert!(matches!(sheet.value("B1"), Value::Literal(Literal::Boolean(false))));
}
