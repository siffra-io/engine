//! R142: a spill whose formula reads a cell its spill would
//! change, directly or through other cells, is a loop: `#CYCLE!` on its
//! cell, and nothing spills, whatever the order of calculation. Every case
//! goes through the byte API.

use super::wire::Page;
use crate::*;

fn shown(page: &Page, at: &Address) -> String {
    match page.engine.document().result(at) {
        Ok(computed) => format!("{:?}", computed.value),
        Err(error) => format!("{error:?}"),
    }
}

fn is_cycle(page: &Page, at: &Address) -> bool {
    shown(page, at).starts_with("Error(ErrorValue { kind: Cycle")
}

fn info(page: &mut Page, at: &Address) -> crate::wire::answer::CellInfo {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info,
        other => panic!("cell info: {other:?}"),
    }
}

fn put(page: &mut Page, at: &Address, text: &str) -> Changes {
    page.apply(vec![if text.starts_with('=') {
        Operation::SetFormula {
            at: at.clone(),
            text: text.into(),
        }
    } else if text.is_empty() {
        Operation::SetValue {
            at: at.clone(),
            value: Value::Empty,
        }
    } else {
        Operation::SetValue {
            at: at.clone(),
            value: Value::number(text.parse().unwrap()),
        }
    }])
}

/// The cells of `Sheet`, typed one transaction at a time in the order given.
fn typed(cells: &[(u32, u32, &str)]) -> (Page, BlockId) {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[]);
    for &(row, column, text) in cells {
        let at = page.cell(sheet, row, column);
        put(&mut page, &at, text);
    }
    (page, sheet)
}

/// Every cell of the first 8 rows and columns, as shown.
fn everything(page: &Page, sheet: BlockId) -> Vec<String> {
    (0..8)
        .flat_map(|row| (0..8).map(move |column| (row, column)))
        .map(|(row, column)| shown(page, &page.cell(sheet, row, column)))
        .collect()
}

#[test]
fn r142_a_spill_that_reads_its_own_cell_is_a_cycle_and_spills_nothing() {
    // B2 spills TESTSEQ(B3+2), two cells down: B2:B3, and it reads B3.
    let (mut page, sheet) = typed(&[(1, 1, "=TESTSPILL(TESTSEQ(B3+2))")]);
    let (b2, b3) = (page.cell(sheet, 1, 1), page.cell(sheet, 2, 1));
    assert!(is_cycle(&page, &b2), "{}", shown(&page, &b2));
    assert_eq!(shown(&page, &b3), "Empty");
    let info = info(&mut page, &b2);
    let error = info.error.expect("an error");
    assert_eq!(error.kind, ErrorKind::Cycle);
    assert_eq!(error.addresses, vec![b2.clone()]);
    assert_eq!(error.trace, vec![b2.clone()]);
    // Held back over B2:B3, as a blocked spill is (R85).
    let (area, drawn) = info.spill.expect("the area");
    assert_eq!((area.rows, area.columns, drawn), ((1, 2), (1, 1), false));
}

#[test]
fn r142_a_spill_that_reads_its_cell_through_another_cell_is_a_cycle_in_any_order() {
    // B2 spills TESTSEQ(B5) down B2:B4; B5 reads B3, inside it.
    let cells = [(1, 1, "=TESTSPILL(TESTSEQ(B5))"), (4, 1, "=B3+3")];
    let (page, sheet) = typed(&cells);
    let (b2, b5) = (page.cell(sheet, 1, 1), page.cell(sheet, 4, 1));
    assert!(is_cycle(&page, &b2), "{}", shown(&page, &b2));
    assert_eq!(shown(&page, &b5), format!("{:?}", Value::number(3.0)));
    // Typed the other way round, and all at once, it answers the same.
    let (other, sheet_2) = sheet_reversed(&cells);
    assert_eq!(everything(&other, sheet_2), everything(&page, sheet));
    let mut once = Page::new();
    let together = once.grid("Sheet", &cells);
    assert_eq!(everything(&once, together), everything(&page, sheet));
}

fn sheet_reversed(cells: &[(u32, u32, &str)]) -> (Page, BlockId) {
    let reversed: Vec<(u32, u32, &str)> = cells.iter().rev().copied().collect();
    typed(&reversed)
}

