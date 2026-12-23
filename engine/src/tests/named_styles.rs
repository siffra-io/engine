//! R225 to R227: named styles. A table of name and look; a cell's look may
//! be based on one, with its own parts on top; editing a style is one
//! record entry and no cell is rewritten; removing one leaves every look as
//! it is.

use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::file::{KeptFile, open, save};
use crate::lines::Axis;
use crate::wire::outline::{Outline, OutlineNamedStyle};
use crate::*;

fn functions() -> Functions {
    super::recalc::functions()
}

fn part(key: &str, value: &str) -> Object {
    let mut object = Object::new();
    object.set(key, Slot::new(Value::text(value))).unwrap();
    object
}

/// A look with this fill colour.
fn fill(color: &str) -> Operation {
    Operation::AddStyle {
        look: LookParts {
            fill: Some(part("color", color)),
            ..LookParts::default()
        },
    }
}

/// A look based on a named style, bold on top when asked.
fn based(on: NamedStyleId, bold: bool) -> Operation {
    Operation::AddStyle {
        look: LookParts {
            font: bold.then(|| part("weight", "bold")),
            based_on: Some(on),
            ..LookParts::default()
        },
    }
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

fn outline(page: &mut Page) -> Outline {
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    outline
}

fn uses(page: &mut Page, style: NamedStyleId) -> Result<(u64, u64), EngineError> {
    match page.ask(Asked::NamedStyleUses(style))? {
        Answer::NamedStyleUses { slots, lines } => Ok((slots, lines)),
        other => panic!("{other:?}"),
    }
}

fn undo(page: &mut Page, record: &[u8]) -> Result<crate::record::Changed, EngineError> {
    match page.send(Request::Undo(record.to_vec())) {
        Reply::Undo(answer) => answer,
        other => panic!("{other:?}"),
    }
}

fn redo(page: &mut Page, record: &[u8]) -> Result<crate::record::Changed, EngineError> {
    match page.send(Request::Redo(record.to_vec())) {
        Reply::Redo(answer) => answer,
        other => panic!("{other:?}"),
    }
}

/// A Grid of values, the named style Input (an amber fill) and B3 using it
/// with its own bold: all made in one transaction (R108).
fn input() -> (Page, BlockId, NamedStyleId, StyleId) {
    let mut page = Page::new();
    let block = page.grid("Loan", &[(0, 0, "1"), (1, 0, "2"), (2, 1, "3")]);
    let b3 = page.cell(block, 2, 1);
    let made = page
        .apply(vec![
            fill("amber"),
            Operation::AddNamedStyle {
                name: "Input".into(),
                look: StyleId::made_by(0),
            },
            based(NamedStyleId::made_by(1), true),
            Operation::SetStyle {
                at: b3,
                style: Some(StyleId::made_by(2)),
            },
        ])
        .made;
    let [Made::Style(_), Made::NamedStyle(named), Made::Style(own)] = made[..] else {
        panic!("{made:?}")
    };
    (page, block, named, own)
}

#[test]
fn r225_a_named_style_is_a_name_and_a_look_and_a_cell_look_is_based_on_it() {
    let (mut page, _, named, own) = input();
    assert_eq!(named, NamedStyleId(1));
    let told = outline(&mut page);
    assert_eq!(
        told.named_styles,
        [OutlineNamedStyle {
            id: named,
            name: "Input".into(),
            look: StyleId(1),
            removed: false,
        }]
    );
    // The cell's look holds its own part and its base; the engine merges
    // nothing (R226).
    let look = told.styles.iter().find(|style| style.id == own).unwrap();
    assert_eq!(look.based_on, Some(named));
    assert!(look.parts[0].is_some() && look.parts[1].is_none());
    let plain = told.styles.iter().find(|style| style.id == StyleId(1)).unwrap();
    assert_eq!(plain.based_on, None);
    // The same base and own parts again is the same look (R60); a base
    // alone is a look too.
    let again = page.apply(vec![based(named, true), based(named, false)]).made;
    let [Made::Style(same), Made::Style(alone)] = again[..] else {
        panic!("{again:?}")
    };
    assert_eq!(same, own);
    assert_ne!(alone, own);
}

#[test]
fn r225_editing_a_style_is_one_entry_and_rewrites_no_cell() {
    let (mut page, block, named, own) = input();
    let b3 = page.cell(block, 2, 1);
    let before = fingerprint(page.engine.document_mut());
    let edit = page.apply(vec![
        fill("green"),
        Operation::SetNamedStyle {
            style: named,
            name: "Inputs".into(),
            look: StyleId::made_by(0),
        },
    ]);
    assert!(edit.changed.named_styles);
    assert!(edit.changed.blocks.is_empty() && edit.changed.cells.is_empty());
    let told = outline(&mut page);
    let [style] = &told.named_styles[..] else { panic!() };
    assert_eq!((style.name.as_str(), style.look), ("Inputs", StyleId(3)));
    // The cell still has the look it had.
    assert_eq!(page.engine.document().peek(&b3).unwrap().style, Some(own));
    // One undo step, and a redo.
    assert!(undo(&mut page, &edit.record).unwrap().named_styles);
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    redo(&mut page, &edit.record).unwrap();
    assert_eq!(outline(&mut page).named_styles[0].name, "Inputs");
    // The same name and look again writes nothing.
    let same = page.apply(vec![Operation::SetNamedStyle {
        style: named,
        name: "Inputs".into(),
        look: StyleId(3),
    }]);
    assert!(!same.changed.named_styles);
}

#[test]
fn r225_names_and_looks_are_checked() {
    let (mut page, _, named, own) = input();
    let add = |name: &str, look: StyleId| Operation::AddNamedStyle {
        name: name.into(),
        look,
    };
    for (operation, error) in [
        (add("input", StyleId(1)), EngineError::NameTaken),
        (add("", StyleId(1)), EngineError::InvalidName),
        (add(" Total", StyleId(1)), EngineError::InvalidName),
        (add("Total", StyleId(99)), EngineError::MissingStyle),
        // No chains: a named style's look has no base.
        (add("Total", own), EngineError::InvalidShape),
        (
            Operation::SetNamedStyle {
                style: named,
                name: "Input".into(),
                look: own,
            },
            EngineError::InvalidShape,
        ),
        (
            Operation::SetNamedStyle {
                style: NamedStyleId(9),
                name: "Total".into(),
                look: StyleId(1),
            },
            EngineError::MissingNamedStyle,
        ),
        (
            Operation::RemoveNamedStyle { style: NamedStyleId(9) },
            EngineError::MissingNamedStyle,
        ),
        (based(NamedStyleId(9), true), EngineError::MissingNamedStyle),
        (based(NamedStyleId::made_by(7), true), EngineError::InvalidReference),
    ] {
        let text = format!("{operation:?}");
        assert_eq!(refused(&mut page, vec![operation]), error, "{text}");
    }
    // A second style under another name; renaming it onto the first is
    // taken, keeping its own name is not.
    let made = page.apply(vec![add("Total", StyleId(1))]).made;
    let [Made::NamedStyle(total)] = made[..] else { panic!() };
    let rename = |name: &str| Operation::SetNamedStyle {
        style: total,
        name: name.into(),
        look: StyleId(1),
    };
    assert_eq!(refused(&mut page, vec![rename("INPUT")]), EngineError::NameTaken);
    page.apply(vec![rename("TOTAL")]);
    // A refused transaction gives its id back (R100).
    assert_eq!(
        refused(&mut page, vec![add("Other", StyleId(1)), add("Other", StyleId(1))]),
        EngineError::NameTaken
    );
    let made = page.apply(vec![add("Other", StyleId(1))]).made;
    assert_eq!(made, [Made::NamedStyle(NamedStyleId(3))]);
}

#[test]
fn r226_removing_a_style_leaves_every_look_as_it_is() {
    let (mut page, block, named, own) = input();
    let b3 = page.cell(block, 2, 1);
    let before = fingerprint(page.engine.document_mut());
    let removed = page.apply(vec![Operation::RemoveNamedStyle { style: named }]);
    assert!(removed.changed.named_styles && removed.changed.blocks.is_empty());
    // The cell keeps its look, the look keeps its base, and the outline
    // still tells the removed style's look, so the board draws the same.
    assert_eq!(page.engine.document().peek(&b3).unwrap().style, Some(own));
    let told = outline(&mut page);
    let [style] = &told.named_styles[..] else { panic!() };
    assert!(style.removed && style.look == StyleId(1));
    assert_eq!(told.styles.iter().find(|s| s.id == own).unwrap().based_on, Some(named));
    assert_eq!(uses(&mut page, named), Ok((1, 0)));
    // It can't be edited or removed again; a look can still be based on
    // it, so a cell that had it can gain a part of its own.
    let edit = Operation::SetNamedStyle {
        style: named,
        name: "Input".into(),
        look: StyleId(1),
    };
    assert_eq!(refused(&mut page, vec![edit]), EngineError::MissingNamedStyle);
    let again = Operation::RemoveNamedStyle { style: named };
    assert_eq!(refused(&mut page, vec![again]), EngineError::MissingNamedStyle);
    page.apply(vec![based(named, false)]);
    // Its name is free, and the new style gets a new id.
    let made = page
        .apply(vec![Operation::AddNamedStyle {
            name: "Input".into(),
            look: StyleId(1),
        }])
        .made;
    assert_eq!(made, [Made::NamedStyle(NamedStyleId(2))]);
    // Undoing the removal while the name is taken again still fits: the
    // record is replayed as it is.
    let mut other = input();
    let removed = other.0.apply(vec![Operation::RemoveNamedStyle { style: other.2 }]);
    undo(&mut other.0, &removed.record).unwrap();
    assert_eq!(fingerprint(other.0.engine.document_mut()), before);
}

#[test]
fn r227_the_engine_counts_the_slots_and_lines_based_on_a_style() {
    let (mut page, block, named, own) = input();
    assert_eq!(uses(&mut page, named), Ok((1, 0)));
    let data = Address::block(block).then(Step::Key(page.data));
    let a1 = page.cell(block, 0, 0);
    let a2 = page.cell(block, 1, 0);
    page.apply(vec![
        based(named, false),
        Operation::SetStyle {
            at: a1,
            style: Some(StyleId::made_by(0)),
        },
        // A look with no base doesn't count.
        Operation::SetStyle {
            at: a2,
            style: Some(StyleId(1)),
        },
        Operation::SetLineStyle {
            at: data.clone(),
            axis: Axis::Rows,
            line: 4,
            style: Some(own),
        },
        Operation::SetLineStyle {
            at: data,
            axis: Axis::Columns,
            line: 2,
            style: Some(StyleId::made_by(0)),
        },
    ]);
    assert_eq!(uses(&mut page, named), Ok((2, 2)));
    assert_eq!(uses(&mut page, NamedStyleId(9)), Err(EngineError::MissingNamedStyle));
    // A style nothing is based on.
    let made = page
        .apply(vec![Operation::AddNamedStyle {
            name: "Total".into(),
            look: StyleId(1),
        }])
        .made;
    let [Made::NamedStyle(total)] = made[..] else { panic!() };
    assert_eq!(uses(&mut page, total), Ok((0, 0)));
}

#[test]
fn r104_a_named_style_in_use_cant_be_undone_out_of_order() {
    let mut page = Page::new();
    let block = page.grid("Loan", &[(0, 0, "1")]);
    let a1 = page.cell(block, 0, 0);
    let look = page.apply(vec![fill("amber")]);
    let added = page.apply(vec![Operation::AddNamedStyle {
        name: "Input".into(),
        look: StyleId(1),
    }]);
    // The named style's look is in use: undoing its add first doesn't fit.
    assert_eq!(undo(&mut page, &look.record).err(), Some(EngineError::RecordMismatch));
    let own = page.apply(vec![
        based(NamedStyleId(1), true),
        Operation::SetStyle {
            at: a1,
            style: Some(StyleId::made_by(0)),
        },
    ]);
    // A look is based on it: undoing the style's add first doesn't fit.
    assert_eq!(undo(&mut page, &added.record).err(), Some(EngineError::RecordMismatch));
    // In stack order everything goes back.
    undo(&mut page, &own.record).unwrap();
    undo(&mut page, &added.record).unwrap();
    undo(&mut page, &look.record).unwrap();
    assert!(outline(&mut page).named_styles.is_empty());
    // Its id stays taken (R225).
    redo(&mut page, &look.record).unwrap();
    let made = page
        .apply(vec![Operation::AddNamedStyle {
            name: "Input".into(),
            look: StyleId(1),
        }])
        .made;
    assert_eq!(made, [Made::NamedStyle(NamedStyleId(2))]);
}

#[test]
fn r227_the_file_keeps_named_styles_bases_and_the_id_counter() {
    let functions = functions();
    let mut plain = Page::new();
    plain.grid("Loan", &[(0, 0, "1")]);
    let saved = save(plain.engine.document_mut(), &functions, false, &KeptFile::default());
    let framed = crate::file::frame(&saved.bytes).unwrap();
    assert!(framed.chunks.iter().all(|chunk| &chunk.tag != b"NSTY"));

    let (mut page, _, named, own) = input();
    // A second style nothing uses, removed: it is kept, with its look.
    page.apply(vec![
        fill("grey"),
        Operation::AddNamedStyle {
            name: "Old".into(),
            look: StyleId::made_by(0),
        },
        Operation::RemoveNamedStyle {
            style: NamedStyleId::made_by(1),
        },
    ]);
    let saved = save(page.engine.document_mut(), &functions, false, &KeptFile::default());
    let framed = crate::file::frame(&saved.bytes).unwrap();
    let nsty = framed.chunks.iter().find(|chunk| &chunk.tag == b"NSTY").unwrap();
    assert!(nsty.must());
    let (mut opened, _, info) = open(&saved.bytes, &functions).unwrap();
    assert_eq!((info.major, info.minor), (0, 9));
    opened.recalc(&functions);
    assert_eq!(fingerprint(&mut opened), fingerprint(page.engine.document_mut()));
    assert_eq!(opened.styles().look(own).unwrap().based_on, Some(named));
    assert_eq!(opened.named_style_uses(named), Ok((1, 0)));
    let old = opened.named_style(NamedStyleId(2)).unwrap();
    assert!(old.removed && opened.styles().contains(old.look));
    // The counter goes on after an open.
    assert!(matches!(
        page.send(Request::Open(saved.bytes.clone())),
        Reply::Open(Ok(_))
    ));
    let made = page
        .apply(vec![Operation::AddNamedStyle {
            name: "Old".into(),
            look: StyleId(1),
        }])
        .made;
    assert_eq!(made, [Made::NamedStyle(NamedStyleId(3))]);
    let dumped = crate::file::dump(&saved.bytes).unwrap();
    assert!(dumped.contains("NSTY: 2, last id 2"), "{dumped}");
}

#[test]
fn r227_a_file_whose_named_styles_dont_hold_is_damaged() {
    let functions = functions();
    let (mut page, _, _, _) = input();
    let saved = save(page.engine.document_mut(), &functions, false, &KeptFile::default());
    let chunks = crate::file::frame(&saved.bytes).unwrap().chunks;
    let with = |raw: &[u8]| {
        let mut chunks = chunks.clone();
        let at = chunks.iter().position(|chunk| &chunk.tag == b"NSTY").unwrap();
        chunks[at] = crate::file::Chunk::new(*b"NSTY", chunks[at].flags, raw);
        open(
            &crate::file::write_version(&chunks, crate::file::MAJOR, crate::file::MINOR),
            &functions,
        )
        .err()
    };
    let raw = chunks
        .iter()
        .find(|chunk| &chunk.tag == b"NSTY")
        .unwrap()
        .raw()
        .unwrap();
    assert_eq!(with(&raw), None);
    // last id 1, one style: id 1, name, look 1, not removed.
    let (id, look, removed) = (2, raw.len() - 2, raw.len() - 1);
    for (at, byte, what) in [
        (0, 0, "no id ever given"),
        (id, 2, "an id past the counter"),
        (id, 0, "id 0"),
        (look, 9, "a look the file doesn't have"),
        (look, 2, "a look with a base of its own"),
        (removed, 2, "a removed byte that is neither"),
    ] {
        let mut raw = raw.clone();
        raw[at] = byte;
        assert_eq!(with(&raw), Some(EngineError::DamagedFile), "{what}");
    }
}
