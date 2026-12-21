//! R147: the uses question, where a validation sits, as few
//! ranges as it can. A range of cells has the shape the same reference text
//! resolves to; a whole line or field is open to the end (range-end 2),
//! as a named range's is, so it covers lines added later. Every case goes
//! through the byte API.

use super::PushRow;
use super::wire::Page;
use crate::lines::Axis;
use crate::wire::answer::Located;
use crate::wire::question_uses::rectangles;
use crate::wire::references::OPEN;
use crate::*;

fn rule(page: &mut Page, n: f64) -> ValidationId {
    let mut object = Object::new();
    object.set("allow", Slot::new(Value::text("any"))).unwrap();
    object.set("n", Slot::new(Value::number(n))).unwrap();
    match page.apply(vec![Operation::AddValidation { object }]).made[..] {
        [Made::Validation(id)] => id,
        ref made => panic!("made {made:?}"),
    }
}

fn uses(page: &mut Page, id: ValidationId) -> Result<Vec<Located>, EngineError> {
    match page.ask(Asked::Uses(id)) {
        Ok(Answer::Uses(ranges)) => Ok(ranges),
        Ok(other) => panic!("uses: {other:?}"),
        Err(error) => Err(error),
    }
}

/// The shape reference text resolves to, from the first cell of Sheet.
fn shape(page: &mut Page, sheet: BlockId, text: &str) -> Located {
    let at = page.cell(sheet, 0, 0);
    match page.ask(Asked::Resolve { text: text.into(), at }) {
        Ok(Answer::Resolve(resolved)) => resolved.shape,
        other => panic!("resolve {text}: {other:?}"),
    }
}

fn data(page: &Page, block: BlockId) -> Address {
    let data = page.engine.document().keys().id("data").unwrap();
    Address::block(block).then(Step::Key(data))
}

fn validate(page: &mut Page, at: Address, id: ValidationId) {
    page.apply(vec![Operation::SetValidation {
        at,
        validation: Some(id),
    }]);
}

#[test]
fn r147_cells_come_back_as_rectangles_and_lines_as_whole_lines() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[]);
    let rule = rule(&mut page, 1.0);
    let other = self::rule(&mut page, 2.0);
    // B2:D3 and F7 use the rule, E2 uses another one.
    for (row, column) in [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3), (6, 5)] {
        let at = page.cell(sheet, row, column);
        validate(&mut page, at, rule);
    }
    let e2 = page.cell(sheet, 1, 4);
    validate(&mut page, e2, other);
    // Columns H to I and rows 10 to 12 hold it too.
    let grid = data(&page, sheet);
    let mut lines = Vec::new();
    for (axis, line) in [
        (Axis::Columns, 7),
        (Axis::Columns, 8),
        (Axis::Rows, 9),
        (Axis::Rows, 10),
        (Axis::Rows, 11),
    ] {
        lines.push(Operation::SetLineValidation {
            at: grid.clone(),
            axis,
            line,
            validation: Some(rule),
        });
    }
    page.apply(lines);
    let mut want: Vec<Located> = vec![
        Some((page.cell(sheet, 9, 0), Some(Step::Cell(11, OPEN)))),
        Some((page.cell(sheet, 0, 7), Some(Step::Cell(OPEN, 8)))),
    ];
    want.extend(["Sheet!B2:D3", "Sheet!F7"].map(|text| shape(&mut page, sheet, text)));
    assert_eq!(format!("{:?}", uses(&mut page, rule).unwrap()), format!("{want:?}"));
    let e2 = shape(&mut page, sheet, "Sheet!E2");
    assert_eq!(format!("{:?}", uses(&mut page, other).unwrap()), format!("{:?}", [e2]));
}

