//! R217, R218: a sheet's hidden flag, tab colour and place in the tab
//! order. Each change is one transaction and one undo step, the outline
//! tells all three, and the file keeps them.

use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::file::{KeptFile, open, save, write_version};
use crate::*;

fn functions() -> Functions {
    super::recalc::functions()
}

/// A page with sheets One, Two and Three.
fn three() -> (Page, [SheetId; 3]) {
    let mut page = Page::new();
    let made = page
        .apply(
            ["One", "Two", "Three"]
                .map(|name| Operation::AddSheet { name: name.into() })
                .to_vec(),
        )
        .made;
    let [Made::Sheet(one), Made::Sheet(two), Made::Sheet(three)] = made[..] else {
        panic!("{made:?}")
    };
    (page, [one, two, three])
}

/// The sheets as the outline tells them: name, hidden, colour.
fn tabs(page: &mut Page) -> Vec<(String, bool, Option<String>)> {
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    outline
        .sheets
        .into_iter()
        .map(|sheet| (sheet.name, sheet.hidden, sheet.color))
        .collect()
}

fn names(page: &mut Page) -> Vec<String> {
    tabs(page).into_iter().map(|tab| tab.0).collect()
}

/// Applies one operation, then checks it is one undo step that redoes.
fn one_step(page: &mut Page, operation: Operation) {
    let before = fingerprint(page.engine.document_mut());
    let sheet = match &operation {
        Operation::SetSheetHidden { sheet, .. }
        | Operation::SetSheetColor { sheet, .. }
        | Operation::MoveSheet { sheet, .. } => *sheet,
        _ => panic!(),
    };
    let changes = page.apply(vec![operation]);
    assert!(changes.changed.sheets.contains(&sheet));
    let after = fingerprint(page.engine.document_mut());
    assert_ne!(before, after);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert!(matches!(
        page.send(Request::Redo(changes.record.clone())),
        Reply::Redo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
}

#[test]
fn r217_a_new_sheet_is_shown_and_has_no_colour() {
    let (mut page, _) = three();
    assert!(
        tabs(&mut page)
            .iter()
            .all(|(_, hidden, color)| !hidden && color.is_none())
    );
}

#[test]
fn r217_hiding_and_showing_a_sheet_is_one_undo_step() {
    let (mut page, [_, two, _]) = three();
    one_step(
        &mut page,
        Operation::SetSheetHidden {
            sheet: two,
            hidden: true,
        },
    );
    assert_eq!(tabs(&mut page)[1], ("Two".to_string(), true, None));
    one_step(
        &mut page,
        Operation::SetSheetHidden {
            sheet: two,
            hidden: false,
        },
    );
    assert_eq!(tabs(&mut page)[1], ("Two".to_string(), false, None));
}

#[test]
fn r217_the_engine_hides_every_sheet_when_asked() {
    // Keeping one sheet visible is the app's rule, as a block's place is (R15).
    let (mut page, sheets) = three();
    page.apply(
        sheets
            .map(|sheet| Operation::SetSheetHidden { sheet, hidden: true })
            .to_vec(),
    );
    assert!(tabs(&mut page).iter().all(|tab| tab.1));
}

#[test]
fn r217_a_formula_reads_a_hidden_sheets_blocks_as_any_other() {
    let (mut page, [one, _, _]) = three();
    let block = page.grid("Costs", &[(0, 0, "4"), (1, 0, "=A1*2")]);
    let before = fingerprint(page.engine.document_mut());
    page.apply(vec![Operation::SetSheetHidden {
        sheet: one,
        hidden: true,
    }]);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(5.0),
    }]);
    let after = fingerprint(page.engine.document_mut());
    assert!(
        before.contains("Number(8.0)") && after.contains("Number(10.0)"),
        "{after}"
    );
}

