//! FORMULAS.md ISEVEN and F1/F2: numeric parity without Text conversion.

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
fn iseven_checks_numbers_without_integer_cast_overflow_and_keeps_excel_fraction_edges() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    for (number, expected) in [
        (0.0, true),
        (-0.0, true),
        (1.0, false),
        (2.0, true),
        (2.9, true),
        (-2.9, true),
        (3.9, false),
        (-3.9, false),
        (f64::MIN_POSITIVE, true),
        (f64::from_bits(1), true),
        (0.9999999998, true),
        (0.99999999995, false),
        (1.9999999998, false),
        (1.99999999995, true),
        (-1.9999999998, false),
        (-1.99999999995, true),
        (999.99999999995, true),
        (999_999.9999999999, true),
        (9_007_199_254_740_991.0, false),
        (9_007_199_254_740_992.0, true),
        (1e20, true),
        (1e307, true),
        (f64::MAX, true),
    ] {
        sheet.put_value("A1", Value::number(number));
        sheet.put("B1", "=iseven(A1)");
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        assert_eq!(sheet.number("A1"), number);
    }
    sheet.put("C1", "=ISEVEN(-3.9)");
    sheet.put("C2", "=ISEVEN(2.9)");
    assert!(sheet.recalc().done);
    boolean(&sheet.value("C1"), false);
    boolean(&sheet.value("C2"), true);
}

#[test]
fn iseven_accepts_empty_as_zero_but_rejects_text_boolean_and_other_typed_values() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISEVEN(A1)");
    assert!(sheet.recalc().done);
    boolean(&sheet.value("B1"), true);
    for value in [
        Value::text("2"),
        Value::text(" 2 "),
        Value::text("2e3"),
        Value::text("$2"),
        Value::text("2%"),
        Value::text("1,000"),
        Value::text("2020-01-01"),
        Value::text("00123"),
        Value::text(""),
        Value::text("word"),
        Value::boolean(true),
        Value::boolean(false),
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
        Object::new().into(),
        Table::new(&["Value"]).unwrap().into(),
    ] {
        sheet.put_value("A1", value.clone());
        assert!(sheet.recalc().done);
        assert_eq!(sheet.error("B1").kind, ErrorKind::Value);
        let source = sheet.value("A1");
        assert_eq!(source.kind(), value.kind());
        if let Value::Literal(expected) = &value {
            assert!(matches!(source, Value::Literal(actual) if &actual == expected));
        }
    }
    sheet.put("C1", "=ISEVEN(\"2\")");
    sheet.put("C2", "=ISEVEN(TRUE)");
    sheet.put("C3", "=7*3");
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    sheet.put("C4", "=ISEVEN(Other.data)");
    assert!(sheet.recalc().done);
    for at in ["C1", "C2", "C4"] {
        assert_eq!(sheet.error(at).kind, ErrorKind::Value);
    }
    assert_eq!(sheet.number("C3"), 21.0);
}

#[test]
fn r89_iseven_propagates_every_error_and_preserves_its_origin_and_related_addresses() {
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
        sheet.put("B1", "=ISEVEN(A1)");
        assert!(sheet.recalc().done);
        for at in ["A1", "B1"] {
            let result = sheet.error(at);
            assert_eq!(result.kind, kind);
            assert_eq!(result.origin.as_ref(), Some(&origin));
            assert_eq!(result.addresses.as_ref(), std::slice::from_ref(&related));
        }
    }
}

