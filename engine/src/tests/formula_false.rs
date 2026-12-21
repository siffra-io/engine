use super::recalc::Sheet;
use crate::shapes::shaped;
use crate::value::{Literal, Value};

#[test]
fn false_returns_a_scalar_boolean_and_composes_with_not() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=FALSE()");
    sheet.put("A2", "=false()");
    sheet.put("A3", "=NOT(FALSE())");
    sheet.put("A4", "=FALSE()=FALSE");
    assert!(sheet.recalc().done);
    for (at, expected) in [("A1", false), ("A2", false), ("A3", true), ("A4", true)] {
        assert!(matches!(sheet.value(at), Value::Literal(Literal::Boolean(actual)) if actual == expected));
    }
}
