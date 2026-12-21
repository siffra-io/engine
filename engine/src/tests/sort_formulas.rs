//! R150 (closes ): sorting a Table by a field that holds
//! formulas sorts by their results, and each formula moves with its row.

use super::PushRow;
use super::wire::Page;
use crate::table::FieldId;
use crate::*;

/// Tasks: Task, Hours, Total; each row's Total is a formula.
fn tasks(page: &mut Page) -> (BlockId, Address) {
    let mut table = Table::new(&["Task", "Hours", "Total"]).unwrap();
    for (task, hours) in [("Build", 5.0), ("Design", 3.0), ("Test", 4.0)] {
        let cells = vec![
            Slot::new(Value::text(task)),
            Slot::new(Value::number(hours)),
            Slot::empty(),
        ];
        table.push_row(cells).unwrap();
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
    let [Made::Block(id), ..] = made.made[..] else { panic!() };
    let data = Address::block(id).then(Step::Key(key));
    // Totals 50, 30 and an error.
    let totals = ["=Tasks[Hours][1]*10", "=Tasks[Hours][2]*10", "=1/0"];
    let operations = totals
        .iter()
        .enumerate()
        .map(|(row, text)| Operation::SetFormula {
            at: data.clone().then(Step::Field(FieldId(2), row as u32)),
            text: text.to_string(),
        })
        .collect();
    page.apply(operations);
    (id, data)
}

/// Each row as its task and its total's formula text.
fn rows(page: &mut Page, data: &Address) -> Vec<(String, String)> {
    (0..3)
        .map(|row| {
            let task = match page
                .engine
                .document()
                .result(&data.clone().then(Step::Field(FieldId(0), row)))
            {
                Ok(computed) => format!("{:?}", computed.value),
                Err(error) => format!("{error:?}"),
            };
            let at = data.clone().then(Step::Field(FieldId(2), row));
            let text = match page.ask(Asked::CellInfo(at)) {
                Ok(Answer::CellInfo(info)) => info.formula.unwrap_or_default(),
                other => panic!("{other:?}"),
            };
            (task, text)
        })
        .collect()
}

fn sort(data: &Address, descending: bool) -> Operation {
    Operation::SortRows {
        table: data.clone(),
        field: FieldId(2),
        descending,
    }
}

#[test]
fn r150_a_formula_field_sorts_by_its_results_and_formulas_move_with_their_rows() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    let before = rows(&mut page, &data);
    let changes = page.apply(vec![sort(&data, false)]);
    let after = rows(&mut page, &data);
    // 30 (Design), 50 (Build), then the error (Test).
    assert_eq!(after, [before[1].clone(), before[0].clone(), before[2].clone()]);
    // References into the Table stay by position (R43): Design's total,
    // `Tasks[Hours][2]*10`, now reads row 2, Build's 5 hours.
    let total = data.clone().then(Step::Field(FieldId(2), 0));
    let value = page.engine.document().result(&total).unwrap().value;
    assert_eq!(format!("{value:?}"), format!("{:?}", Value::number(50.0)));
    // Descending reverses the order (R73): the error comes first.
    let again = page.apply(vec![sort(&data, true)]);
    assert_eq!(rows(&mut page, &data)[0], before[2]);
    // Each sort is one undo step.
    page.send(Request::Undo(again.record));
    assert_eq!(rows(&mut page, &data), after);
    page.send(Request::Undo(changes.record));
    assert_eq!(rows(&mut page, &data), before);
}

#[test]
fn r150_a_formula_not_yet_calculated_sorts_as_empty_last() {
    let mut page = Page::new();
    let (_, data) = tasks(&mut page);
    // A formula set and sorted in the same transaction has no result yet.
    let first = data.clone().then(Step::Field(FieldId(2), 0));
    page.apply(vec![
        Operation::SetFormula {
            at: first,
            text: "=1".into(),
        },
        sort(&data, false),
    ]);
    let after = rows(&mut page, &data);
    assert_eq!(after[2].1, "=1");
}
