//! FORMULAS.md ISNUMBER: exact type inspection, one container level.
use super::recalc::Sheet;
use crate::shapes::shaped;
use crate::*;

fn boolean(value: &Value, expected: bool) {
    assert!(
        matches!(value, Value::Literal(Literal::Boolean(actual)) if *actual == expected),
        "{value:?}"
    );
}

#[test]
fn isnumber_inspects_types_without_converting_or_searching_whole_values() {
    let mut s = Sheet::new();
    s.functions = shaped();
    let mut object = Object::new();
    object.set("number", Slot::new(Value::number(2.0))).unwrap();
    for value in [
        Value::number(0.0),
        Value::number(-3.9),
        Value::number(1e100),
        Value::text("2"),
        Value::text(""),
        Value::text("TRUE"),
        Value::text("$2"),
        Value::boolean(true),
        Value::boolean(false),
        Value::Empty,
        Value::Literal(Literal::Date(2.0)),
        Value::Literal(Literal::Time(2.0)),
        Value::Literal(Literal::DateTime(2.0)),
        Value::Literal(Literal::Duration(2.0)),
        Object::new().into(),
        object.into(),
        Table::new(&["Number"]).unwrap().into(),
    ] {
        let expected = matches!(value, Value::Literal(Literal::Number(_)));
        let kind = value.kind();
        s.put_value("A1", value);
        s.put("B1", "=isnumber(A1)");
        assert!(s.recalc().done);
        boolean(&s.value("B1"), expected);
        assert_eq!(s.value("A1").kind(), kind);
    }
    let other = s.doc.add_block();
    s.doc.set_block_name(other, "Other").unwrap();
    s.doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    s.put("B2", "=ISNUMBER(Other.data)");
    s.put("B3", "=ISNUMBER(A9)");
    s.put("A9", "=A10");
    assert!(s.recalc().done);
    boolean(&s.value("B2"), false);
    boolean(&s.value("B3"), false);
}

#[test]
fn isnumber_classifies_every_error_without_changing_metadata() {
    let mut s = Sheet::new();
    s.functions = shaped();
    let origin = s.at("C4");
    let related = s.at("C5");
    for &kind in ErrorKind::ALL {
        let Value::Error(mut error) = Value::error_at(kind, &origin) else {
            unreachable!()
        };
        crate::shared::Shared::make_mut(&mut error).addresses = vec![related.clone()].into();
        s.put_value("A1", Value::Error(error));
        s.put("B1", "=ISNUMBER(A1)");
        assert!(s.recalc().done);
        boolean(&s.value("B1"), false);
        let source = s.error("A1");
        assert_eq!(source.kind, kind);
        assert_eq!(source.origin.as_ref(), Some(&origin));
        assert_eq!(source.addresses.as_ref(), std::slice::from_ref(&related));
    }
}

#[test]
fn isnumber_transforms_immediate_items_and_preserves_nested_error_positions() {
    for list in [true, false] {
        let mut s = Sheet::new();
        s.functions = shaped();
        let slots: Vec<_> = [
            Value::number(1.0),
            Value::text("1"),
            Value::Empty,
            Value::boolean(true),
            List::new().into(),
            Array::new(0, 2).unwrap().into(),
            Object::new().into(),
            Table::new(&["Number"]).unwrap().into(),
            Value::number(-2.0),
            Value::error(ErrorKind::NotAvailable),
        ]
        .into_iter()
        .map(Slot::new)
        .collect();
        s.put_value(
            "A1",
            if list {
                List::from_slots(slots).unwrap().into()
            } else {
                Array::from_rows(vec![slots[..5].to_vec(), slots[5..].to_vec()])
                    .unwrap()
                    .into()
            },
        );
        s.put("B1", "=ISNUMBER(A1)");
        assert!(s.recalc().done);
        let result = s.value("B1");
        let values: Vec<&Slot> = match &result {
            Value::List(items) if list => {
                assert_eq!(items.len(), 10);
                items.iter().collect()
            }
            Value::Array(array) if !list => {
                assert_eq!((array.rows(), array.columns()), (2, 5));
                (0..10).map(|i| array.get(i / 5, i % 5).unwrap()).collect()
            }
            other => panic!("lost shape: {other:?}"),
        };
        for i in [0, 1, 2, 3, 8, 9] {
            boolean(values[i].value().unwrap(), i == 0 || i == 8);
        }
        for slot in &values[4..8] {
            assert_eq!(slot.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
    }
}

#[test]
fn isnumber_preserves_empty_singleton_and_formula_item_shapes() {
    let mut s = Sheet::new();
    s.functions = shaped();
    s.put_value("A1", List::new().into());
    s.put_value("A2", Array::new(0, 3).unwrap().into());
    let at = s.at("A3");
    let formula = s.doc.compile("=1+2", &at, &s.functions).unwrap();
    s.put_value("A3", List::from_slots([Slot::formula(formula)]).unwrap().into());
    s.put("B1", "=ISNUMBER(A1)");
    s.put("B2", "=ISNUMBER(A2)");
    s.put("B3", "=ISNUMBER(A3)");
    s.put("B4", "=ISNUMBER({1})");
    assert!(s.recalc().done);
    assert!(matches!(s.value("B1"), Value::List(items) if items.is_empty()));
    assert!(matches!(s.value("B2"), Value::Array(a) if (a.rows(), a.columns()) == (0, 3)));
    let Value::List(items) = s.value("B3") else {
        panic!("lost list")
    };
    boolean(items.get(0).and_then(Slot::value).unwrap(), true);
    let Value::Array(a) = s.value("B4") else {
        panic!("lost singleton")
    };
    assert_eq!((a.rows(), a.columns()), (1, 1));
    boolean(a.get(0, 0).and_then(Slot::value).unwrap(), true);
}

#[test]
fn isnumber_reads_real_spills_and_recalculates_after_edits() {
    let mut s = Sheet::new();
    s.functions = shaped();
    s.put("A1", "=SPILL({1;\"1\";TRUE;#N/A})");
    s.put("J1", "=ISNUMBER(A1#)");
    assert!(s.recalc().done);
    let Value::Array(a) = s.value("J1") else {
        panic!("lost spill")
    };
    assert_eq!((a.rows(), a.columns()), (4, 1));
    for row in 0..4 {
        boolean(a.get(row, 0).and_then(Slot::value).unwrap(), row == 0);
    }
    assert!(s.value("J2").is_empty());
    s.put("A1", "=SPILL({1})");
    assert!(s.recalc().done);
    assert!(matches!(s.value("J1"), Value::Array(a) if (a.rows(), a.columns()) == (1, 1)));
    s.put("A1", "=SPILL({1;2})");
    s.put("A2", "blocked");
    s.put("J2", "=ISNUMBER(A1)");
    assert!(s.recalc().done);
    assert_eq!(s.error("A1").kind, ErrorKind::Spill);
    boolean(&s.value("J1"), false);
    boolean(&s.value("J2"), false);
    s.put("A1", "=1");
    assert!(s.recalc().done);
    boolean(&s.value("J1"), false);
    boolean(&s.value("J2"), true);
    s.put("A1", "=A1");
    assert!(s.recalc().done);
    assert_eq!(s.error("A1").kind, ErrorKind::Cycle);
    boolean(&s.value("J2"), false);
}
