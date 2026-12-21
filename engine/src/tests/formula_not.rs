use super::recalc::Sheet;
use crate::kinds::ErrorKind;
use crate::shapes::shaped;
use crate::value::{Literal, Value};
use crate::{Array, List, Object, Slot, Table};

#[test]
fn not_propagates_the_original_error() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=1/0");
    sheet.put("B1", "=NOT(A1)");
    sheet.recalc();
    let source = sheet.error("A1");
    let result = sheet.error("B1");
    assert_eq!(result.kind, ErrorKind::Div0);
    assert_eq!(result.origin, source.origin);
}

#[test]
fn not_maps_blank_range_elements_and_keeps_the_shape() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=FALSE");
    sheet.put("A3", "=TRUE");
    sheet.put("B1", "=NOT(A1:A3)");
    sheet.recalc();
    let Value::Array(result) = sheet.value("B1") else {
        panic!("NOT lost the range's array shape")
    };
    assert_eq!((result.rows(), result.columns()), (3, 1));
    for (row, expected) in [true, true, false].into_iter().enumerate() {
        assert!(
            matches!(result.get(row, 0).and_then(crate::slot::Slot::value), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
        );
    }
}

#[test]
fn f1_f2_not_replaces_nested_items_and_transforms_their_neighbors() {
    for list in [true, false] {
        let mut sheet = Sheet::new();
        sheet.functions = shaped();
        let origin = sheet.at("C4");
        let values = vec![
            Value::boolean(true),
            List::from_slots([Slot::new(Value::boolean(false))]).unwrap().into(),
            Array::from_rows(vec![vec![Slot::new(Value::number(0.0))]])
                .unwrap()
                .into(),
            Object::new().into(),
            Table::new(&["Flag"]).unwrap().into(),
            Value::Empty,
            Value::boolean(false),
            Value::error_at(ErrorKind::NotAvailable, &origin),
        ];
        let slots: Vec<_> = values.into_iter().map(Slot::new).collect();
        let input = if list {
            List::from_slots(slots).unwrap().into()
        } else {
            Array::from_rows(vec![slots[..4].to_vec(), slots[4..].to_vec()])
                .unwrap()
                .into()
        };
        sheet.put_value("A1", input);
        sheet.put("B1", "=NOT(A1)");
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
                (0..8).map(|index| array.get(index / 4, index % 4).unwrap()).collect()
            }
            other => panic!("NOT changed the outer container: {other:?}"),
        };
        assert!(matches!(
            slots[0].value(),
            Some(Value::Literal(Literal::Boolean(false)))
        ));
        for item in &slots[1..5] {
            assert_eq!(item.value().unwrap().error_kind(), Some(ErrorKind::Value));
        }
        for item in &slots[5..7] {
            assert!(matches!(item.value(), Some(Value::Literal(Literal::Boolean(true)))));
        }
        let Some(Value::Error(error)) = slots[7].value() else {
            panic!("NOT lost the input error")
        };
        assert_eq!(error.kind, ErrorKind::NotAvailable);
        assert_eq!(error.origin.as_ref(), Some(&origin));
    }
}

#[test]
fn f1_not_preserves_empty_containers_and_singleton_arrays() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", List::new().into());
    sheet.put_value("A2", Array::new(0, 3).unwrap().into());
    sheet.put("B1", "=NOT(A1)");
    sheet.put("B2", "=NOT(A2)");
    sheet.put("B3", "=NOT({FALSE})");
    sheet.recalc();
    assert!(matches!(sheet.value("B1"), Value::List(list) if list.is_empty()));
    assert!(matches!(sheet.value("B2"), Value::Array(array) if (array.rows(), array.columns()) == (0, 3)));
    let Value::Array(array) = sheet.value("B3") else {
        panic!("NOT collapsed a singleton array")
    };
    assert_eq!((array.rows(), array.columns()), (1, 1));
    assert!(matches!(
        array.get(0, 0).and_then(Slot::value),
        Some(Value::Literal(Literal::Boolean(true)))
    ));
}

#[test]
fn f1_not_allows_nested_function_calls_over_a_flat_list() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value(
        "A1",
        List::from_slots([true, false].map(|value| Slot::new(Value::boolean(value))))
            .unwrap()
            .into(),
    );
    sheet.put("B1", "=NOT(NOT(A1))");
    sheet.recalc();
    let Value::List(list) = sheet.value("B1") else {
        panic!("NOT lost the List")
    };
    for (index, expected) in [true, false].into_iter().enumerate() {
        assert!(
            matches!(list.get(index).and_then(Slot::value), Some(Value::Literal(Literal::Boolean(actual))) if *actual == expected)
        );
    }
}