#[test]
fn r142_reading_the_whole_spill_from_inside_the_loop_is_a_cycle() {
    // B5 reads B2#, and B2 reads B5: both are in the loop (R83).
    let (page, sheet) = typed(&[(1, 1, "=TESTSPILL(TESTSEQ(B5+2))"), (4, 1, "=TESTSUM(B2#)")]);
    let (b2, b3, b5) = (page.cell(sheet, 1, 1), page.cell(sheet, 2, 1), page.cell(sheet, 4, 1));
    assert!(is_cycle(&page, &b2), "{}", shown(&page, &b2));
    assert!(is_cycle(&page, &b5), "{}", shown(&page, &b5));
    assert_eq!(shown(&page, &b3), "Empty");
}

#[test]
fn r142_a_spill_that_reads_a_later_spill_r85_would_block_is_a_cycle() {
    // A5 spills 1, 2, 3 across A5:C5. B4 spills TESTSEQ(C5) down from B4,
    // which comes first, so R85 would block A5's spill, emptying C5.
    let cells = [(4, 0, "=TESTSPILL({1,2,3})"), (3, 1, "=TESTSPILL(TESTSEQ(C5))")];
    let (page, sheet) = typed(&cells);
    let (b4, c5) = (page.cell(sheet, 3, 1), page.cell(sheet, 4, 2));
    assert!(is_cycle(&page, &b4), "{}", shown(&page, &b4));
    assert_eq!(shown(&page, &c5), format!("{:?}", Value::number(3.0)));
    let (other, sheet_2) = sheet_reversed(&cells);
    assert_eq!(everything(&other, sheet_2), everything(&page, sheet));
}

#[test]
fn r142_a_spill_that_stops_reading_itself_spills_again_and_undo_brings_the_loop_back() {
    let (mut page, sheet) = typed(&[(1, 1, "=TESTSPILL(TESTSEQ(B5))"), (4, 1, "=B3+3")]);
    let (b2, b3, b5) = (page.cell(sheet, 1, 1), page.cell(sheet, 2, 1), page.cell(sheet, 4, 1));
    assert!(is_cycle(&page, &b2));
    let changes = put(&mut page, &b5, "3");
    assert!(shown(&page, &b2).starts_with("List"), "{}", shown(&page, &b2));
    assert_eq!(shown(&page, &b3), format!("{:?}", Value::number(2.0)));
    assert_eq!(info(&mut page, &b2).spill.map(|(_, drawn)| drawn), Some(true));
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert!(is_cycle(&page, &b2), "{}", shown(&page, &b2));
    assert_eq!(shown(&page, &b3), "Empty");
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert!(shown(&page, &b2).starts_with("List"), "{}", shown(&page, &b2));
}

#[test]
fn r142_a_spill_is_judged_as_if_its_own_spill_were_not_there() {
    // B5 reads B3, which would be inside B2's spill. With B2 not spilled, B3
    // is Empty, B5 is Empty, and TESTSEQ(Empty) gives Empty: nothing spills,
    // so there is no loop. A history where B3 once held a spilled value ends
    // the same.
    let (mut page, sheet) = typed(&[(1, 1, "=TESTSPILL(TESTSEQ(B5))"), (4, 1, "3")]);
    let (b2, b5) = (page.cell(sheet, 1, 1), page.cell(sheet, 4, 1));
    assert!(shown(&page, &b2).starts_with("List"));
    put(&mut page, &b5, "=B3");
    assert_eq!(shown(&page, &b2), "Empty");
    let (fresh, sheet_2) = typed(&[(4, 1, "=B3"), (1, 1, "=TESTSPILL(TESTSEQ(B5))")]);
    assert_eq!(everything(&fresh, sheet_2), everything(&page, sheet));
}

#[test]
fn r142_an_edit_inside_the_held_area_looks_again() {
    // B2's loop holds B2:B4. A value typed into B4 blocks it instead.
    let (mut page, sheet) = typed(&[(1, 1, "=TESTSPILL(TESTSEQ(B5))"), (4, 1, "=B3+3")]);
    let (b2, b4) = (page.cell(sheet, 1, 1), page.cell(sheet, 3, 1));
    assert!(is_cycle(&page, &b2));
    put(&mut page, &b4, "7");
    assert!(shown(&page, &b2).contains("kind: Spill"), "{}", shown(&page, &b2));
    put(&mut page, &b4, "");
    assert!(is_cycle(&page, &b2), "{}", shown(&page, &b2));
}
