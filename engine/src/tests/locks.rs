//! R221 to R223: locks. A locked block takes values only, a locked sheet
//! keeps its state, only the owner locks and unlocks, "Edit locked parts"
//! lifts every lock, and the outline and the file tell what is locked.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::file::{KeptFile, open, save};
use crate::lines::Axis;
use crate::*;

fn functions() -> Functions {
    super::recalc::functions()
}

fn key(page: &mut Page, block: BlockId, name: &str) -> Address {
    let key = page.engine.document_mut().keys.intern(name);
    Address::block(block).then(Step::Key(key))
}

fn lock(page: &mut Page, block: BlockId) -> Operation {
    Operation::SetProperty {
        at: key(page, block, "_locked"),
        slot: Slot::new(Value::boolean(true)),
    }
}

fn unlock(page: &mut Page, block: BlockId) -> Operation {
    Operation::RemoveProperty {
        at: key(page, block, "_locked"),
    }
}

fn access(page: &mut Page, access: Access) {
    assert!(matches!(
        page.send(Request::SetAccess(access)),
        Reply::SetAccess(Ok(()))
    ));
}

/// What a transaction is refused with; the document is as it was.
fn refused(page: &mut Page, operations: Vec<Operation>) -> EngineError {
    let before = fingerprint(page.engine.document_mut());
    let error = match page.send(Request::Apply(Transaction::new(operations))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("not refused: {other:?}"),
    };
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    error
}

fn value(at: &Address, value: f64) -> Operation {
    Operation::SetValue {
        at: at.clone(),
        value: Value::number(value),
    }
}

/// The value stored at an address, as text.
fn stored(page: &Page, at: &Address) -> String {
    match page.engine.document().peek(at) {
        Some(slot) => match slot.value() {
            Some(value) => format!("{value:?}"),
            None => "formula".to_string(),
        },
        None => "nothing".to_string(),
    }
}

fn number(n: f64) -> String {
    format!("{:?}", Value::number(n))
}

/// A locked Grid block "Loan": B1 250000, B2 25, B4 a formula.
fn loan() -> (Page, BlockId) {
    let mut page = Page::new();
    let block = page.grid("Loan", &[(0, 1, "250000"), (1, 1, "25"), (3, 1, "=B1/B2")]);
    let operation = lock(&mut page, block);
    page.apply(vec![operation]);
    (page, block)
}

/// A locked Table block "Payments": Date, Amount and a formula field Twice.
fn payments() -> (Page, BlockId, Address, [FieldId; 3]) {
    let mut page = Page::new();
    let mut table = Table::new(&["Date", "Amount", "Twice"]).unwrap();
    for amount in [3.0, 5.0] {
        table
            .push_row(vec![
                Slot::new(Value::text("x")),
                Slot::new(Value::number(amount)),
                formula_text("=2*3"),
            ])
            .unwrap();
    }
    let data = Address::block(BlockId::made_by(0)).then(Step::Key(page.data));
    let made = page
        .apply(vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: data,
                slot: Slot::new(table.into()),
            },
            Operation::RenameBlock {
                block: BlockId::made_by(0),
                name: "Payments".into(),
            },
        ])
        .made;
    let [Made::Block(block)] = made[..] else {
        panic!("{made:?}")
    };
    let operation = lock(&mut page, block);
    page.apply(vec![operation]);
    let data = Address::block(block).then(Step::Key(page.data));
    let Some(Value::Table(table)) = page.engine.document().peek(&data).unwrap().value().cloned() else {
        panic!("a table")
    };
    let fields = [0, 1, 2].map(|at| table.fields()[at].id);
    (page, block, data, fields)
}

fn outline(page: &mut Page) -> wire::outline::Outline {
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    outline
}

fn block_locked(page: &mut Page, block: BlockId) -> bool {
    outline(page).blocks.into_iter().find(|b| b.id == block).unwrap().locked
}

