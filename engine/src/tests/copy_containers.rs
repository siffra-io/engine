//! R149: `copy_cells` between Grids, Tables, Lists and
//! Arrays, through the byte API.

use super::PushRow;
use super::wire::Page;
use crate::array::Array;
use crate::list::List;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

/// A block named `name` whose data is `value`.
fn block(page: &mut Page, name: &str, value: Value) -> BlockId {
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value),
        },
        Operation::RenameBlock {
            block: new,
            name: name.into(),
        },
    ]);
    let [Made::Block(id), ..] = made.made[..] else { panic!() };
    id
}

fn tasks(page: &mut Page) -> BlockId {
    let mut table = Table::new(&["Task", "Hours"]).unwrap();
    for (task, hours) in [("Design", 3.0), ("Build", 5.0)] {
        table
            .push_row(vec![Slot::new(Value::text(task)), number(hours)])
            .unwrap();
    }
    block(page, "Tasks", table.into())
}

fn data(page: &Page, block: BlockId) -> Value {
    let block = page.engine.document().block(block).unwrap();
    block.get("data").and_then(Slot::value).unwrap().clone()
}

fn copy(from: BlockId, rows: (u32, u32), columns: (u32, u32), to: BlockId, at: (u32, u32)) -> Operation {
    Operation::CopyCells {
        from,
        rows,
        columns,
        to,
        at,
    }
}

fn refused(page: &mut Page, operation: Operation) -> EngineError {
    match page.send(Request::Apply(Transaction::new(vec![operation]))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("{other:?}"),
    }
}

/// A Grid's cells as text, row by row, `.` for a blank.
fn shown(page: &Page, sheet: BlockId, rows: u32, columns: u32) -> Vec<String> {
    (0..rows)
        .map(|row| {
            (0..columns)
                .map(
                    |column| match page.engine.document().result(&page.cell(sheet, row, column)) {
                        Ok(computed) => match computed.value {
                            Value::Empty => ".".to_string(),
                            Value::Literal(Literal::Number(n)) => n.to_string(),
                            Value::Literal(Literal::Text(t)) => t.to_string(),
                            other => format!("{other:?}"),
                        },
                        Err(error) => format!("{error:?}"),
                    },
                )
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn r149_a_table_pasted_into_a_grid_brings_its_field_names_as_a_header_row() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(3, 0, "x")]);
    let tasks = tasks(&mut page);
    page.apply(vec![copy(tasks, (0, 1), (0, 1), sheet, (1, 0))]);
    assert_eq!(shown(&page, sheet, 4, 2), [". .", "Task Hours", "Design 3", "Build 5"]);
    // One field of one row.
    page.apply(vec![copy(tasks, (1, 1), (1, 1), sheet, (5, 1))]);
    assert_eq!(shown(&page, sheet, 7, 2)[5..], [". Hours", ". 5"]);
}

#[test]
fn r149_a_grid_pasted_into_a_table_goes_by_position_and_grows_it() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 0, "Plan"),
            (0, 1, "1"),
            (0, 2, "7"),
            (1, 0, "Test"),
            (1, 2, "8"),
            (2, 0, "Ship"),
        ],
    );
    let tasks = tasks(&mut page);
    // From the second row on: Design stays, three rows and a third field.
    page.apply(vec![copy(sheet, (0, 2), (0, 2), tasks, (1, 0))]);
    let Value::Table(table) = data(&page, tasks) else {
        panic!()
    };
    let names: Vec<&str> = table.fields().iter().map(|f| &*f.name).collect();
    assert_eq!(names, ["Task", "Hours", "Field 3"]);
    assert_eq!(table.row_count(), 4);
    let cell = |row: usize, field: usize| table.get(row, table.fields()[field].id).cloned().unwrap();
    assert_eq!(
        format!("{:?}", cell(0, 0).value()),
        format!("{:?}", Some(&Value::text("Design")))
    );
    assert_eq!(
        format!("{:?}", cell(1, 0).value()),
        format!("{:?}", Some(&Value::text("Plan")))
    );
    assert_eq!(
        format!("{:?}", cell(2, 2).value()),
        format!("{:?}", Some(&Value::number(8.0)))
    );
    // A blank source cell clears its target: Build's 5 hours are gone.
    assert!(cell(2, 1).value().is_none_or(Value::is_empty));
    assert_eq!(
        format!("{:?}", cell(3, 0).value()),
        format!("{:?}", Some(&Value::text("Ship")))
    );
}