#[test]
fn r217_setting_and_clearing_a_tab_colour_is_one_undo_step() {
    let (mut page, [_, two, _]) = three();
    one_step(
        &mut page,
        Operation::SetSheetColor {
            sheet: two,
            color: Some("#2B59F0".into()),
        },
    );
    assert_eq!(tabs(&mut page)[1].2.as_deref(), Some("#2B59F0"));
    one_step(
        &mut page,
        Operation::SetSheetColor {
            sheet: two,
            color: Some("#C4470B".into()),
        },
    );
    one_step(
        &mut page,
        Operation::SetSheetColor {
            sheet: two,
            color: None,
        },
    );
    assert_eq!(tabs(&mut page)[1].2, None);
    // The engine never reads a colour (R2); empty text is no colour.
    page.apply(vec![Operation::SetSheetColor {
        sheet: two,
        color: Some("anything the app writes".into()),
    }]);
    page.apply(vec![Operation::SetSheetColor {
        sheet: two,
        color: Some(String::new()),
    }]);
    assert_eq!(tabs(&mut page)[1].2, None);
}

#[test]
fn r217_moving_a_tab_is_one_undo_step() {
    let (mut page, [one, two, three]) = three();
    one_step(&mut page, Operation::MoveSheet { sheet: one, to: 2 });
    assert_eq!(names(&mut page), ["Two", "Three", "One"]);
    one_step(&mut page, Operation::MoveSheet { sheet: three, to: 0 });
    assert_eq!(names(&mut page), ["Three", "Two", "One"]);
    one_step(&mut page, Operation::MoveSheet { sheet: two, to: 2 });
    assert_eq!(names(&mut page), ["Three", "One", "Two"]);
    // A hidden sheet keeps its place among all the sheets, and moves too.
    page.apply(vec![Operation::SetSheetHidden {
        sheet: one,
        hidden: true,
    }]);
    one_step(&mut page, Operation::MoveSheet { sheet: one, to: 0 });
    assert_eq!(names(&mut page), ["One", "Three", "Two"]);
    assert!(tabs(&mut page)[0].1);
}

#[test]
fn r217_all_three_in_one_transaction_undo_together() {
    let (mut page, [one, two, _]) = three();
    let before = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![
        Operation::MoveSheet { sheet: one, to: 2 },
        Operation::SetSheetHidden {
            sheet: one,
            hidden: true,
        },
        Operation::SetSheetColor {
            sheet: two,
            color: Some("#6B3FD9".into()),
        },
        Operation::MoveSheet { sheet: two, to: 1 },
        Operation::RenameSheet {
            sheet: one,
            name: "Uno".into(),
        },
    ]);
    assert_eq!(
        tabs(&mut page),
        [
            ("Three".to_string(), false, None),
            ("Two".to_string(), false, Some("#6B3FD9".to_string())),
            ("Uno".to_string(), true, None),
        ]
    );
    assert!(matches!(page.send(Request::Undo(changes.record)), Reply::Undo(Ok(_))));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
}

#[test]
fn r217_a_missing_sheet_or_a_place_past_the_end_is_refused_and_changes_nothing() {
    let (mut page, [one, _, _]) = three();
    let before = fingerprint(page.engine.document_mut());
    let functions = functions();
    let doc = page.engine.document_mut();
    let gone = SheetId(99);
    for (operation, error) in [
        (
            Operation::SetSheetHidden {
                sheet: gone,
                hidden: true,
            },
            EngineError::MissingSheet,
        ),
        (
            Operation::SetSheetColor {
                sheet: gone,
                color: None,
            },
            EngineError::MissingSheet,
        ),
        (Operation::MoveSheet { sheet: gone, to: 0 }, EngineError::MissingSheet),
        (Operation::MoveSheet { sheet: one, to: 3 }, EngineError::OutOfRange),
    ] {
        let told = doc.apply(Transaction::new(vec![operation]), &functions).unwrap_err();
        assert_eq!(told, error);
    }
    assert_eq!(fingerprint(doc), before);
}

#[test]
fn r104_a_sheet_state_record_that_no_longer_fits_changes_nothing() {
    let (mut page, [one, _, _]) = three();
    let hidden = page.apply(vec![Operation::SetSheetHidden {
        sheet: one,
        hidden: true,
    }]);
    page.apply(vec![Operation::SetSheetColor {
        sheet: one,
        color: Some("#2B59F0".into()),
    }]);
    let before = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(hidden.record)),
        Reply::Undo(Err(EngineError::RecordMismatch))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
}

