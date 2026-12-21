//! R80/R84/R112: text dependencies, history and explicit placement.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

#[test]
fn r112_text_changes_recalculate_and_restore_with_undo_and_redo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "red,blue"),
            (0, 1, "=UPPER(A1)"),
            (0, 2, "=TEXTSPLIT(A1,\",\")"),
            (0, 4, "=SPILL(TEXTSPLIT(A1,\",\"))"),
        ],
    );
    let at = p.cell(b, 0, 8);
    assert!(matches!(evaluate(&mut p,&at,"=C1"),Value::List(v)if v.len()==2));
    assert!(evaluate(&mut p, &at, "=C2").is_empty());
    assert!(matches!(evaluate(&mut p,&at,"=E2"),Value::Literal(Literal::Text(t))if t.as_ref()=="blue"));
    let edit = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::text("green"),
    }]);
    assert!(evaluate(&mut p, &at, "=E2").is_empty());
    assert!(matches!(evaluate(&mut p,&at,"=B1"),Value::Literal(Literal::Text(t))if t.as_ref()=="GREEN"));
    assert!(matches!(p.send(Request::Undo(edit.record.clone())), Reply::Undo(Ok(_))));
    assert!(matches!(evaluate(&mut p,&at,"=E2"),Value::Literal(Literal::Text(t))if t.as_ref()=="blue"));
    assert!(matches!(p.send(Request::Redo(edit.record)), Reply::Redo(Ok(_))));
    assert!(evaluate(&mut p, &at, "=E2").is_empty());
}
