//! R84/R85/R142/R112: real array functions through edits, spills and history.

use super::wire::Page;
use crate::*;

fn value(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}
fn number(page: &mut Page, at: &Address, text: &str, expected: f64) {
    let result = value(page, at, text);
    assert!(
        matches!(result,Value::Literal(Literal::Number(n)) if n==expected),
        "{text}: {result:?}"
    );
}

#[test]
fn r112_filter_recalculates_contained_and_explicit_spill_results_with_undo_and_blockers() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (2, 0, "3"),
            (0, 1, "=TRUE"),
            (1, 1, "=FALSE"),
            (2, 1, "=TRUE"),
            (0, 2, "=FILTER(A1:A3,B1:B3)"),
            (0, 4, "=SPILL(C1)"),
            (0, 6, "=SUM(E1#)"),
        ],
    );
    let at = page.cell(block, 0, 9);
    number(&mut page, &at, "=E2", 3.0);
    number(&mut page, &at, "=G1", 4.0);
    for reference in ["=C2", "=C3", "=E3"] {
        assert!(value(&mut page, &at, reference).is_empty());
    }
    let change = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 1),
        value: Value::boolean(true),
    }]);
    number(&mut page, &at, "=E2", 2.0);
    number(&mut page, &at, "=E3", 3.0);
    number(&mut page, &at, "=G1", 6.0);
    assert!(matches!(
        page.send(Request::Undo(change.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&mut page, &at, "=G1", 4.0);
    assert!(value(&mut page, &at, "=E3").is_empty());
    assert!(matches!(page.send(Request::Redo(change.record)), Reply::Redo(Ok(_))));
    let blocker = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 4),
        value: Value::number(99.0),
    }]);
    assert_eq!(value(&mut page, &at, "=E1").error_kind(), Some(ErrorKind::Spill));
    assert_eq!(value(&mut page, &at, "=E1#").error_kind(), Some(ErrorKind::Ref));
    assert!(value(&mut page, &at, "=E3").is_empty());
    number(&mut page, &at, "=E2", 99.0);
    assert!(matches!(
        page.send(Request::Undo(blocker.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&mut page, &at, "=G1", 6.0);
    assert!(matches!(page.send(Request::Redo(blocker.record)), Reply::Redo(Ok(_))));
    assert_eq!(value(&mut page, &at, "=E1").error_kind(), Some(ErrorKind::Spill));
}

#[test]
fn r84_sequence_slicing_transposition_and_operators_recalculate_without_implicit_placement() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "3"),
            (0, 2, "=TRANSPOSE(TAKE(SEQUENCE(A1),2))"),
            (2, 2, "=SPILL(C1+{10,20})"),
            (4, 2, "=SUM(SPILL(SEQUENCE(2)))"),
        ],
    );
    let at = page.cell(block, 0, 9);
    assert!(value(&mut page, &at, "=D1").is_empty());
    number(&mut page, &at, "=D3", 22.0);
    number(&mut page, &at, "=C5", 3.0);
    assert!(value(&mut page, &at, "=C6").is_empty());
    let change = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(1.0),
    }]);
    number(&mut page, &at, "=D3", 21.0);
    assert!(matches!(page.send(Request::Undo(change.record)), Reply::Undo(Ok(_))));
    number(&mut page, &at, "=D3", 22.0);
}

#[test]
fn r142_real_sequence_spills_preserve_the_existing_self_feeding_cycle_rule() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(1, 1, "=SPILL(SEQUENCE(B3+2))")]);
    let at = page.cell(block, 0, 9);
    assert_eq!(value(&mut page, &at, "=B2").error_kind(), Some(ErrorKind::Cycle));
    assert_eq!(value(&mut page, &at, "=B2#").error_kind(), Some(ErrorKind::Ref));
    assert!(value(&mut page, &at, "=B3").is_empty());
    let change = page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 1, 1),
        text: "=SPILL(SEQUENCE(2))".into(),
    }]);
    number(&mut page, &at, "=B3", 2.0);
    assert!(matches!(page.send(Request::Undo(change.record)), Reply::Undo(Ok(_))));
    assert_eq!(value(&mut page, &at, "=B2").error_kind(), Some(ErrorKind::Cycle));
}
