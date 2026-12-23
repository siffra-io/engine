//! R224: the workbook's settings Object. The engine stores it whole and
//! reads it nowhere; one `set_settings` is one undo step, and the outline
//! and the file carry it.

use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::file::{KeptFile, open, save};
use crate::*;

fn functions() -> Functions {
    super::recalc::functions()
}

/// Custom colours, a default font and size, and a default Table look.
fn settings(colors: &[&str]) -> Object {
    let colors = List::from_slots(colors.iter().map(|c| Slot::new(Value::text(c)))).unwrap();
    let mut look = Object::new();
    look.set("preset", Slot::new(Value::text("Banded"))).unwrap();
    look.set("bands", Slot::new(Value::boolean(true))).unwrap();
    let mut object = Object::new();
    object.set("colors", Slot::new(colors.into())).unwrap();
    object.set("font", Slot::new(Value::text("Geist"))).unwrap();
    object.set("size", Slot::new(Value::number(13.0))).unwrap();
    object.set("table_look", Slot::new(look.into())).unwrap();
    object
}

fn set(object: Object) -> Vec<Operation> {
    vec![Operation::SetSettings { object }]
}

fn refused(page: &mut Page, operations: Vec<Operation>) -> EngineError {
    let before = fingerprint(page.engine.document_mut());
    let error = match page.send(Request::Apply(Transaction::new(operations))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("not refused: {other:?}"),
    };
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    error
}

fn outlined(page: &mut Page) -> Object {
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("no outline")
    };
    outline.settings
}

fn same(a: &Object, b: &Object) -> bool {
    crate::same::same_object(a, b)
}

#[test]
fn r224_settings_start_empty_and_are_set_whole_in_one_undo_step() {
    let mut page = Page::new();
    page.grid("January", &[(0, 0, "4")]);
    assert!(outlined(&mut page).is_empty());
    let empty = fingerprint(page.engine.document_mut());
    let first = page.apply(set(settings(&["#2B59F0"])));
    assert!(first.changed.settings);
    assert!(first.changed.blocks.is_empty() && first.changed.properties.is_empty());
    assert!(same(&outlined(&mut page), &settings(&["#2B59F0"])));
    // The whole Object is replaced: a key left out is gone.
    let mut smaller = Object::new();
    smaller.set("font", Slot::new(Value::text("Geist Mono"))).unwrap();
    let second = page.apply(set(smaller.clone()));
    assert!(same(&outlined(&mut page), &smaller));
    // Undo and redo, each one step.
    let undone = match page.send(Request::Undo(second.record.clone())) {
        Reply::Undo(Ok(changed)) => changed,
        other => panic!("{other:?}"),
    };
    assert!(undone.settings);
    assert!(same(&outlined(&mut page), &settings(&["#2B59F0"])));
    assert!(matches!(
        page.send(Request::Undo(first.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), empty);
    assert!(matches!(page.send(Request::Redo(first.record)), Reply::Redo(Ok(_))));
    assert!(matches!(page.send(Request::Redo(second.record)), Reply::Redo(Ok(_))));
    assert!(same(&outlined(&mut page), &smaller));
    // An empty Object is no settings.
    page.apply(set(Object::new()));
    assert!(outlined(&mut page).is_empty());
}

#[test]
fn r224_the_same_settings_again_change_nothing() {
    let mut page = Page::new();
    page.apply(set(settings(&["#2B59F0"])));
    let again = page.apply(set(settings(&["#2B59F0"])));
    assert!(!again.changed.settings);
    // Another change in the same transaction doesn't flag the settings.
    let block = page.grid("January", &[(0, 0, "4")]);
    let at = page.cell(block, 0, 0);
    let other = page.apply(vec![Operation::SetValue {
        at,
        value: Value::number(5.0),
    }]);
    assert!(!other.changed.settings);
}

#[test]
fn r224_settings_hold_constants_only() {
    let mut page = Page::new();
    page.apply(set(settings(&["#2B59F0"])));
    let with = |slot: Slot| {
        let mut object = settings(&[]);
        object.set("extra", slot).unwrap();
        object
    };
    let mut styled = Slot::new(Value::number(1.0));
    styled.style = Some(StyleId(1));
    let mut checked = Slot::new(Value::number(1.0));
    checked.validation = Some(ValidationId(1));
    let table = Table::new(&["Task"]).unwrap();
    let mut inside = Object::new();
    inside.set("deep", formula_text("=1+1")).unwrap();
    for (what, slot) in [
        ("a formula", formula_text("=1+1")),
        ("a formula inside", Slot::new(inside.into())),
        ("a Table", Slot::new(table.into())),
    ] {
        assert_eq!(refused(&mut page, set(with(slot))), EngineError::InvalidShape, "{what}");
    }
    // A style or validation id can't come over the wire inside a value; a
    // file's settings are checked the same way.
    for slot in [styled, checked] {
        let doc = page.engine.document_mut();
        assert_eq!(doc.put_settings(with(slot)), Err(EngineError::InvalidShape));
    }
    assert!(same(&outlined(&mut page), &settings(&["#2B59F0"])));
}

#[test]
fn r224_no_formula_reaches_the_settings_and_locks_dont_stop_them() {
    let mut page = Page::new();
    let block = page.grid("January", &[(0, 0, "4")]);
    page.apply(set(settings(&["#2B59F0"])));
    // Nothing recalculates for a settings change.
    let key = page.engine.document_mut().keys.intern("_locked");
    page.apply(vec![Operation::SetProperty {
        at: Address::block(block).then(Step::Key(key)),
        slot: Slot::new(Value::boolean(true)),
    }]);
    assert!(matches!(
        page.send(Request::SetAccess(Access::Other)),
        Reply::SetAccess(Ok(()))
    ));
    let changes = page.apply(set(settings(&["#C4470B"])));
    assert!(changes.changed.settings && changes.changed.cells.is_empty());
}

#[test]
fn r224_the_file_keeps_the_settings_in_their_own_chunk() {
    let functions = functions();
    let mut page = Page::new();
    page.grid("January", &[(0, 0, "4"), (1, 0, "=A1*2")]);
    // No settings, no chunk.
    let plain = save(page.engine.document_mut(), &functions, false, &KeptFile::default());
    let framed = crate::file::frame(&plain.bytes).unwrap();
    assert!(framed.chunks.iter().all(|chunk| &chunk.tag != b"SETT"));
    page.apply(set(settings(&["#2B59F0", "#C4470B"])));
    let saved = save(page.engine.document_mut(), &functions, false, &KeptFile::default());
    let framed = crate::file::frame(&saved.bytes).unwrap();
    let sett = framed.chunks.iter().find(|chunk| &chunk.tag == b"SETT").unwrap();
    assert!(!sett.must());
    let (mut opened, _, info) = open(&saved.bytes, &functions).unwrap();
    assert_eq!((info.major, info.minor), (0, 9));
    opened.recalc(&functions);
    assert_eq!(fingerprint(&mut opened), fingerprint(page.engine.document_mut()));
    assert!(same(opened.settings(), &settings(&["#2B59F0", "#C4470B"])));
    let dumped = crate::file::dump(&saved.bytes).unwrap();
    assert!(dumped.contains("SETT:"), "{dumped}");
}
