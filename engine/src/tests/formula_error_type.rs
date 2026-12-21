//! FORMULAS.md ERROR.TYPE, F1/F2: error inspection, not propagation.

use super::recalc::Sheet;
use crate::kinds::ErrorKind;
use crate::shapes::shaped;
use crate::value::{Literal, Value};
use crate::{Array, Grid, List, Object, Slot, Table};

#[test]
fn error_type_returns_stable_codes_for_every_r89_error_kind() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let origin = sheet.at("C4");
    for (kind, code) in [
        (ErrorKind::Null, 1.0),
        (ErrorKind::Div0, 2.0),
        (ErrorKind::Value, 3.0),
        (ErrorKind::Ref, 4.0),
        (ErrorKind::Name, 5.0),
        (ErrorKind::Num, 6.0),
        (ErrorKind::NotAvailable, 7.0),
        (ErrorKind::Spill, 9.0),
        (ErrorKind::Calc, 14.0),
        (ErrorKind::Cycle, 101.0),
    ] {
        sheet.put_value("A1", Value::error_at(kind, &origin));
        sheet.put("B1", "=error.type(A1)");
        assert!(sheet.recalc().done);
        assert_eq!(sheet.number("B1"), code, "{kind:?}");
        assert_eq!(sheet.error("A1").origin.as_ref(), Some(&origin));
    }
}

#[test]
fn error_type_returns_na_for_non_errors_without_converting_them() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    for value in [
        Value::Empty,
        Value::number(0.0),
        Value::number(2.0),
        Value::boolean(false),
        Value::text(""),
        Value::text("#DIV/0!"),
        Value::Literal(Literal::Date(0.0)),
        Value::Literal(Literal::Time(0.0)),
        Value::Literal(Literal::DateTime(0.0)),
        Value::Literal(Literal::Duration(0.0)),
        Object::new().into(),
        Table::new(&["Flag"]).unwrap().into(),
    ] {
        sheet.put_value("A1", value);
        sheet.put("B1", "=ERROR.TYPE(A1)");
        assert!(sheet.recalc().done);
        assert_eq!(sheet.error("B1").kind, ErrorKind::NotAvailable);
    }
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    sheet.put("B2", "=ERROR.TYPE(Other.data)");
    sheet.recalc();
    assert_eq!(sheet.error("B2").kind, ErrorKind::NotAvailable);
}

#[test]
fn f1_f2_error_type_rejects_nested_items_and_inspects_their_neighbors() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let values = [
            Value::error(ErrorKind::Div0),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Flag"]).unwrap().into(),
            Value::Empty,
            Value::text("#N/A"),
            Value::error(ErrorKind::NotAvailable),
        ];
        let slots: Vec<_> = values.into_iter().map(Slot::new).collect();
        sheet.put_value(
            "A1",
            if list {
                List::from_slots(slots).unwrap().into()
            } else {
                Array::from_rows(vec![slots[..4].to_vec(), slots[4..].to_vec()])
                    .unwrap()
                    .into()
            },
        );
        sheet.put("B1", "=ERROR.TYPE(A1)");
        sheet.put("C1", "=7*3");
        assert!(sheet.recalc().done);
        assert_eq!(sheet.number("C1"), 21.0);
        let result = sheet.value("B1");
        let slots: Vec<&Slot> = match &result {
            Value::List(items) if list => {
                assert_eq!(items.len(), 8);
                items.iter().collect()
            }
            Value::Array(array) if !list => {
                assert_eq!((array.rows(), array.columns()), (2, 4));
                (0..8).map(|i| array.get(i / 4, i % 4).unwrap()).collect()
            }
            other => panic!("ERROR.TYPE changed the outer container: {other:?}"),
        };
        for (index, code) in [(0, 2.0), (7, 7.0)] {
            assert!(matches!(slots[index].value(), Some(Value::Literal(Literal::Number(n))) if *n == code));
        }
        for slot in &slots[1..5] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
        for slot in &slots[5..7] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::NotAvailable));
        }
    }
}

#[test]
fn f1_error_type_keeps_empty_and_singleton_container_shapes() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put("B1", "=ERROR.TYPE(A1)");
    sheet.put("B2", "=ERROR.TYPE(A2)");
    sheet.put("B3", "=ERROR.TYPE({#N/A})");
    sheet.put("B4", "=ERROR.TYPE(A3:A5)");
    sheet.recalc();
    assert!(matches!(sheet.value("B1"), Value::List(list) if list.is_empty()));
    assert!(matches!(sheet.value("B2"), Value::Array(a) if (a.rows(), a.columns()) == (0, 3)));
    let Value::Array(singleton) = sheet.value("B3") else {
        panic!("lost singleton array")
    };
    assert_eq!((singleton.rows(), singleton.columns()), (1, 1));
    assert!(matches!(
        singleton.get(0, 0).and_then(Slot::value),
        Some(Value::Literal(Literal::Number(7.0)))
    ));
    let Value::Array(range) = sheet.value("B4") else {
        panic!("lost range shape")
    };
    assert_eq!((range.rows(), range.columns()), (3, 1));
    for row in 0..3 {
        assert_eq!(
            range.get(row, 0).and_then(Slot::value).unwrap().error_kind(),
            Some(ErrorKind::NotAvailable)
        );
    }
}

#[test]
fn r83_error_type_reads_a_cycle_from_outside_and_updates_when_it_breaks() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=B1");
    sheet.put("B1", "=A1");
    sheet.put("C1", "=ERROR.TYPE(A1)");
    sheet.put("C2", "=ERROR.TYPE(ERROR.TYPE(A1))");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.number("C1"), 101.0);
    assert_eq!(sheet.error("C2").kind, ErrorKind::NotAvailable);
    sheet.put("A1", "=1/0");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.number("C1"), 2.0);
    sheet.put("A1", "5");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("C1").kind, ErrorKind::NotAvailable);
    assert_eq!(sheet.number("C2"), 7.0);
}