#[test]
fn r218_hidden_colour_and_order_survive_save_and_open() {
    let (mut page, [one, two, three]) = three();
    page.apply(vec![
        Operation::MoveSheet { sheet: three, to: 0 },
        Operation::SetSheetHidden {
            sheet: one,
            hidden: true,
        },
        Operation::SetSheetColor {
            sheet: one,
            color: Some("#0B7F8C".into()),
        },
        Operation::SetSheetColor {
            sheet: two,
            color: Some("#C0265D".into()),
        },
    ]);
    let functions = functions();
    let doc = page.engine.document_mut();
    let print = fingerprint(doc);
    let bytes = save(doc, &functions, false, &KeptFile::default()).bytes;
    let dumped = crate::file::dump(&bytes).unwrap();
    assert!(
        dumped.contains("chunk SHET [-]") && dumped.contains("sheet 0 hidden, colour Some(\"#0B7F8C\")"),
        "{dumped}"
    );
    let (mut opened, _, _) = open(&bytes, &functions).unwrap();
    assert_eq!(fingerprint(&mut opened), print);
    let sheets: Vec<_> = opened
        .sheets()
        .iter()
        .map(|sheet| {
            (
                sheet.name.to_string(),
                sheet.hidden,
                sheet.color.as_ref().map(|c| c.to_string()),
            )
        })
        .collect();
    assert_eq!(
        sheets,
        [
            ("Three".to_string(), false, None),
            ("One".to_string(), true, Some("#0B7F8C".to_string())),
            ("Two".to_string(), false, Some("#C0265D".to_string())),
        ]
    );
    // Saved again, the same bytes.
    assert_eq!(save(&opened, &functions, false, &KeptFile::default()).bytes, bytes);
}

#[test]
fn r218_a_file_with_no_sheet_state_has_no_shet_and_a_0_1_file_still_opens() {
    let (mut page, _) = three();
    let functions = functions();
    let doc = page.engine.document_mut();
    let print = fingerprint(doc);
    let bytes = save(doc, &functions, false, &KeptFile::default()).bytes;
    let framed = crate::file::frame(&bytes).unwrap();
    assert!(framed.chunks.iter().all(|chunk| &chunk.tag != b"SHET"));
    // The same chunks under the version before `SHET`.
    let old = write_version(&framed.chunks, 0, 1);
    let (mut opened, _, info) = open(&old, &functions).unwrap();
    assert_eq!((info.major, info.minor), (0, 1));
    assert_eq!(fingerprint(&mut opened), print);
}

#[test]
fn r218_a_shet_that_does_not_fit_the_sheets_is_damage() {
    let (mut page, [one, _, _]) = three();
    page.apply(vec![Operation::SetSheetHidden {
        sheet: one,
        hidden: true,
    }]);
    let functions = functions();
    let bytes = save(page.engine.document_mut(), &functions, false, &KeptFile::default()).bytes;
    let framed = crate::file::frame(&bytes).unwrap();
    let with = |raw: &[u8]| {
        let mut chunks = framed.chunks.clone();
        let at = chunks.iter().position(|chunk| &chunk.tag == b"SHET").unwrap();
        chunks[at] = crate::file::Chunk::new(*b"SHET", 0, raw);
        open(&write_version(&chunks, 0, 2), &functions).map(|_| ())
    };
    assert_eq!(with(&[1, 0, 1]), Ok(()));
    // A sheet that isn't there, a sheet twice, sheets out of tab order, a
    // state that says nothing, a bit this reader doesn't know, bytes left over.
    for raw in [
        &[1u8, 9, 1][..],
        &[2, 0, 1, 0, 1],
        &[2, 1, 1, 0, 1],
        &[1, 0, 0],
        &[1, 0, 8],
        &[1, 0, 1, 0],
    ] {
        assert_eq!(with(raw), Err(EngineError::DamagedFile), "{raw:?}");
    }
}
