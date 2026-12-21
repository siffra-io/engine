use super::recalc::Sheet;
use crate::same::same_value;
use crate::shapes::shaped;
use crate::*;

fn sheet() -> Sheet {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet
}

#[test]
fn switch_skips_unused_cases_results_and_default() {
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
    sheet.put("A1", "=SWITCH(1,0,TESTFAIL(),1,7,TESTFAIL(),TESTFAIL(),TESTFAIL())");
    sheet.put("A2", "=SWITCH(1,TESTFAIL(),7,9)");
    sheet.put("A3", "=SWITCH(1,0,7,TESTFAIL())");
    sheet.put("A4", "=SWITCH({1,2},1,7,{1,0},TESTFAIL(),9)");
    sheet.put("A5", "=SWITCH({1;1},1,7,TESTFAIL(),TESTFAIL(),TESTFAIL())");
    sheet.put("A6", "=SWITCH({#REF!;#N/A},TESTFAIL(),TESTFAIL(),TESTFAIL())");
    sheet.put("A7", "=SWITCH(1,1,TESTFAIL(),9)");
    sheet.put("B4", "={7,9}");
    sheet.put("B5", "={7;7}");
    assert!(sheet.recalc().done);

    assert_eq!(sheet.number("A1"), 7.0);
    assert!(matches!(sheet.answer("A2"), Err(EngineError::OutOfRange)));
    assert!(matches!(sheet.answer("A3"), Err(EngineError::OutOfRange)));
    assert!(same_value(&sheet.value("A4"), &sheet.value("B4")));
    assert!(same_value(&sheet.value("A5"), &sheet.value("B5")));
    let Value::Array(errors) = sheet.value("A6") else {
        panic!("expected an Array")
    };
    assert_eq!((errors.rows(), errors.columns()), (2, 1));
    for (row, kind) in [ErrorKind::Ref, ErrorKind::NotAvailable].into_iter().enumerate() {
        assert_eq!(
            errors.get(row, 0).and_then(Slot::value).and_then(Value::error_kind),
            Some(kind)
        );
    }
    assert!(matches!(sheet.answer("A7"), Err(EngineError::OutOfRange)));
}

#[test]
fn switch_uses_grid_equality_and_preserves_whole_selected_values() {
    let mut sheet = sheet();
    let date = Value::Literal(Literal::Date(2.0));
    sheet.put_value("A1", date.clone());
    sheet.put_value("A2", date);
    let table: Value = Table::new(&["Price"]).unwrap().into();
    sheet.put_value("A3", table.clone());
    sheet.put("B1", "=SWITCH(A1,2,0,A2,A3,9)");
    sheet.put("B2", "=SWITCH(A3,1,7,9)");
    sheet.put("B3", "=SWITCH(1,A3,7,9)");
    sheet.put("B4", "=SWITCH(\"ΟΔΟΣ\",\"οδος\",7,9)");
    sheet.put("B5", "=SWITCH(A4,FALSE,7,9)");
    sheet.put("B6", "=SWITCH(1,1,,9)");
    assert!(sheet.recalc().done);

    assert!(same_value(&sheet.value("B1"), &table));
    assert_eq!(sheet.error("B2").kind, ErrorKind::Value);
    assert_eq!(sheet.error("B3").kind, ErrorKind::Value);
    assert_eq!(sheet.number("B4"), 7.0);
    assert_eq!(sheet.number("B5"), 7.0);
    assert!(sheet.value("B6").is_empty());
}

#[test]
fn switch_preserves_list_shape_and_error_metadata() {
    let mut sheet = sheet();
    let list = |values: Vec<Value>| -> Value { List::from_slots(values.into_iter().map(Slot::new)).unwrap().into() };
    let input_error = Value::error_at(ErrorKind::Div0, &sheet.at("A4"));
    let case_error = Value::error_at(ErrorKind::Num, &sheet.at("A5"));
    sheet.put_value(
        "A1",
        list(vec![
            Value::number(1.0),
            Value::number(2.0),
            input_error.clone(),
            Object::new().into(),
            Value::number(3.0),
        ]),
    );
    sheet.put_value(
        "A2",
        list(vec![
            Value::number(1.0),
            case_error.clone(),
            Value::number(0.0),
            Value::number(0.0),
        ]),
    );
    sheet.put("B1", "=SWITCH(A1,A2,7,9)");
    assert!(sheet.recalc().done);
    assert!(same_value(
        &sheet.value("B1"),
        &list(vec![
            Value::number(7.0),
            case_error,
            input_error,
            Value::error_at(ErrorKind::Value, &sheet.at("B1")),
            Value::error_at(ErrorKind::NotAvailable, &sheet.at("B1")),
        ])
    ));
}

#[test]
fn switch_reads_spills_and_aligns_an_array_default() {
    let mut sheet = sheet();
    sheet.put("A1", "=SPILL({1;2})");
    sheet.put("B1", "=SWITCH(A1#,1,7,{10,11})");
    sheet.put("C1", "=SPILL(SWITCH(A1#,1,7,{10,11}))");
    sheet.put("F1", "={7;10}");
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("B1"), &sheet.value("F1")));
    assert!(sheet.value("B2").is_empty());
    assert_eq!(sheet.number("C2"), 10.0);
    assert!(sheet.value("D2").is_empty());
}
