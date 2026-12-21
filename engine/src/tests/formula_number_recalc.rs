//! R80/R84/R112: new functions participate in edits, history and placement.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r112_grid91_recalculates_scalar_and_collection_dependencies_and_undo() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid(
        "Sheet",
        &[
            (0, 0, "6"),
            (1, 0, "10"),
            (0, 1, "=GCD(A1:A2)"),
            (1, 1, "=LCM(A1:A2)"),
            (2, 1, "=COMBIN(A1,2)"),
            (3, 1, "=DECIMAL(BASE(A1,16),16)"),
            (4, 1, "=ARABIC(ROMAN(A1))"),
            (5, 1, "=FACT(A1)"),
        ],
    );
    let at = page.cell(b, 0, 8);
    for (text, n) in [
        ("=B1", 2.0),
        ("=B2", 30.0),
        ("=B3", 15.0),
        ("=B4", 6.0),
        ("=B5", 6.0),
        ("=B6", 720.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    let edited = page.apply(vec![Operation::SetValue {
        at: page.cell(b, 0, 0),
        value: Value::number(5.0),
    }]);
    for (text, n) in [
        ("=B1", 5.0),
        ("=B2", 10.0),
        ("=B3", 10.0),
        ("=B4", 5.0),
        ("=B5", 5.0),
        ("=B6", 120.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    assert!(matches!(
        page.send(Request::Undo(edited.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut page, &at, "=B6"), 720.0);
    assert!(matches!(page.send(Request::Redo(edited.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut page, &at, "=B6"), 120.0);
}

#[test]
fn r84_grid91_list_and_array_results_stay_contained_until_explicit_spill() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid(
        "Sheet",
        &[
            (0, 0, "=FACT([3,4])"),
            (0, 2, "=SPILL(FACT([3,4]))"),
            (0, 4, "=BASE({15,16;17,18},16)"),
        ],
    );
    let at = page.cell(b, 0, 8);
    assert!(matches!(evaluate(&mut page,&at,"=A1"),Value::List(v)if v.len()==2));
    for text in ["=A2", "=B1", "=E2", "=F1"] {
        assert!(evaluate(&mut page, &at, text).is_empty(), "{text}");
    }
    number(&evaluate(&mut page, &at, "=C2"), 24.0);
    let Value::Array(result) = evaluate(&mut page, &at, "=E1") else {
        panic!("Array")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
    page.apply(vec![Operation::SetFormula {
        at: page.cell(b, 0, 2),
        text: "=SPILL(FACT([5]))".into(),
    }]);
    assert!(evaluate(&mut page, &at, "=C2").is_empty());
}