#[test]
fn r149_a_table_pasted_into_a_table_names_new_fields_after_its_own() {
    let mut page = Page::new();
    let tasks = tasks(&mut page);
    let other = block(&mut page, "Other", Table::new(&["Name"]).unwrap().into());
    page.apply(vec![copy(tasks, (0, 1), (0, 1), other, (0, 0))]);
    let Value::Table(table) = data(&page, other) else {
        panic!()
    };
    let names: Vec<&str> = table.fields().iter().map(|f| &*f.name).collect();
    // No header row in a Table: Task lands under Name, Hours adds itself.
    assert_eq!(names, ["Name", "Hours"]);
    assert_eq!(table.row_count(), 2);
}

#[test]
fn r149_a_list_takes_the_first_column_and_an_array_is_cut_to_its_size() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "1"), (0, 1, "9"), (1, 0, "2"), (2, 0, "3")]);
    let months = block(
        &mut page,
        "Months",
        List::from_slots([number(10.0), number(20.0)]).unwrap().into(),
    );
    page.apply(vec![copy(sheet, (0, 2), (0, 1), months, (1, 0))]);
    let Value::List(list) = data(&page, months) else {
        panic!()
    };
    let items: Vec<f64> = list
        .iter()
        .map(|slot| match slot.value() {
            Some(Value::Literal(Literal::Number(n))) => *n,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(items, [10.0, 1.0, 2.0, 3.0]);
    // An Array keeps its size.
    let grid = block(&mut page, "Box", Array::new(2, 2).unwrap().into());
    page.apply(vec![copy(sheet, (0, 2), (0, 1), grid, (1, 0))]);
    let Value::Array(array) = data(&page, grid) else {
        panic!()
    };
    assert_eq!((array.rows(), array.columns()), (2, 2));
    assert_eq!(
        format!("{:?}", array.get(1, 0).and_then(Slot::value)),
        format!("{:?}", Some(&Value::number(1.0)))
    );
    assert_eq!(
        format!("{:?}", array.get(1, 1).and_then(Slot::value)),
        format!("{:?}", Some(&Value::number(9.0)))
    );
    // And back out: a List is one column, an Array a rectangle.
    page.apply(vec![
        copy(months, (1, 3), (0, 0), sheet, (5, 0)),
        copy(grid, (1, 1), (0, 1), sheet, (5, 2)),
    ]);
    assert_eq!(shown(&page, sheet, 8, 4)[5..], ["1 . 1 9", "2 . . .", "3 . . ."]);
}

#[test]
fn r149_what_is_past_the_edge_answers_out_of_range() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "1")]);
    let tasks = tasks(&mut page);
    let months = block(&mut page, "Months", List::from_slots([number(1.0)]).unwrap().into());
    for operation in [
        copy(tasks, (0, 2), (0, 0), sheet, (0, 0)),  // a third row
        copy(tasks, (0, 0), (0, 2), sheet, (0, 0)),  // a third field
        copy(months, (0, 0), (0, 1), sheet, (0, 0)), // a List's second column
        copy(sheet, (0, 0), (0, 0), months, (0, 1)), // into it
        copy(sheet, (0, 0), (0, 0), months, (2, 0)), // past its end
        copy(sheet, (0, 0), (0, 0), tasks, (3, 0)),  // past the Table's rows
    ] {
        assert_eq!(refused(&mut page, operation), EngineError::OutOfRange);
    }
}

#[test]
fn r149_a_paste_into_a_table_is_one_undo_step_and_formulas_shift() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "2"), (0, 1, "=A1*10")]);
    let tasks = tasks(&mut page);
    let before = format!("{:?}", data(&page, tasks));
    let changes = page.apply(vec![copy(sheet, (0, 0), (0, 2), tasks, (0, 0))]);
    let Value::Table(table) = data(&page, tasks) else {
        panic!()
    };
    assert_eq!(table.fields().len(), 3);
    page.send(Request::Undo(changes.record));
    assert_eq!(format!("{:?}", data(&page, tasks)), before);
    // Grid to Grid: the relative reference moves with the paste (R55).
    page.apply(vec![copy(sheet, (0, 0), (0, 1), sheet, (3, 2))]);
    assert_eq!(shown(&page, sheet, 4, 4)[3], ". . 2 20");
}

#[test]
fn r149_a_new_fields_name_moves_past_one_taken() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 2, "1")]);
    let table = block(&mut page, "Plan", Table::new(&["Task", "Field 3"]).unwrap().into());
    page.apply(vec![copy(sheet, (0, 0), (0, 2), table, (0, 0))]);
    let Value::Table(table) = data(&page, table) else {
        panic!()
    };
    let names: Vec<&str> = table.fields().iter().map(|f| &*f.name).collect();
    assert_eq!(names, ["Task", "Field 3", "Field 4"]);
}
