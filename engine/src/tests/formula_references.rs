//! R209: reference results, position and metadata through the byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r209_reference_results_survive_consumers_and_range_endpoints() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "2"), (1, 0, "3"), (2, 0, "5"), (0, 1, "7")]);
    let at = p.cell(b, 8, 8);
    for (f, want) in [
        ("=INDEX(A1:B3,2,1)", 3.),
        ("=SUM(A1:INDEX(A:A,3))", 10.),
        ("=LET(last,INDEX(A:A,3),SUM(A1:last))", 10.),
        ("=SUM(A1:LET(last,INDEX(A:A,3),last))", 10.),
        ("=SUM(A1:LAMBDA(x,x)(A3))", 10.),
        ("=ROW(INDEX(A1:B3,2,1))", 2.),
        ("=COLUMN(INDEX(A1:B3,2,2))", 2.),
        ("=ROWS(INDEX(A1:B3,0,1))", 3.),
        ("=COLUMNS(INDEX(A1:B3,1,0))", 2.),
        ("=AREAS(INDEX(A1:B3,2,1))", 1.),
        ("=SUM(INDEX(A1:B3,0,1))", 10.),
        ("=ROWS([1,2,3])", 3.),
        ("=COLUMNS({1,2;3,4})", 2.),
        ("=ROW()", 9.),
        ("=COLUMN()", 9.),
    ] {
        number(&evaluate(&mut p, &at, f), want);
    }
    assert!(matches!(
        evaluate(&mut p, &at, "=ISREF(INDEX(A1:B3,2,1))"),
        Value::Literal(Literal::Boolean(true))
    ));
    assert!(matches!(
        evaluate(&mut p, &at, "=ISREF(IF(TRUE,A1,B1))"),
        Value::Literal(Literal::Boolean(true))
    ));
    number(&evaluate(&mut p, &at, "=INDEX([10,20,30],2)"), 20.);
    assert!(matches!(evaluate(&mut p, &at, "=INDEX([10,20],0)"), Value::List(_)));
    assert!(matches!(
        evaluate(&mut p, &at, "=INDEX({1,2;3,4},0,2)"),
        Value::Array(_)
    ));
}

#[test]
fn r209_metadata_inspection_has_no_false_cycles_and_reacts_to_edits() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "=ROW(A1)"),
            (0, 1, "=COLUMN(B1)"),
            (0, 2, "=FORMULATEXT(C1)"),
            (0, 3, "=ISREF(INDEX(D1:D2,1))"),
            (1, 4, "=INDEX(E1:E2,1)"),
            (0, 4, "11"),
        ],
    );
    for (c, w) in [(0, 1.), (1, 2.), (4, 11.)] {
        let row = if c == 4 { 1 } else { 0 };
        number(&p.engine.document().result(&p.cell(b, row, c)).unwrap().value, w);
    }
    assert!(
        matches!(p.engine.document().result(&p.cell(b,0,2)).unwrap().value,Value::Literal(Literal::Text(t)) if &*t=="=FORMULATEXT(C1)")
    );
    let changes = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 4),
        value: Value::number(23.),
    }]);
    number(&p.engine.document().result(&p.cell(b, 1, 4)).unwrap().value, 23.);
    assert!(matches!(p.send(Request::Undo(changes.record)), Reply::Undo(Ok(_))));
    number(&p.engine.document().result(&p.cell(b, 1, 4)).unwrap().value, 11.);
}

#[test]
fn r209_address_formula_text_trim_and_errors_are_typed_and_contained() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(1, 1, "4"), (2, 2, "=SUM(1, 2)")]);
    let at = p.cell(b, 8, 8);
    for (f, w) in [
        ("=ADDRESS(1,2)", "$B$1"),
        ("=ADDRESS(3,2,4)", "B3"),
        ("=ADDRESS(1,1,1,TRUE,\"Sales by region\")", "'Sales by region'!$A$1"),
        ("=FORMULATEXT(C3)", "=SUM(1, 2)"),
    ] {
        assert!(
            matches!(evaluate(&mut p,&at,f),Value::Literal(Literal::Text(t)) if &*t==w),
            "{f}"
        );
    }
    for (f, w) in [
        ("=ROWS(TRIMRANGE(A1:D4))", 2.),
        ("=COLUMNS(TRIMRANGE(A1:D4))", 2.),
        ("=SUM(ROW(TRIMRANGE(A1:D4)))", 5.),
        ("=SUM(COLUMN(TRIMRANGE(A1:D4)))", 5.),
    ] {
        number(&evaluate(&mut p, &at, f), w);
    }
    for (f, k) in [
        ("=INDEX(A1:B3,4)", ErrorKind::Ref),
        ("=INDEX(A1:B3,[1])", ErrorKind::Value),
        ("=SUM(A1:INDEX(A1:A3,4))", ErrorKind::Ref),
        ("=SUM(INDEX(A1:A3,-1):A3)", ErrorKind::Ref),
        ("=SUM(A1:INDEX(A1:A3,1/0))", ErrorKind::Div0),
        ("=ADDRESS(1,1,1,FALSE)", ErrorKind::Value),
        ("=ADDRESS(TRUE,1)", ErrorKind::Value),
        ("=AREAS(3)", ErrorKind::Value),
        ("=FORMULATEXT(B2)", ErrorKind::NotAvailable),
        ("=TRIMRANGE(F1:F2)", ErrorKind::Ref),
    ] {
        assert_eq!(evaluate(&mut p, &at, f).error_kind(), Some(k), "{f}");
    }
}