#[test]
fn r221_locking_and_unlocking_a_block_are_one_undo_step_each_and_the_outline_tells() {
    let mut page = Page::new();
    let block = page.grid("Loan", &[(0, 0, "4")]);
    assert!(!block_locked(&mut page, block));
    let operation = lock(&mut page, block);
    let locked = page.apply(vec![operation]);
    assert!(block_locked(&mut page, block));
    assert!(matches!(
        page.send(Request::Undo(locked.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert!(!block_locked(&mut page, block));
    assert!(matches!(page.send(Request::Redo(locked.record)), Reply::Redo(Ok(_))));
    assert!(block_locked(&mut page, block));
    let operation = unlock(&mut page, block);
    let unlocked = page.apply(vec![operation]);
    assert!(!block_locked(&mut page, block));
    assert!(matches!(page.send(Request::Undo(unlocked.record)), Reply::Undo(Ok(_))));
    assert!(block_locked(&mut page, block));
    // FALSE, and a formula, lock nothing.
    let at = key(&mut page, block, "_locked");
    page.apply(vec![Operation::SetProperty {
        at: at.clone(),
        slot: Slot::new(Value::boolean(false)),
    }]);
    assert!(!block_locked(&mut page, block));
    page.apply(vec![Operation::SetFormula {
        at,
        text: "=TRUE".into(),
    }]);
    assert!(!block_locked(&mut page, block));
}

#[test]
fn r221_a_locked_grid_takes_values_in_cells_without_a_formula() {
    let (mut page, block) = loan();
    let (b1, b4, empty) = (page.cell(block, 0, 1), page.cell(block, 3, 1), page.cell(block, 8, 8));
    page.apply(vec![value(&b1, 300_000.0), value(&empty, 7.0)]);
    assert_eq!(stored(&page, &b1), number(300_000.0));
    assert_eq!(stored(&page, &empty), number(7.0));
    // A cell with a formula, and a formula typed anywhere.
    assert_eq!(refused(&mut page, vec![value(&b4, 1.0)]), EngineError::BlockLocked);
    let clear = Operation::SetValue {
        at: b4,
        value: Value::Empty,
    };
    assert_eq!(refused(&mut page, vec![clear]), EngineError::BlockLocked);
    let typed = Operation::SetFormula {
        at: empty.clone(),
        text: "=B1".into(),
    };
    assert_eq!(refused(&mut page, vec![typed]), EngineError::BlockLocked);
    // One refused operation refuses the whole transaction.
    let both = vec![
        value(&b1, 1.0),
        Operation::SetFormula {
            at: empty,
            text: "=B1".into(),
        },
    ];
    assert_eq!(refused(&mut page, both), EngineError::BlockLocked);
    assert_eq!(stored(&page, &b1), number(300_000.0));
}

#[test]
fn r221_a_locked_block_keeps_its_name_place_properties_looks_and_lines() {
    let (mut page, block) = loan();
    let data = Address::block(block).then(Step::Key(page.data));
    let note = key(&mut page, block, "note");
    let layout = key(&mut page, block, "_layout");
    let b1 = page.cell(block, 0, 1);
    let closed = vec![
        Operation::RenameBlock {
            block,
            name: "Debt".into(),
        },
        Operation::MoveBlock {
            block,
            layout: Value::number(1.0),
        },
        Operation::RemoveBlock { block },
        Operation::SetProperty {
            at: note.clone(),
            slot: Slot::new(Value::number(1.0)),
        },
        value(&note, 1.0),
        value(&layout, 1.0),
        Operation::SetProperty {
            at: data.clone(),
            slot: Slot::new(Grid::new().into()),
        },
        Operation::RemoveProperty { at: data.clone() },
        Operation::RenameProperty {
            at: data.clone(),
            name: "other".into(),
        },
        Operation::SetStyle {
            at: b1.clone(),
            style: None,
        },
        Operation::SetValidation {
            at: b1,
            validation: None,
        },
        Operation::SetLineStyle {
            at: data.clone(),
            axis: Axis::Rows,
            line: 0,
            style: None,
        },
        Operation::SetLineSize {
            at: data.clone(),
            axis: Axis::Columns,
            line: 0,
            size: Some(20),
        },
        Operation::SetLineValidation {
            at: data,
            axis: Axis::Rows,
            line: 0,
            validation: None,
        },
        Operation::InsertLines {
            block,
            axis: Axis::Rows,
            at: 0,
            count: 1,
        },
        Operation::DeleteLines {
            block,
            axis: Axis::Columns,
            at: 0,
            count: 1,
        },
    ];
    for operation in closed {
        let text = format!("{operation:?}");
        assert_eq!(refused(&mut page, vec![operation]), EngineError::BlockLocked, "{text}");
    }
    // `_locked` keeps its name, and no key takes it.
    let lock = key(&mut page, block, "_locked");
    let renamed = Operation::RenameProperty {
        at: lock,
        name: "open".into(),
    };
    assert!(matches!(
        page.send(Request::Apply(Transaction::new(vec![renamed]))),
        Reply::Apply(Err(_))
    ));
    assert!(block_locked(&mut page, block));
}

#[test]
fn r221_a_locked_table_keeps_its_rows_open_and_its_fields_closed() {
    let (mut page, _, data, [date, amount, twice]) = payments();
    // Rows: added (a new row may carry a formula), typed in, deleted.
    page.apply(vec![Operation::InsertRows {
        table: data.clone(),
        at: 2,
        rows: vec![vec![
            Slot::new(Value::text("y")),
            Slot::new(Value::number(8.0)),
            formula_text("=2*3"),
        ]],
    }]);
    let cell = |field: FieldId, row: u32| data.clone().then(Step::Field(field, row));
    page.apply(vec![value(&cell(amount, 2), 9.0)]);
    assert_eq!(stored(&page, &cell(amount, 2)), number(9.0));
    assert_eq!(
        refused(&mut page, vec![value(&cell(twice, 0), 1.0)]),
        EngineError::BlockLocked
    );
    page.apply(vec![Operation::DeleteRows {
        table: data.clone(),
        at: 0,
        count: 1,
    }]);
    // Fields, sort and filter.
    let closed = vec![
        Operation::InsertField {
            table: data.clone(),
            at: 3,
            name: "More".into(),
        },
        Operation::DeleteFields {
            table: data.clone(),
            fields: vec![date],
        },
        Operation::RenameField {
            table: data.clone(),
            field: date,
            name: "Day".into(),
        },
        Operation::MoveField {
            table: data.clone(),
            field: date,
            to: 1,
        },
        Operation::SortRows {
            table: data.clone(),
            field: amount,
            descending: true,
        },
        Operation::ReorderRows {
            table: data.clone(),
            order: vec![1, 0],
        },
        Operation::SetFilters {
            table: data.clone(),
            filters: Vec::new(),
        },
    ];
    for operation in closed {
        let text = format!("{operation:?}");
        assert_eq!(refused(&mut page, vec![operation]), EngineError::BlockLocked, "{text}");
    }
}

#[test]
fn r221_a_locked_list_keeps_its_items_open() {
    let mut page = Page::new();
    let list = List::from_slots([Slot::new(Value::text("Garanti")), Slot::new(Value::text("ING"))]).unwrap();
    let data = Address::block(BlockId::made_by(0)).then(Step::Key(page.data));
    let made = page
        .apply(vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: data,
                slot: Slot::new(list.into()),
            },
        ])
        .made;
    let [Made::Block(block)] = made[..] else {
        panic!("{made:?}")
    };
    let operation = lock(&mut page, block);
    page.apply(vec![operation]);
    let data = Address::block(block).then(Step::Key(page.data));
    page.apply(vec![
        Operation::InsertItems {
            list: data.clone(),
            at: 2,
            items: vec![Slot::new(Value::text("Akbank"))],
        },
        Operation::SetValue {
            at: data.clone().then(Step::Item(0)),
            value: Value::text("Ziraat"),
        },
        Operation::DeleteItems {
            list: data.clone(),
            at: 1,
            count: 1,
        },
    ]);
    // A List in a property is one of its settings: closed.
    let other = key(&mut page, block, "other");
    let items = Operation::InsertItems {
        list: other,
        at: 0,
        items: Vec::new(),
    };
    assert_eq!(refused(&mut page, vec![items]), EngineError::BlockLocked);
}

/// A source Grid "From": A1 1, A2 2 with a look, A3 a formula.
fn source(page: &mut Page) -> BlockId {
    let from = page.grid("From", &[(0, 0, "1"), (1, 0, "2"), (2, 0, "=A1+A2")]);
    let mut fill = Object::new();
    fill.set("color", Slot::new(Value::text("#FFEE00"))).unwrap();
    page.apply(vec![
        Operation::AddStyle {
            look: LookParts {
                fill: Some(fill),
                ..LookParts::default()
            },
        },
        Operation::SetStyle {
            at: page.cell(from, 1, 0),
            style: Some(StyleId::made_by(0)),
        },
    ]);
    from
}

fn copy(from: BlockId, rows: (u32, u32), to: BlockId, at: (u32, u32)) -> Operation {
    Operation::CopyCells {
        from,
        rows,
        columns: (0, 0),
        to,
        at,
    }
}

#[test]
fn r221_a_paste_into_a_locked_block_lands_values_only() {
    let (mut page, block) = loan();
    let from = source(&mut page);
    // Give B2 its own look first, as the owner.
    access(&mut page, Access::Editing);
    let look = page.engine.document().peek(&page.cell(from, 1, 0)).unwrap().style;
    let mut other = Object::new();
    other.set("color", Slot::new(Value::text("#00EEFF"))).unwrap();
    page.apply(vec![
        Operation::AddStyle {
            look: LookParts {
                fill: Some(other),
                ..LookParts::default()
            },
        },
        Operation::SetStyle {
            at: page.cell(block, 1, 1),
            style: Some(StyleId::made_by(0)),
        },
    ]);
    access(&mut page, Access::Owner);
    let own = page.engine.document().peek(&page.cell(block, 1, 1)).unwrap().style;
    assert!(own.is_some() && own != look);
    // The values land; B2 keeps its look and takes none from the source.
    let changes = page.apply(vec![copy(from, (0, 1), block, (0, 1))]);
    let (b1, b2) = (page.cell(block, 0, 1), page.cell(block, 1, 1));
    assert_eq!(stored(&page, &b1), number(1.0));
    assert_eq!(stored(&page, &b2), number(2.0));
    assert_eq!(page.engine.document().peek(&b2).unwrap().style, own);
    assert_eq!(page.engine.document().peek(&b1).unwrap().style, None);
    assert!(matches!(page.send(Request::Undo(changes.record)), Reply::Undo(Ok(_))));
    assert_eq!(stored(&page, &b1), number(250_000.0));
    // A blank source cell clears the value and keeps the look.
    page.apply(vec![copy(from, (5, 5), block, (1, 1))]);
    let slot = page.engine.document().peek(&b2).unwrap();
    assert!(slot.value().is_some_and(Value::is_empty));
    assert_eq!(slot.style, own);
    // Landing on a formula, or bringing one, refuses the whole paste.
    assert_eq!(
        refused(&mut page, vec![copy(from, (0, 1), block, (2, 1))]),
        EngineError::BlockLocked
    );
    assert_eq!(
        refused(&mut page, vec![copy(from, (1, 2), block, (5, 5))]),
        EngineError::BlockLocked
    );
    // Copying out of a locked block is reading.
    page.apply(vec![Operation::CopyCells {
        from: block,
        rows: (0, 3),
        columns: (1, 1),
        to: from,
        at: (10, 0),
    }]);
    assert_eq!(stored(&page, &page.cell(from, 13, 0)), "formula");
}

#[test]
fn r221_a_fill_in_a_locked_block_goes_on_with_values_and_never_formulas() {
    let (mut page, block) = loan();
    let fill = |rows: (u32, u32), column: u32, count: u32| Operation::Fill {
        block,
        rows,
        columns: (column, column),
        to: FillTo::Down,
        count,
        mode: FillMode::Series,
    };
    page.apply(vec![
        value(&page.cell(block, 0, 5), 1.0),
        value(&page.cell(block, 1, 5), 2.0),
    ]);
    page.apply(vec![fill((0, 1), 5, 3)]);
    assert_eq!(stored(&page, &page.cell(block, 4, 5)), number(5.0));
    // B4's formula filled down, and a fill over B4, are refused.
    assert_eq!(refused(&mut page, vec![fill((3, 3), 1, 2)]), EngineError::BlockLocked);
    assert_eq!(refused(&mut page, vec![fill((0, 1), 1, 2)]), EngineError::BlockLocked);
}

#[test]
fn r221_a_paste_adds_rows_to_a_locked_table_and_never_a_field() {
    let (mut page, block, data, [_, amount, _]) = payments();
    let from = source(&mut page);
    // Two values into Amount from the last row on: one row is added.
    page.apply(vec![copy(from, (0, 1), block, (1, 1))]);
    assert_eq!(stored(&page, &data.clone().then(Step::Field(amount, 2))), number(2.0));
    // Over the formula field, and past the last field.
    assert_eq!(
        refused(&mut page, vec![copy(from, (0, 0), block, (0, 2))]),
        EngineError::BlockLocked
    );
    assert_eq!(
        refused(&mut page, vec![copy(from, (0, 0), block, (0, 3))]),
        EngineError::BlockLocked
    );
}

#[test]
fn r221_a_move_of_cells_out_of_or_into_a_locked_block_is_refused() {
    let (mut page, block) = loan();
    let from = source(&mut page);
    let moved = |from: BlockId, to: BlockId| Operation::MoveCells {
        from,
        rows: (0, 0),
        columns: (0, 0),
        to,
        at: (9, 9),
    };
    assert_eq!(refused(&mut page, vec![moved(block, from)]), EngineError::BlockLocked);
    assert_eq!(refused(&mut page, vec![moved(from, block)]), EngineError::BlockLocked);
    assert_eq!(refused(&mut page, vec![moved(block, block)]), EngineError::BlockLocked);
}

#[test]
fn r221_a_copy_of_a_locked_block_is_not_locked() {
    let (mut page, block) = loan();
    let made = page
        .apply(vec![
            Operation::CopyBlock {
                block,
                name: "Loan2".into(),
                layout: Value::Empty,
            },
            Operation::CopyBlocks {
                copies: vec![BlockCopy {
                    block,
                    name: "Loan3".into(),
                    layout: Value::Empty,
                }],
            },
        ])
        .made;
    let [Made::Block(one), Made::Block(two)] = made[..] else {
        panic!("{made:?}")
    };
    assert!(block_locked(&mut page, block));
    for copy in [one, two] {
        assert!(!block_locked(&mut page, copy));
        page.apply(vec![Operation::SetFormula {
            at: page.cell(copy, 0, 0),
            text: "=B1".into(),
        }]);
    }
}

#[test]
fn r221_formulas_read_a_locked_block_and_only_changes_are_stopped() {
    let (mut page, block) = loan();
    let other = page.grid("Other", &[(0, 0, "=Loan!B1*2")]);
    page.apply(vec![value(&page.cell(block, 0, 1), 10.0)]);
    let result = page.engine.document().result(&page.cell(other, 0, 0)).unwrap();
    assert_eq!(format!("{:?}", result.value), number(20.0));
}

#[test]
fn r221_only_the_owner_locks_and_unlocks_and_editing_lifts_every_lock() {
    let (mut page, block) = loan();
    let b4 = page.cell(block, 3, 1);
    // Someone else: no unlocking, no locking, and no undo of a lock.
    access(&mut page, Access::Other);
    let operation = unlock(&mut page, block);
    assert_eq!(refused(&mut page, vec![operation]), EngineError::OwnerOnly);
    let other = page.grid("Other", &[(0, 0, "1")]);
    let operation = lock(&mut page, other);
    assert_eq!(refused(&mut page, vec![operation]), EngineError::OwnerOnly);
    assert_eq!(refused(&mut page, vec![value(&b4, 1.0)]), EngineError::BlockLocked);
    // The owner meets the lock too, until editing locked parts.
    access(&mut page, Access::Owner);
    assert_eq!(refused(&mut page, vec![value(&b4, 1.0)]), EngineError::BlockLocked);
    access(&mut page, Access::Editing);
    let edited = page.apply(vec![
        value(&b4, 1.0),
        Operation::RenameBlock {
            block,
            name: "Debt".into(),
        },
    ]);
    assert!(block_locked(&mut page, block));
    // An undo puts a record back as it is, lock or not.
    access(&mut page, Access::Other);
    assert!(matches!(page.send(Request::Undo(edited.record)), Reply::Undo(Ok(_))));
    assert_eq!(stored(&page, &b4), "formula");
    // But a record that changes a lock needs the owner.
    access(&mut page, Access::Owner);
    let operation = unlock(&mut page, block);
    let unlocked = page.apply(vec![operation]);
    access(&mut page, Access::Other);
    assert!(matches!(
        page.send(Request::Undo(unlocked.record.clone())),
        Reply::Undo(Err(EngineError::OwnerOnly))
    ));
    access(&mut page, Access::Owner);
    assert!(matches!(page.send(Request::Undo(unlocked.record)), Reply::Undo(Ok(_))));
    assert!(block_locked(&mut page, block));
    // A byte that is no access is unreadable.
    let written = |access: Access| {
        wire::request::write_request(&Request::SetAccess(access), 1, page.engine.document().keys()).unwrap()
    };
    let (mut bytes, other) = (written(Access::Owner), written(Access::Editing));
    let at = (0..bytes.len()).find(|&at| bytes[at] != other[at]).unwrap();
    bytes[at] = 3;
    let printed = print(&page.engine.answer(&bytes));
    assert!(printed.starts_with("unreadable"), "{printed}");
}

/// A page with sheets One, Two and Three, Two locked.
fn sheets() -> (Page, [SheetId; 3]) {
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
    page.apply(vec![Operation::SetSheetLocked {
        sheet: two,
        locked: true,
    }]);
    (page, [one, two, three])
}

fn sheet_locks(page: &mut Page) -> Vec<bool> {
    outline(page).sheets.into_iter().map(|sheet| sheet.locked).collect()
}

#[test]
fn r222_locking_a_sheet_is_one_undo_step_and_the_outline_tells() {
    let (mut page, [one, _, _]) = sheets();
    assert_eq!(sheet_locks(&mut page), [false, true, false]);
    let before = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![Operation::SetSheetLocked {
        sheet: one,
        locked: true,
    }]);
    assert!(changes.changed.sheets.contains(&one));
    assert_eq!(sheet_locks(&mut page), [true, true, false]);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(sheet_locks(&mut page), [true, true, false]);
    let missing = Operation::SetSheetLocked {
        sheet: SheetId(99),
        locked: true,
    };
    assert_eq!(refused(&mut page, vec![missing]), EngineError::MissingSheet);
}

#[test]
fn r222_a_locked_sheet_keeps_its_name_tab_and_place() {
    let (mut page, [one, two, _]) = sheets();
    let closed = |sheet: SheetId| {
        vec![
            Operation::RenameSheet {
                sheet,
                name: "Rates".into(),
            },
            Operation::SetSheetHidden { sheet, hidden: true },
            Operation::SetSheetColor {
                sheet,
                color: Some("tab-blue".into()),
            },
            Operation::MoveSheet { sheet, to: 0 },
            Operation::RemoveSheet { sheet },
        ]
    };
    for operation in closed(two) {
        let text = format!("{operation:?}");
        assert_eq!(refused(&mut page, vec![operation]), EngineError::SheetLocked, "{text}");
    }
    // Another sheet moves past it.
    page.apply(vec![Operation::MoveSheet { sheet: one, to: 2 }]);
    // Only the owner locks and unlocks; editing locked parts lifts the lock.
    access(&mut page, Access::Other);
    for locked in [false, true] {
        let operation = Operation::SetSheetLocked { sheet: two, locked };
        assert_eq!(refused(&mut page, vec![operation]), EngineError::OwnerOnly);
    }
    access(&mut page, Access::Editing);
    page.apply(closed(two));
}

#[test]
fn r223_the_file_keeps_both_locks_and_an_open_starts_as_the_owner() {
    let (mut page, [_, two, _]) = sheets();
    let block = page.grid("Loan", &[(0, 0, "4"), (1, 0, "=A1*2")]);
    let operation = lock(&mut page, block);
    page.apply(vec![operation]);
    access(&mut page, Access::Other);
    let functions = functions();
    let saved = save(page.engine.document_mut(), &functions, false, &KeptFile::default());
    let framed = crate::file::frame(&saved.bytes).unwrap();
    let shet = framed.chunks.iter().find(|chunk| &chunk.tag == b"SHET").unwrap();
    // One sheet, its id, bit 2.
    assert_eq!(shet.raw().unwrap(), [1, two.0 as u8, 4]);
    let (mut opened, _, info) = open(&saved.bytes, &functions).unwrap();
    assert_eq!((info.major, info.minor), (0, 9));
    opened.recalc(&functions);
    assert_eq!(fingerprint(&mut opened), fingerprint(page.engine.document_mut()));
    assert!(opened.block_locked(block));
    assert_eq!(opened.access(), Access::Owner);
    // Over the wire too: an open starts as the owner again.
    assert!(matches!(page.send(Request::Open(saved.bytes)), Reply::Open(Ok(_))));
    assert_eq!(page.engine.document().access(), Access::Owner);
    assert_eq!(sheet_locks(&mut page), [false, true, false]);
}
