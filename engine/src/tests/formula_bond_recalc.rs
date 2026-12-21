//! R214/R84/R100: bond dependencies, Date spills and full undo/redo through bytes.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r214_bond_ranges_recalculate_dates_and_stay_contained_until_explicit_spill() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid(
        "Sheet",
        &[
            (0, 0, "=DATE(2024,1,1)"),
            (1, 0, "=DATE(2024,7,1)"),
            (0, 1, "=DATE(2026,1,1)"),
            (0, 2, "=COUPNUM(A1:A2,B1,2)"),
            (0, 4, "=SPILL(C1)"),
            (0, 6, "=SPILL(COUPNCD(A1:A2,B1,2))"),
        ],
    );
    let at = page.cell(b, 0, 9);
    assert!(evaluate(&mut page, &at, "=C2").is_empty());
    number(&evaluate(&mut page, &at, "=SUM(TAKE(E1,1))"), 4.0);
    number(&evaluate(&mut page, &at, "=E2"), 3.0);
    assert!(matches!(
        evaluate(&mut page, &at, "=G2"),
        Value::Literal(Literal::Date(_))
    ));
    let changes = page.apply(vec![Operation::SetFormula {
        at: page.cell(b, 0, 1),
        text: "=DATE(2027,1,1)".into(),
    }]);
    number(&evaluate(&mut page, &at, "=E2"), 5.0);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut page, &at, "=E2"), 3.0);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut page, &at, "=E2"), 5.0);
    page.apply(vec![Operation::SetFormula {
        at: page.cell(b, 0, 1),
        text: "=DATE(2024,1,1)".into(),
    }]);
    assert_eq!(evaluate(&mut page, &at, "=E2").error_kind(), Some(ErrorKind::Num));
}
