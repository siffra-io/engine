//! R229: the outline answers the style id each row, column and field
//! holds itself. The page talks to the engine in bytes, so each answer here
//! went through the writer and the reader.

use super::PushRow;
use super::wire::Page;
use crate::lines::Axis;
use crate::wire::outline::OutlineBlock;
use crate::*;

fn data(page: &Page, block: BlockId) -> Address {
    Address::block(block).then(Step::Key(page.data))
}

fn look(n: f64) -> Operation {
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(n))).unwrap();
    Operation::AddStyle {
        look: LookParts {
            fill: Some(fill),
            ..LookParts::default()
        },
    }
}

fn paint(at: &Address, axis: Axis, line: u32, style: Option<u32>) -> Operation {
    Operation::SetLineStyle {
        at: at.clone(),
        axis,
        line,
        style: style.map(StyleId),
    }
}

fn outlined(page: &mut Page, block: BlockId) -> OutlineBlock {
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    outline.blocks.into_iter().find(|b| b.id == block).unwrap()
}

/// A page with two looks (ids 1 and 2), a Grid block and a Table block of
/// three fields and two rows.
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
            look(1.0),
            look(2.0),
        ])
        .made;
    let [Made::Block(tasks), Made::Style(StyleId(1)), Made::Style(StyleId(2))] = made[..] else {
        panic!("{made:?}")
    };
    (page, grid, tasks)
}

#[test]
fn r229_the_outline_tells_the_look_each_grid_line_holds() {
    let (mut page, grid, _) = page();
    let at = data(&page, grid);
    let block = outlined(&mut page, grid);
    assert!(block.row_styles.is_empty() && block.column_styles.is_empty());
    page.apply(vec![
        paint(&at, Axis::Columns, 2, Some(1)),
        paint(&at, Axis::Rows, 0, Some(2)),
        // Far outside any window and any filled cell: told all the same.
        paint(&at, Axis::Rows, 90_000, Some(1)),
    ]);
    let block = outlined(&mut page, grid);
    assert_eq!(block.row_styles, [(0, 2), (90_000, 1)]);
    assert_eq!(block.column_styles, [(2, 1)]);
    page.apply(vec![paint(&at, Axis::Rows, 0, None)]);
    assert_eq!(outlined(&mut page, grid).row_styles, [(90_000, 1)]);
}

#[test]
fn r229_a_cells_own_look_is_not_its_lines() {
    let (mut page, grid, _) = page();
    let at = data(&page, grid);
    page.apply(vec![
        Operation::SetStyle {
            at: at.clone().then(Step::Cell(0, 0)),
            style: Some(StyleId(1)),
        },
        paint(&at, Axis::Columns, 0, Some(2)),
    ]);
    let block = outlined(&mut page, grid);
    assert_eq!((block.row_styles, block.column_styles), (vec![], vec![(0, 2)]));
}

#[test]
fn r229_the_outline_tells_a_tables_row_and_field_looks_by_position() {
    let (mut page, _, tasks) = page();
    let at = data(&page, tasks);
    page.apply(vec![
        paint(&at, Axis::Rows, 1, Some(2)),
        paint(&at, Axis::Columns, 2, Some(1)),
    ]);
    let block = outlined(&mut page, tasks);
    assert_eq!((block.row_styles, block.column_styles), (vec![(1, 2)], vec![(2, 1)]));
}
