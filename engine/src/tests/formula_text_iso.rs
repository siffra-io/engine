//! R88: explicit conversions emit fixed, locale-free ISO text.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

#[test]
fn r88_explicit_text_conversion_serializes_temporal_values_without_a_timezone() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (value, expected) in [
        (Literal::Date(0.0), "1970-01-01"),
        (Literal::Date(-1.0), "1969-12-31"),
        (Literal::Date(11016.0), "2000-02-29"),
        (Literal::Date(20765.0), "2026-11-08"),
        (Literal::Time(45296789.0), "12:34:56.789"),
        (Literal::DateTime(-1.0), "1969-12-31T23:59:59.999"),
        (Literal::DateTime(0.5), "1970-01-01T00:00:00.0005"),
        (Literal::Duration(0.0), "PT0S"),
        (Literal::Duration(-1500.0), "-PT1.5S"),
        (Literal::Duration(90000000.0), "PT90000S"),
    ] {
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: Value::Literal(value),
        }]);
        for text in ["=VALUETOTEXT(A1)", "=ARRAYTOTEXT(A1)"] {
            assert!(
                matches!(evaluate(&mut p,&at,text),Value::Literal(Literal::Text(t))if t.as_ref()==expected),
                "{text}: {expected}"
            );
        }
        let strict = format!("\"{expected}\"");
        assert!(
            matches!(evaluate(&mut p,&at,"=VALUETOTEXT(A1,1)"),Value::Literal(Literal::Text(t))if t.as_ref()==strict)
        );
        assert_eq!(
            evaluate(&mut p, &at, "=CONCAT(A1)").error_kind(),
            Some(ErrorKind::Value)
        );
        assert_eq!(evaluate(&mut p, &at, "=LEN(A1)").error_kind(), Some(ErrorKind::Value));
    }
}
