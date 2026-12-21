use super::{PushRow, recalc::Sheet};
use crate::same::same_value;
use crate::shapes::shaped;
use crate::*;

fn sheet() -> Sheet {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet
}

#[test]
fn and_reads_later_arguments_and_keeps_the_first_condition_error() {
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
    sheet.put("A1", "=AND(FALSE,TESTFAIL())");
    sheet.put("A2", "=AND(FALSE,1/0)");
    sheet.put("A3", "=AND(FALSE,1,NA())");
    sheet.put("B1", "=FALSE");
    sheet.put("C1", "=NA()");
    sheet.put("B2", "=1/0");
    sheet.put("D1", "=AND(B1:C2)");
    assert!(sheet.recalc().done);

    assert!(matches!(sheet.answer("A1"), Err(EngineError::OutOfRange)));
    assert_eq!(sheet.error("A2").kind, ErrorKind::Div0);
    assert_eq!(sheet.error("A3").kind, ErrorKind::Value);
    assert!(same_value(&sheet.value("D1"), &sheet.value("C1")));
}

#[test]
fn and_reduces_lists_once_and_rejects_grid_only_nonconditions() {
    let mut sheet = sheet();
    let list = |values: Vec<Value>| -> Value { List::from_slots(values.into_iter().map(Slot::new)).unwrap().into() };
    sheet.put_value("A1", list(vec![Value::boolean(true), Value::Empty]));
    sheet.put_value("A2", list(vec![Value::boolean(true), list(vec![Value::boolean(true)])]));
    sheet.put_value("A3", List::new().into());
    sheet.put_value("A4", Array::new(0, 1).unwrap().into());
    sheet.put_value("A5", Value::Literal(Literal::Date(2.0)));
    sheet.put_value("A6", Object::new().into());
    for row in 1..=6 {
        sheet.put(&format!("B{row}"), &format!("=AND(A{row})"));
    }
    sheet.put("B7", "=AND(A3,A4,TRUE)");
    assert!(sheet.recalc().done);

    assert!(same_value(&sheet.value("B1"), &Value::boolean(false)));
    for row in 2..=6 {
        assert_eq!(sheet.error(&format!("B{row}")).kind, ErrorKind::Value);
    }
    assert!(same_value(&sheet.value("B7"), &Value::boolean(true)));
}

#[test]
fn and_reduces_a_table_column_and_an_explicit_spill() {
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
    sheet.put("A1", "=SPILL({TRUE;FALSE})");
    sheet.put("B1", "=AND(Orders[Flag])");
    sheet.put("B2", "=AND(A1#)");
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("B1"), &Value::boolean(false)));
    assert!(same_value(&sheet.value("B2"), &Value::boolean(false)));
}
