//! A block that goes away takes its own formulas out of the graph
//! while it is still there. Found by the undo fuzz (seed 692): a formula in
//! the removed block that read the block itself left its filing behind, the
//! run counted it as a waiting reader, took the run for a full calculation,
//! and did not wake the readers of a result that changed.

use super::copy_block::{number, same_as_fresh};
use super::wire::Page;
use crate::*;

/// Beta reads itself in D3; Alpha reads Beta in B4 and sums over B4 in A6.
fn books() -> (Page, BlockId, BlockId) {
    let mut page = Page::new();
    let beta = page.grid("Beta", &[(2, 3, "=Beta!A1&\"x\"")]);
    let alpha = page.grid(
        "Alpha",
        &[
            (3, 0, "7"),
            (1, 1, "3"),
            (3, 1, "=Beta!A1&\"x\""),
            (5, 0, "=TESTSUM(A1:B4)"),
        ],
    );
    let total = page.cell(alpha, 5, 0);
    assert_eq!(number(&page, &total), 10.0);
    same_as_fresh(&mut page);
    (page, beta, alpha)
}

fn is_ref_error(page: &Page, at: &Address) -> bool {
    matches!(
        page.engine.document().result(at).map(|result| result.value),
        Ok(Value::Error(error)) if error.kind == ErrorKind::Ref
    )
}

#[test]
fn removing_a_block_that_reads_itself_wakes_what_reads_its_readers() {
    let (mut page, beta, alpha) = books();
    let changes = page.apply(vec![Operation::RemoveBlock { block: beta }]);
    // B4 lost what it read, and A6, which sums over B4, follows it.
    let (reader, total) = (page.cell(alpha, 3, 1), page.cell(alpha, 5, 0));
    assert!(is_ref_error(&page, &reader));
    assert!(is_ref_error(&page, &total));
    same_as_fresh(&mut page);
    // Undo brings the block and both results back.
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(number(&page, &total), 10.0);
    same_as_fresh(&mut page);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert!(is_ref_error(&page, &total));
    same_as_fresh(&mut page);
}

/// The neighbouring case was already right: the block stays, so the
/// formula's filing is found again.
#[test]
fn replacing_a_grid_that_reads_itself() {
    let (mut page, beta, _) = books();
    let data = page.cell(beta, 0, 0).path[0];
    page.apply(vec![Operation::SetProperty {
        at: Address::block(beta).then(data),
        slot: Slot::new(Value::number(5.0)),
    }]);
    same_as_fresh(&mut page);
}
