//! R206/R84/R100: typed dates, holiday dependencies, explicit spills and undo.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r206_date_ranges_and_holidays_recalculate_through_undo_and_explicit_spill() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "=DATE(2024,1,1)"),
            (1, 0, "=DATE(2025,1,1)"),
            (0, 1, "=DATE(2024,1,2)"),
            (0, 2, "=YEAR(A1:A2)"),
            (0, 4, "=SPILL(C1)"),
            (0, 6, "=NETWORKDAYS(A1,DATE(2024,1,5),B1:B2)"),
            (1, 6, "=DAY(WORKDAY(A1,1,B1:B2))"),
        ],
    );
    let at = page.cell(block, 0, 9);
    assert!(evaluate(&mut page, &at, "=C2").is_empty());
    number(&evaluate(&mut page, &at, "=SUM(TAKE(E1,1))"), 2024.0);
    number(&evaluate(&mut page, &at, "=E2"), 2025.0);
    number(&evaluate(&mut page, &at, "=G1"), 4.0);
    number(&evaluate(&mut page, &at, "=G2"), 3.0);
    let changes = page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 1),
        text: "=DATE(2024,1,6)".into(),
    }]);
    number(&evaluate(&mut page, &at, "=G1"), 5.0);
    number(&evaluate(&mut page, &at, "=G2"), 2.0);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut page, &at, "=G1"), 4.0);
    number(&evaluate(&mut page, &at, "=G2"), 3.0);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut page, &at, "=G1"), 5.0);
}
