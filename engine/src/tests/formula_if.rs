use super::PushRow;
use super::recalc::Sheet;
use crate::same::same_value;
use crate::shapes::shaped;
use crate::*;

fn sheet() -> Sheet {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet
}

fn list(values: impl IntoIterator<Item = Value>) -> Value {
    List::from_slots(values.into_iter().map(Slot::new)).unwrap().into()
}

#[test]
fn if_skips_unneeded_branch_expressions() {
    let mut sheet = sheet();
    sheet
        .functions
        .define(
            "TESTFAIL",
            Definition {
                max: Some(0),
                body: Some(|_| Err(EngineError::OutOfRange)),
                ..Definition::default()
            },
        )
        .unwrap();
    sheet.put("A1", "=IF(TRUE,7,TESTFAIL())");
    sheet.put("A2", "=IF(FALSE,TESTFAIL(),9)");
    sheet.put("A3", "=IF(NA(),TESTFAIL(),TESTFAIL())");
    sheet.put("A4", "=IF(TRUE,TESTFAIL(),9)");
    sheet.put("A5", "=IF({TRUE;TRUE},7,TESTFAIL())");
    sheet.put("A6", "=IF({FALSE;FALSE},TESTFAIL(),9)");
    sheet.put("A7", "=IF({#N/A;#DIV/0!},TESTFAIL(),TESTFAIL())");
    sheet.put("A8", "=IF({TRUE;FALSE},7,TESTFAIL())");
    sheet.put_value("B1", Array::new(0, 2).unwrap().into());
    sheet.put("A9", "=IF(B1,TESTFAIL(),TESTFAIL())");
    sheet.put("A10", "=IF({TRUE;TRUE},7,{1,2,3})");
    sheet.put("C1", "={7;7}");
    sheet.put("C2", "={9;9}");
    assert!(sheet.recalc().done);

    assert_eq!(sheet.number("A1"), 7.0);
    assert_eq!(sheet.number("A2"), 9.0);
    assert_eq!(sheet.error("A3").kind, ErrorKind::NotAvailable);
    assert!(matches!(sheet.answer("A4"), Err(EngineError::OutOfRange)));
    assert!(same_value(&sheet.value("A5"), &sheet.value("C1")));
    assert!(same_value(&sheet.value("A6"), &sheet.value("C2")));
    assert!(matches!(
        sheet.value("A7"),
        Value::Array(array)
            if array.get(0, 0).and_then(Slot::value).and_then(Value::error_kind)
                == Some(ErrorKind::NotAvailable)
            && array.get(1, 0).and_then(Slot::value).and_then(Value::error_kind)
                == Some(ErrorKind::Div0)
    ));
    assert!(matches!(sheet.answer("A8"), Err(EngineError::OutOfRange)));
    assert!(same_value(&sheet.value("A9"), &sheet.value("B1")));
    assert!(same_value(&sheet.value("A10"), &sheet.value("C1")));
}

#[test]
fn a_mixed_test_selects_from_both_branches_and_aligns_the_results() {
    let mut sheet = sheet();
    sheet.put("A1", "=IF({TRUE,FALSE},{1;2;3},{11;12})");
    sheet.put("A2", "={1,11;2,12;3,#N/A}");
    assert!(sheet.recalc().done);

    let Value::Array(actual) = sheet.value("A1") else {
        panic!("expected aligned Array");
    };
    let Value::Array(expected) = sheet.value("A2") else {
        panic!("expected comparison Array");
    };
    assert_eq!((actual.rows(), actual.columns()), (3, 2));
    for row in 0..3 {
        for column in 0..2 {
            let value = actual.get(row, column).and_then(Slot::value).unwrap();
            let expected = expected.get(row, column).and_then(Slot::value).unwrap();
            if expected.error_kind().is_some() {
                assert_eq!(value.error_kind(), expected.error_kind());
            } else {
                assert!(same_value(value, expected));
            }
        }
    }
}

