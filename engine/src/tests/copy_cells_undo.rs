//! Undo of a line shift over formulas that `copy_cells` placed.
//! Every case goes through the byte API.

use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::lines::Axis;
use crate::*;

fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
        other => panic!("cell info: {other:?}"),
    }
}

#[test]
fn r104_undo_of_a_row_insert_restores_a_copied_formula() {
    let mut page = Page::new();
    let beta = page.grid("Beta", &[(0, 0, "1"), (5, 1, "1"), (3, 1, "=TESTSUM($A$2:C3)*2")]);
    page.apply(vec![Operation::CopyCells {
        from: beta,
        rows: (3, 5),
        columns: (1, 1),
        to: beta,
        at: (1, 4),
    }]);
    let e2 = page.cell(beta, 1, 4);
    assert_eq!(text(&mut page, &e2), "=TESTSUM($A$2:F1)*2");
    let before = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![Operation::InsertLines {
        block: beta,
        axis: Axis::Rows,
        at: 1,
        count: 3,
    }]);
    let e5 = page.cell(beta, 4, 4);
    assert_eq!(text(&mut page, &e5), "=TESTSUM($A$5:F1)*2");
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(text(&mut page, &e2), "=TESTSUM($A$2:F1)*2");
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert!(matches!(
        page.send(Request::Redo(changes.record.clone())),
        Reply::Redo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
}

/// Copies B4 (`=TESTSUM($A$2:C3)*2` style formulas) to `at`, and answers the
/// copied cell.
fn copied(page: &mut Page, beta: BlockId, from: (u32, u32), at: (u32, u32)) -> Address {
    page.apply(vec![Operation::CopyCells {
        from: beta,
        rows: (from.0, from.0),
        columns: (from.1, from.1),
        to: beta,
        at,
    }]);
    page.cell(beta, at.0, at.1)
}

#[test]
fn r42_a_crossed_range_partly_deleted_keeps_its_other_end_and_undo_restores_it() {
    let mut page = Page::new();
    // B9 reads $A$6:C8; copied to E3 it reads $A$6:F2, rows 6 to 2,
    // crossed.
    let beta = page.grid("Beta", &[(8, 1, "=TESTSUM($A$6:C8)")]);
    let e3 = copied(&mut page, beta, (8, 1), (2, 4));
    assert_eq!(text(&mut page, &e3), "=TESTSUM($A$6:F2)");
    let before = fingerprint(page.engine.document_mut());
    // Rows 5 to 6 go: the $A$6 end is deleted, so the range ends at row 4.
    let changes = page.apply(vec![Operation::DeleteLines {
        block: beta,
        axis: Axis::Rows,
        at: 4,
        count: 2,
    }]);
    assert_eq!(text(&mut page, &e3), "=TESTSUM($A$4:F2)");
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(text(&mut page, &e3), "=TESTSUM($A$6:F2)");
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert!(matches!(
        page.send(Request::Redo(changes.record.clone())),
        Reply::Redo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
}

#[test]
fn r104_undo_of_a_column_insert_restores_a_crossed_copied_range() {
    let mut page = Page::new();
    // F1 reads $D$1:E2; copied to C5 it reads $D$5:B6, columns D to B,
    // crossed.
    let beta = page.grid("Beta", &[(0, 5, "=TESTSUM($D$1:E2)")]);
    let c5 = copied(&mut page, beta, (0, 5), (4, 2));
    assert_eq!(text(&mut page, &c5), "=TESTSUM($D$1:B6)");
    let before = fingerprint(page.engine.document_mut());
    let printed = text(&mut page, &c5);
    let changes = page.apply(vec![Operation::InsertLines {
        block: beta,
        axis: Axis::Columns,
        at: 2,
        count: 2,
    }]);
    let e5 = page.cell(beta, 4, 4);
    // Columns C and D come in: the $D end moves to F, the B end stays.
    assert_eq!(text(&mut page, &e5), "=TESTSUM($F$1:B6)");
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(text(&mut page, &c5), printed);
    assert_eq!(fingerprint(page.engine.document_mut()), before);
}