#[test]
fn f1_f2_iseven_transforms_one_level_and_keeps_valid_neighbors_of_errors() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let origin = sheet.at("C4");
        let slots: Vec<_> = [
            Value::number(2.9),
            Value::number(-3.9),
            Value::Empty,
            Value::text("2"),
            Value::boolean(false),
            Value::error_at(ErrorKind::NotAvailable, &origin),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Value"]).unwrap().into(),
            Value::Literal(Literal::Date(0.0)),
            Value::number(4.0),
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
        sheet.put("B1", "=ISEVEN(A1)");
        sheet.put("B2", "=7*3");
        assert!(sheet.recalc().done);
        assert_eq!(sheet.number("B2"), 21.0);
        let result = sheet.value("B1");
        let slots: Vec<&Slot> = match &result {
            Value::List(items) if list => {
                assert_eq!(items.len(), 12);
                items.iter().collect()
            }
            Value::Array(array) if !list => {
                assert_eq!((array.rows(), array.columns()), (2, 6));
                (0..12).map(|i| array.get(i / 6, i % 6).unwrap()).collect()
            }
            other => panic!("changed container kind: {other:?}"),
        };
        for (index, expected) in [(0, true), (1, false), (2, true), (11, true)] {
            boolean(slots[index].value().unwrap(), expected);
        }
        for index in [3, 4, 6, 7, 8, 9, 10] {
            assert_eq!(slots[index].value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
        let Some(Value::Error(error)) = slots[5].value() else {
            panic!("lost error")
        };
        assert_eq!(error.kind, ErrorKind::NotAvailable);
        assert_eq!(error.origin.as_ref(), Some(&origin));
    }
}

#[test]
fn f1_iseven_keeps_empty_singleton_and_range_shapes_and_evaluates_formula_items() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put("B1", "=ISEVEN(A1)");
    sheet.put("B2", "=ISEVEN(A2)");
    sheet.put("B3", "=ISEVEN({2})");
    sheet.put("B4", "=ISEVEN(C1:C3)");
    sheet.put("C2", "3");
    sheet.put("C3", "=1/0");
    let at = sheet.at("A3");
    let formula = sheet.doc.compile("=2*3", &at, &sheet.functions).unwrap();
    sheet.put_value("A3", List::from_slots([Slot::formula(formula)]).unwrap().into());
    sheet.put("B5", "=ISEVEN(A3)");
    assert!(sheet.recalc().done);
    assert!(matches!(sheet.value("B1"), Value::List(list) if list.is_empty()));
    assert!(matches!(sheet.value("B2"), Value::Array(a) if (a.rows(), a.columns()) == (0, 3)));
    let Value::Array(singleton) = sheet.value("B3") else {
        panic!("lost singleton")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), true);
    let Value::Array(range) = sheet.value("B4") else {
        panic!("lost range")
    };
    assert_eq!((range.rows(), range.columns()), (3, 1));
    boolean(range.get(0, 0).and_then(Slot::value).unwrap(), true);
    boolean(range.get(1, 0).and_then(Slot::value).unwrap(), false);
    assert_eq!(
        range.get(2, 0).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Div0)
    );
    let Value::List(formula) = sheet.value("B5") else {
        panic!("lost list")
    };
    boolean(formula.get(0).and_then(Slot::value).unwrap(), true);
}

#[test]
fn r84_iseven_transforms_spill_references_and_preserves_singleton_shape() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=SPILL({2,3;\"2\",#N/A})");
    sheet.put("J1", "=ISEVEN(A1#)");
    assert!(sheet.recalc().done);
    let Value::Array(result) = sheet.value("J1") else {
        panic!("lost spill")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
    boolean(result.get(0, 0).and_then(Slot::value).unwrap(), true);
    boolean(result.get(0, 1).and_then(Slot::value).unwrap(), false);
    assert_eq!(
        result.get(1, 0).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    assert_eq!(
        result.get(1, 1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    sheet.put("A1", "=SPILL({2})");
    assert!(sheet.recalc().done);
    let Value::Array(singleton) = sheet.value("J1") else {
        panic!("collapsed singleton")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    boolean(singleton.get(0, 0).and_then(Slot::value).unwrap(), true);
    sheet.put("A1", "=SPILL({1;2})");
    sheet.put("A2", "blocked");
    sheet.put("J2", "=ISEVEN(A1)");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("J1").kind, ErrorKind::Ref);
    assert_eq!(sheet.error("J2").kind, ErrorKind::Spill);
    sheet.put("A1", "2");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("J1").kind, ErrorKind::Ref);
}

#[test]
fn iseven_recalculates_after_edits_and_propagates_cycles_from_outside() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=ISEVEN(A1)");
    sheet.put("C1", "=NOT(ISEVEN(A1))");
    for (input, expected) in [("2", true), ("3", false), ("-2.9", true), ("", true)] {
        sheet.put("A1", input);
        assert!(sheet.recalc().done);
        boolean(&sheet.value("B1"), expected);
        boolean(&sheet.value("C1"), !expected);
    }
    sheet.put("A1", "=A1");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("B1").kind, ErrorKind::Cycle);
    assert_eq!(sheet.error("C1").kind, ErrorKind::Cycle);
}
