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
fn ifs_reads_only_conditions_and_results_needed_to_select() {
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
    sheet.put("A1", "=IFS(FALSE,TESTFAIL(),TRUE,9,TESTFAIL(),TESTFAIL())");
    sheet.put("A2", "=IFS(NA(),TESTFAIL(),TESTFAIL(),TESTFAIL())");
    sheet.put("A3", "=IFS(FALSE,0,TESTFAIL(),9)");
    sheet.put("A4", "=IFS(TRUE,TESTFAIL())");
    sheet.put(
        "A5",
        "=IFS({TRUE,FALSE},7,{TRUE,FALSE},TESTFAIL(),TRUE,9,TESTFAIL(),TESTFAIL())",
    );
    sheet.put("A6", "=IFS({TRUE;TRUE},7,TESTFAIL(),{1,2,3})");
    sheet.put("A7", "=IFS(TESTFAIL(),9,TRUE)");
    sheet.put("A8", "=IFS({FALSE;FALSE},TESTFAIL(),FALSE,TESTFAIL())");
    sheet.put("B5", "={7,9}");
    sheet.put("B6", "={7;7}");
    assert!(sheet.recalc().done);

    assert_eq!(sheet.number("A1"), 9.0);
    assert_eq!(sheet.error("A2").kind, ErrorKind::NotAvailable);
    assert!(matches!(sheet.answer("A3"), Err(EngineError::OutOfRange)));
    assert!(matches!(sheet.answer("A4"), Err(EngineError::OutOfRange)));
    assert!(same_value(&sheet.value("A5"), &sheet.value("B5")));
    assert!(same_value(&sheet.value("A6"), &sheet.value("B6")));
    assert_eq!(sheet.error("A7").kind, ErrorKind::Value);
    let Value::Array(no_match) = sheet.value("A8") else {
        panic!("expected an Array")
    };
    assert_eq!((no_match.rows(), no_match.columns()), (2, 1));
    for row in 0..2 {
        assert_eq!(
            no_match.get(row, 0).and_then(Slot::value).and_then(Value::error_kind),
            Some(ErrorKind::NotAvailable)
        );
    }
}

#[test]
fn ifs_preserves_whole_selected_values_and_rejects_them_as_conditions() {
    let mut sheet = sheet();
    sheet.put("B1", "=IFS(TRUE,A1,FALSE,9)");
    sheet.put("C1", "=IFS(A1,7,TRUE,9)");
    for value in [
        Value::Literal(Literal::Date(2.0)),
        Object::new().into(),
        Table::new(&["Price"]).unwrap().into(),
    ] {
        sheet.put_value("A1", value.clone());
        assert!(sheet.recalc().done);
        assert!(same_value(&sheet.value("B1"), &value));
        assert_eq!(sheet.error("C1").kind, ErrorKind::Value);
    }
    sheet.put("C2", "=IFS(TRUE,,TRUE,9)");
    sheet.put("C3", "=IFS(,7,TRUE,9)");
    assert!(sheet.recalc().done);
    assert!(sheet.value("C2").is_empty());
    assert_eq!(sheet.number("C3"), 9.0);
}

#[test]
fn ifs_keeps_list_positions_and_passes_errors_through() {
    let mut sheet = sheet();
    let list = |values: Vec<Value>| -> Value { List::from_slots(values.into_iter().map(Slot::new)).unwrap().into() };
    let incoming = Value::error_at(ErrorKind::Div0, &sheet.at("A5"));
    sheet.put_value(
        "A1",
        list(vec![
            Value::boolean(true),
            Value::Empty,
            incoming.clone(),
            Object::new().into(),
        ]),
    );
    sheet.put_value("A2", list(vec![Value::number(7.0), Object::new().into()]));
    sheet.put_value("A3", list(vec![Value::Empty, Value::number(9.0)]));
    sheet.put("B1", "=IFS(A1,A2,TRUE,A3)");
    assert!(sheet.recalc().done);
    assert!(same_value(
        &sheet.value("B1"),
        &list(vec![
            Value::number(7.0),
            Value::number(9.0),
            incoming,
            Value::error_at(ErrorKind::Value, &sheet.at("B1")),
        ])
    ));
}

#[test]
fn ifs_reads_a_spill_and_repeats_singletons_on_each_axis() {
    let mut sheet = sheet();
    sheet.put("A1", "=SPILL({TRUE;FALSE})");
    sheet.put("B1", "=IFS(A1#,7,{TRUE,FALSE,TRUE},9,TRUE,3)");
    sheet.put("C1", "=SPILL(IFS(A1#,7,{TRUE,FALSE,TRUE},9,TRUE,3))");
    sheet.put("F1", "={7;9}");
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("B1"), &sheet.value("F1")));
    assert!(sheet.value("B2").is_empty());
    assert_eq!(sheet.number("C2"), 9.0);
    assert!(sheet.value("D2").is_empty());
}

#[test]
fn r163_list_selectors_are_not_subject_to_array_size_limits() {
    let mut sheet = sheet();
    let count = 1_048_577;
    let input = List::from_slots((0..count).map(|_| Slot::new(Value::boolean(true)))).unwrap();
    sheet.put_value("A1", input.into());
    sheet.put("B1", "=IFS(A1,1)");
    sheet.put("C1", "=SWITCH(A1,TRUE,1,0)");
    assert!(sheet.recalc().done);
    for cell in ["B1", "C1"] {
        let Value::List(items) = sheet.value(cell) else {
            panic!("{cell}: List selector rejected or changed kind")
        };
        assert_eq!(items.len(), count);
        for index in [0, count - 1] {
            assert!(matches!(
                items.get(index).and_then(Slot::value),
                Some(Value::Literal(Literal::Number(1.0)))
            ));
        }
    }
}
