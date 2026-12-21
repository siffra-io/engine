use super::recalc::Sheet;
use crate::same::same_value;
use crate::shapes::shaped;
use crate::*;

fn list(values: impl IntoIterator<Item = Value>) -> Value {
    List::from_slots(values.into_iter().map(Slot::new)).unwrap().into()
}

#[test]
fn scalar_handlers_only_evaluate_a_selected_fallback() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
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
    sheet.put("A1", "=IFERROR(7,TESTFAIL())");
    sheet.put("A2", "=IFNA(1/0,TESTFAIL())");
    sheet.put("A3", "=IFNA(NA(),TESTFAIL())");
    sheet.put("A4", "=IFERROR(7,A4)");
    sheet.put("A5", "=IFERROR(A4,8)");
    sheet.put("B1", "=IFERROR({1;2},TESTFAIL())");
    sheet.put("B2", "=IFNA({#DIV/0!;2},TESTFAIL())");
    assert!(sheet.recalc().done);

    assert_eq!(sheet.number("A1"), 7.0);
    assert_eq!(sheet.error("A2").kind, ErrorKind::Div0);
    assert!(matches!(sheet.answer("A3"), Err(EngineError::OutOfRange)));
    assert_eq!(sheet.error("A4").kind, ErrorKind::Cycle);
    assert_eq!(sheet.number("A5"), 8.0);
    assert!(matches!(sheet.value("B1"), Value::Array(a) if (a.rows(), a.columns()) == (2, 1)));
    assert!(matches!(sheet.value("B2"), Value::Array(a) if (a.rows(), a.columns()) == (2, 1)));
}

#[test]
fn scalar_selection_keeps_whole_values_and_respects_the_grid_boundary() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("B1", "=IFERROR(A1,9)");
    sheet.put("C1", "=IFNA(NA(),A1)");
    for input in [
        Value::Literal(Literal::Date(2.0)),
        Object::new().into(),
        Table::new(&["Price"]).unwrap().into(),
    ] {
        sheet.put_value("A1", input.clone());
        assert!(sheet.recalc().done);
        assert!(same_value(&sheet.value("B1"), &input));
        assert!(same_value(&sheet.value("C1"), &input));
    }
    let other = sheet.doc.add_block();
    sheet.doc.set_block_name(other, "Other").unwrap();
    sheet
        .doc
        .set_property(other, crate::document::DATA, Slot::new(Grid::new().into()))
        .unwrap();
    sheet.put("B1", "=IFERROR(Other.data,9)");
    sheet.put("C1", "=IFNA(NA(),Other.data)");
    assert!(sheet.recalc().done);
    assert!(matches!(sheet.answer("B1"), Err(EngineError::GridNotAllowed)));
    assert!(matches!(sheet.answer("C1"), Err(EngineError::GridNotAllowed)));
}

#[test]
fn list_fallback_preserves_input_size_and_item_error_origins() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    let original_error = Value::error_at(ErrorKind::Div0, &sheet.at("A4"));
    let fallback_error = Value::error_at(ErrorKind::Num, &sheet.at("B4"));
    sheet.put_value(
        "A1",
        list([
            Value::number(10.0),
            Value::error(ErrorKind::NotAvailable),
            Object::new().into(),
            original_error.clone(),
            Value::error(ErrorKind::NotAvailable),
        ]),
    );
    sheet.put_value(
        "B1",
        list([
            Value::number(100.0),
            Value::number(200.0),
            Value::number(300.0),
            fallback_error.clone(),
            Object::new().into(),
            Value::number(600.0),
        ]),
    );
    sheet.put("C1", "=IFERROR(A1,B1)");
    sheet.put("D1", "=IFNA(A1,B1)");
    assert!(sheet.recalc().done);

    for (cell, error) in [("C1", fallback_error), ("D1", original_error)] {
        let invalid = Value::error_at(ErrorKind::Value, &sheet.at(cell));
        let expected = list([
            Value::number(10.0),
            Value::number(200.0),
            invalid.clone(),
            error,
            invalid,
        ]);
        let actual = sheet.value(cell);
        assert!(same_value(&actual, &expected), "{cell}: {actual:?}");
    }
}

#[test]
fn a_list_keeps_its_kind_and_uses_one_column_of_an_array_fallback() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put_value("A1", list([Value::error(ErrorKind::NotAvailable), Value::number(12.0)]));
    sheet.put("C1", "=IFNA(A1,{1,2;3,4})");
    sheet.put_value("D1", list([Value::number(1.0), Value::number(12.0)]));
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("C1"), &sheet.value("D1")));
}

#[test]
fn error_handlers_read_explicit_spills_and_only_spill_their_result_on_request() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=SPILL({#N/A;7;#DIV/0!})");
    sheet.put("C1", "=IFERROR(A1#,8)");
    sheet.put("E1", "=SPILL(IFNA(A1#,8))");
    sheet.put("F1", "={8;7;8}");
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("C1"), &sheet.value("F1")));
    assert!(sheet.value("C2").is_empty());
    assert_eq!(sheet.number("E2"), 7.0);
    assert_eq!(sheet.error("E3").kind, ErrorKind::Div0);

    sheet.put("A2", "99");
    sheet.put("D1", "=IFNA(A1,8)");
    assert!(sheet.recalc().done);
    assert_eq!(sheet.number("C1"), 8.0);
    assert_eq!(sheet.error("D1").kind, ErrorKind::Spill);
    assert_eq!(sheet.error("E1").kind, ErrorKind::Ref);
}