#[test]
fn list_selection_keeps_positions_and_error_sources() {
    let mut sheet = sheet();
    let original_error = Value::error_at(ErrorKind::Div0, &sheet.at("B4"));
    let selected_error = Value::error_at(ErrorKind::Num, &sheet.at("C4"));
    sheet.put_value(
        "A1",
        list([
            Value::boolean(true),
            Value::Empty,
            Value::number(1.0),
            Object::new().into(),
            original_error.clone(),
            Value::boolean(true),
            Value::boolean(false),
        ]),
    );
    sheet.put_value(
        "B1",
        list([
            Value::number(7.0),
            Object::new().into(),
            Value::Empty,
            Value::Empty,
            Value::Empty,
            selected_error.clone(),
            Value::Empty,
        ]),
    );
    sheet.put_value(
        "C1",
        list([
            Object::new().into(),
            Value::number(9.0),
            Value::Empty,
            Value::Empty,
            Value::Empty,
            Value::Empty,
            Object::new().into(),
        ]),
    );
    sheet.put("D1", "=IF(A1,B1,C1)");
    assert!(sheet.recalc().done);

    let invalid = Value::error_at(ErrorKind::Value, &sheet.at("D1"));
    assert!(same_value(
        &sheet.value("D1"),
        &list([
            Value::number(7.0),
            Value::number(9.0),
            invalid.clone(),
            invalid.clone(),
            original_error,
            selected_error,
            invalid,
        ])
    ));
}

#[test]
fn scalar_if_preserves_selected_types_and_distinguishes_omissions() {
    let mut sheet = sheet();
    sheet.put("B1", "=IF(TRUE,A1,9)");
    sheet.put("C1", "=IF(A1,7,9)");
    sheet.put("D1", "=IF(FALSE,7)");
    sheet.put("D2", "=IF(TRUE,,9)");
    sheet.put("D3", "=IF(FALSE,7,)");
    sheet.put("D4", "=IF(TRUE)");
    sheet.put("D5", "=IF(,7,9)");
    for input in [
        Value::Literal(Literal::Date(2.0)),
        Object::new().into(),
        Table::new(&["Price"]).unwrap().into(),
        list([Object::new().into()]),
    ] {
        sheet.put_value("A1", input.clone());
        assert!(sheet.recalc().done);
        assert!(same_value(&sheet.value("B1"), &input));
        if !matches!(input, Value::List(_)) {
            assert_eq!(sheet.error("C1").kind, ErrorKind::Value);
        }
    }
    assert!(same_value(&sheet.value("D1"), &Value::boolean(false)));
    assert!(sheet.value("D2").is_empty());
    assert!(sheet.value("D3").is_empty());
    assert!(same_value(&sheet.value("D4"), &Value::boolean(true)));
    assert_eq!(sheet.number("D5"), 9.0);
}

#[test]
fn if_can_read_and_return_explicit_spills_and_follows_graph_rules() {
    let mut sheet = sheet();
    sheet.put("A1", "=SPILL({TRUE;FALSE})");
    sheet.put("B1", "=IF(A1#,7,9)");
    sheet.put("C1", "=SPILL(IF(A1#,7,9))");
    sheet.put("D1", "={7;9}");
    sheet.put("E1", "=IF(TRUE,1,E1)");
    sheet.put("F1", "=TRUE");
    sheet.put("F2", "7");
    sheet.put("F3", "9");
    sheet.put("G1", "=IF(F1,F2,F3)");
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("B1"), &sheet.value("D1")));
    assert!(sheet.value("B2").is_empty());
    assert_eq!(sheet.number("C2"), 9.0);
    assert_eq!(sheet.error("E1").kind, ErrorKind::Cycle);

    sheet.put("F3", "10");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.number("G1"), 7.0);
    sheet.put("F1", "=FALSE");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.number("G1"), 10.0);

    sheet.put("A2", "99");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.error("A1").kind, ErrorKind::Spill);
    assert_eq!(sheet.error("B1").kind, ErrorKind::Ref);
}

#[test]
fn if_selects_for_each_row_of_a_table_column() {
    let mut sheet = sheet();
    let orders = sheet.doc.add_block();
    sheet.doc.set_block_name(orders, "Orders").unwrap();
    let mut table = Table::new(&["Flag"]).unwrap();
    for flag in [true, false, true, true, false] {
        table.push_row(vec![Slot::new(Value::boolean(flag))]).unwrap();
    }
    sheet
        .doc
        .set_property(orders, crate::document::DATA, Slot::new(table.into()))
        .unwrap();
    sheet.put("A1", "=IF(Orders[Flag],1,0)");
    sheet.put("B1", "={1;0;1;1;0}");
    assert!(sheet.recalc().done);
    assert!(
        same_value(&sheet.value("A1"), &sheet.value("B1")),
        "{:?}",
        sheet.value("A1")
    );
}
