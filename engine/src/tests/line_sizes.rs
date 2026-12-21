//! R219, R220: a row height or column width is a whole number of 8 px
//! steps up to 255, a resize is one undo step, the outline tells every
//! size set, and the file keeps them.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::file::{KeptFile, open, save};
use crate::lines::Axis;
use crate::wire::outline::OutlineBlock;
use crate::*;

fn functions() -> Functions {
    super::recalc::functions()
}

fn data(page: &Page, block: BlockId) -> Address {
    Address::block(block).then(Step::Key(page.data))
}

fn size(at: &Address, axis: Axis, line: u32, size: Option<u32>) -> Operation {
    Operation::SetLineSize {
        at: at.clone(),
        axis,
        line,
        size,
    }
}

fn outlined(page: &mut Page, block: BlockId) -> OutlineBlock {
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    outline.blocks.into_iter().find(|b| b.id == block).unwrap()
}

/// A page with a Grid block and a Table block of three fields and two rows.
fn page() -> (Page, BlockId, BlockId) {
    let mut page = Page::new();
    let grid = page.grid("Costs", &[(0, 0, "4"), (1, 0, "=A1*2")]);
    let mut table = Table::new(&["Task", "Hours", "Twice"]).unwrap();
    for hours in [3.0, 5.0] {
        table
            .push_row(vec![
                Slot::new(Value::text("x")),
                Slot::new(Value::number(hours)),
                Slot::empty(),
            ])
            .unwrap();
    }
    let made = page
        .apply(vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: Address::block(BlockId::made_by(0)).then(Step::Key(page.data)),
                slot: Slot::new(table.into()),
            },
        ])
        .made;
    let [Made::Block(tasks)] = made[..] else {
        panic!("{made:?}")
    };
    (page, grid, tasks)
}

#[test]
fn r220_the_outline_tells_every_size_set_on_a_grid() {
    let (mut page, grid, _) = page();
    let at = data(&page, grid);
    assert!(outlined(&mut page, grid).row_sizes.is_empty());
    page.apply(vec![
        size(&at, Axis::Rows, 0, Some(8)),
        // Far outside any window: the outline tells it all the same.
        size(&at, Axis::Rows, 90_000, Some(2)),
        size(&at, Axis::Columns, 3, Some(30)),
        size(&at, Axis::Columns, 1, Some(0)),
    ]);
    let block = outlined(&mut page, grid);
    assert_eq!(block.row_sizes, [(0, 8), (90_000, 2)]);
    assert_eq!(block.column_sizes, [(1, 0), (3, 30)]);
    page.apply(vec![size(&at, Axis::Rows, 0, None)]);
    assert_eq!(outlined(&mut page, grid).row_sizes, [(90_000, 2)]);
}

#[test]
fn r220_the_outline_tells_a_tables_row_heights_and_field_widths_by_position() {
    let (mut page, _, tasks) = page();
    let at = data(&page, tasks);
    page.apply(vec![
        size(&at, Axis::Rows, 1, Some(6)),
        size(&at, Axis::Columns, 2, Some(20)),
    ]);
    let block = outlined(&mut page, tasks);
    assert_eq!((block.row_sizes, block.column_sizes), (vec![(1, 6)], vec![(2, 20)]));
}

#[test]
fn r219_a_size_is_up_to_255_steps_and_a_larger_one_is_out_of_range() {
    let (mut page, grid, tasks) = page();
    let before = fingerprint(page.engine.document_mut());
    let functions = functions();
    for block in [grid, tasks] {
        let at = data(&page, block);
        let doc = page.engine.document_mut();
        for axis in [Axis::Rows, Axis::Columns] {
            let told = doc
                .apply(Transaction::new(vec![size(&at, axis, 0, Some(256))]), &functions)
                .unwrap_err();
            assert_eq!(told, EngineError::OutOfRange);
        }
    }
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    let at = data(&page, grid);
    page.apply(vec![
        size(&at, Axis::Rows, 0, Some(255)),
        size(&at, Axis::Columns, 0, Some(0)),
    ]);
    let block = outlined(&mut page, grid);
    assert_eq!((block.row_sizes, block.column_sizes), (vec![(0, 255)], vec![(0, 0)]));
}

#[test]
fn r219_a_resize_of_many_lines_is_one_undo_step() {
    let (mut page, grid, tasks) = page();
    for block in [grid, tasks] {
        let at = data(&page, block);
        let before = fingerprint(page.engine.document_mut());
        let changes = page.apply(vec![
            size(&at, Axis::Rows, 0, Some(8)),
            size(&at, Axis::Rows, 1, Some(8)),
            size(&at, Axis::Columns, 1, Some(20)),
        ]);
        assert!(changes.changed.blocks.contains(&block));
        let after = fingerprint(page.engine.document_mut());
        assert_ne!(before, after);
        assert!(matches!(
            page.send(Request::Undo(changes.record.clone())),
            Reply::Undo(Ok(_))
        ));
        assert_eq!(fingerprint(page.engine.document_mut()), before);
        assert!(outlined(&mut page, block).row_sizes.is_empty());
        assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
        assert_eq!(fingerprint(page.engine.document_mut()), after);
    }
}

#[test]
fn r220_sizes_survive_save_and_open() {
    let (mut page, grid, tasks) = page();
    let (cells, rows) = (data(&page, grid), data(&page, tasks));
    page.apply(vec![
        size(&cells, Axis::Rows, 4, Some(255)),
        size(&cells, Axis::Columns, 2, Some(0)),
        size(&rows, Axis::Rows, 0, Some(5)),
        size(&rows, Axis::Columns, 1, Some(17)),
    ]);
    let functions = functions();
    let doc = page.engine.document_mut();
    doc.settle_busy(true);
    let print = fingerprint(doc);
    let bytes = save(doc, &functions, false, &KeptFile::default()).bytes;
    let (mut opened, _, info) = open(&bytes, &functions).unwrap();
    assert_eq!((info.major, info.minor), (0, 8));
    opened.recalc(&functions);
    assert_eq!(fingerprint(&mut opened), print);
    let table = opened.block(tasks).unwrap().get("data").and_then(Slot::value).cloned();
    let Some(Value::Table(table)) = table else { panic!() };
    assert_eq!(
        (table.row_height(0), table.field_width(table.fields()[1].id)),
        (Some(5), Some(17))
    );
    let grid = opened.grid(grid).unwrap();
    assert_eq!((grid.row_size(4), grid.column_size(2)), (Some(255), Some(0)));
}