#[test]
fn r147_a_table_field_lists_and_properties() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[]);
    let rule = rule(&mut page, 1.0);
    let mut table = Table::new(&["Task", "Hours"]).unwrap();
    for n in 0..4 {
        table
            .push_row(vec![
                Slot::new(Value::text("t")),
                Slot::new(Value::number(f64::from(n))),
            ])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let key = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(key)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Tasks".into(),
        },
    ]);
    let [Made::Block(tasks), ..] = made.made[..] else {
        panic!()
    };
    let at = data(&page, tasks);
    page.apply(vec![Operation::SetLineValidation {
        at: at.clone(),
        axis: Axis::Columns,
        line: 1,
        validation: Some(rule),
    }]);
    // Task rows 2 and 3 hold it on their own.
    let field = crate::table::FieldId(0);
    for row in [1, 2] {
        validate(&mut page, at.clone().then(Step::Field(field, row)), rule);
    }
    let hours = Some((
        at.clone().then(Step::Field(crate::table::FieldId(1), 0)),
        Some(Step::Field(crate::table::FieldId(1), OPEN)),
    ));
    let mut want: Vec<Located> = vec![shape(&mut page, sheet, "Tasks[Task][2:3]"), hours.clone()];
    assert_eq!(format!("{:?}", uses(&mut page, rule).unwrap()), format!("{want:?}"));

    // A List's items in runs, and a property of its own.
    let list = crate::list::List::from_slots((0..5).map(|n| Slot::new(Value::number(f64::from(n))))).unwrap();
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(key)),
            slot: Slot::new(list.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Steps".into(),
        },
    ]);
    let [Made::Block(steps), ..] = made.made[..] else {
        panic!()
    };
    let items = data(&page, steps);
    for item in [0, 1, 3] {
        validate(&mut page, items.clone().then(Step::Item(item)), rule);
    }
    let total = page.engine.document_mut().keys.intern("total");
    page.apply(vec![Operation::SetProperty {
        at: Address::block(steps).then(Step::Key(total)),
        slot: Slot::new(Value::number(9.0)).with_validation(rule),
    }]);
    want.extend(["Steps[1:2]", "Steps[4]", "Steps.total"].map(|text| shape(&mut page, sheet, text)));
    assert_eq!(format!("{:?}", uses(&mut page, rule).unwrap()), format!("{want:?}"));
}

#[test]
fn r147_a_block_past_the_window_cap_answers() {
    // A window of more than 2^20 cells is refused; the uses question reads
    // the stored ids, whatever the size.
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[]);
    let rule = rule(&mut page, 1.0);
    for (row, column) in [(0, 0), (1_048_575, 16_383)] {
        let at = page.cell(sheet, row, column);
        validate(&mut page, at, rule);
    }
    let want: Vec<Located> = ["Sheet!A1", "Sheet!XFD1048576"]
        .into_iter()
        .map(|text| shape(&mut page, sheet, text))
        .collect();
    assert_eq!(format!("{:?}", uses(&mut page, rule).unwrap()), format!("{want:?}"));
}

#[test]
fn r147_an_unknown_rule_and_an_unused_one() {
    let mut page = Page::new();
    page.grid("Sheet", &[]);
    assert_eq!(uses(&mut page, ValidationId(9)), Err(EngineError::MissingValidation));
    let rule = rule(&mut page, 1.0);
    assert_eq!(uses(&mut page, rule).unwrap().len(), 0);
}

#[test]
fn r147_rectangles_join_columns_with_the_same_rows() {
    // An L: A1:A3 and B3. A1:A2 and A3:B3 or A1:A3 and B3; either is two.
    let cells = [(0, 0), (1, 0), (2, 0), (2, 1)];
    assert_eq!(rectangles(cells.into_iter()).len(), 2);
    // Three full columns are one rectangle; a gap splits it.
    let block: Vec<(u32, u32)> = (0..3).flat_map(|c| (0..4).map(move |r| (r, c))).collect();
    assert_eq!(rectangles(block.into_iter()), [((0, 0), (3, 2))]);
    let gap = [(0, 0), (0, 2)];
    assert_eq!(rectangles(gap.into_iter()), [((0, 0), (0, 0)), ((0, 2), (0, 2))]);
}
