//! R154: cut and paste
//! moves cells, within a block and across blocks; references follow, and
//! styles, validations and comments move with the cells. One undo step.

use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::table::FieldId;
use crate::*;

fn shown(page: &Page, at: &Address) -> String {
    match page.engine.document().result(at) {
        Ok(computed) => match computed.value {
            Value::Literal(Literal::Number(n)) => n.to_string(),
            Value::Literal(Literal::Text(text)) => text.to_string(),
            Value::Error(error) => error.kind.model_name().to_string(),
            Value::Empty => String::new(),
            other => format!("{other:?}"),
        },
        Err(error) => format!("{error:?}"),
    }
}

fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.unwrap_or_default(),
        other => panic!("{other:?}"),
    }
}

fn formula(page: &mut Page, block: BlockId, row: u32, column: u32) -> String {
    let at = page.cell(block, row, column);
    text(page, &at)
}

fn moved(
    page: &mut Page,
    from: BlockId,
    rows: (u32, u32),
    columns: (u32, u32),
    to: BlockId,
    at: (u32, u32),
) -> Changes {
    page.apply(vec![Operation::MoveCells {
        from,
        rows,
        columns,
        to,
        at,
    }])
}

/// Every result is what a recalculation from nothing gives.
fn same_as_fresh(page: &mut Page) {
    let mut fresh = page.engine.document().clone();
    fresh.invalidate();
    fresh.recalc(&super::recalc::functions());
    assert_eq!(fingerprint(page.engine.document_mut()), fingerprint(&mut fresh));
}

/// The move undoes as one step, and redoes.
fn undoes(page: &mut Page, before: &str, changes: &Changes) {
    let after = fingerprint(page.engine.document_mut());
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
fn r154_references_follow_the_moved_cells() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 0, "2"),
            (1, 0, "3"),
            (0, 4, "=A1*A2"),
            (1, 4, "=TESTSUM(A1:A2)"),
            (2, 4, "=$A$1+1"),
        ],
    );
    let before = fingerprint(page.engine.document_mut());
    let changes = moved(&mut page, sheet, (0, 1), (0, 0), sheet, (3, 2));
    assert_eq!(formula(&mut page, sheet, 0, 4), "=C4*C5");
    assert_eq!(formula(&mut page, sheet, 1, 4), "=TESTSUM(C4:C5)");
    assert_eq!(formula(&mut page, sheet, 2, 4), "=$C$4+1");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 4)), "6");
    assert_eq!(shown(&page, &page.cell(sheet, 3, 2)), "2");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 0)), "");
    same_as_fresh(&mut page);
    undoes(&mut page, &before, &changes);
}

#[test]
fn r154_a_moved_formula_keeps_reading_what_it_read() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "5"), (0, 1, "=A1*2"), (1, 0, "7"), (1, 1, "=A2+1")]);
    // B1 alone: it still reads A1.
    moved(&mut page, sheet, (0, 0), (1, 1), sheet, (4, 3));
    assert_eq!(formula(&mut page, sheet, 4, 3), "=A1*2");
    assert_eq!(shown(&page, &page.cell(sheet, 4, 3)), "10");
    // A2 and B2 together: B2 follows A2.
    moved(&mut page, sheet, (1, 1), (0, 1), sheet, (6, 0));
    assert_eq!(formula(&mut page, sheet, 6, 1), "=A7+1");
    assert_eq!(shown(&page, &page.cell(sheet, 6, 1)), "8");
    same_as_fresh(&mut page);
}

#[test]
fn r154_a_reference_to_a_cell_written_over_reads_ref() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[(0, 0, "1"), (0, 2, "9"), (0, 4, "=C1"), (1, 4, "=TESTSUM(C1:C1)")],
    );
    moved(&mut page, sheet, (0, 0), (0, 0), sheet, (0, 2));
    assert_eq!(shown(&page, &page.cell(sheet, 0, 2)), "1");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 4)), "#REF!");
    assert_eq!(shown(&page, &page.cell(sheet, 1, 4)), "#REF!");
    same_as_fresh(&mut page);
}

#[test]
fn r154_a_range_only_partly_moved_stays() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[(0, 0, "1"), (1, 0, "2"), (2, 0, "4"), (0, 3, "=TESTSUM(A1:A3)")],
    );
    moved(&mut page, sheet, (0, 0), (0, 0), sheet, (5, 5));
    assert_eq!(formula(&mut page, sheet, 0, 3), "=TESTSUM(A1:A3)");
    same_as_fresh(&mut page);
}

#[test]
fn r154_overlapping_moves_inside_one_grid() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[(0, 0, "1"), (1, 0, "2"), (2, 0, "3"), (0, 3, "=A1+A2*10+A3*100")],
    );
    let before = fingerprint(page.engine.document_mut());
    // Down one row: A1:A3 to A2:A4.
    let changes = moved(&mut page, sheet, (0, 2), (0, 0), sheet, (1, 0));
    assert_eq!(formula(&mut page, sheet, 0, 3), "=A2+A3*10+A4*100");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 3)), "321");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 0)), "");
    same_as_fresh(&mut page);
    undoes(&mut page, &before, &changes);
}

#[test]
fn r154_across_blocks() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "4"), (4, 0, "3"), (0, 1, "=A1*A5"), (0, 2, "=A1")]);
    let other = page.grid("Other", &[(0, 0, "=Sheet!A1+1")]);
    let before = fingerprint(page.engine.document_mut());
    // A1 and B1 go to Other C2 and D2.
    let changes = moved(&mut page, sheet, (0, 0), (0, 1), other, (1, 2));
    assert_eq!(formula(&mut page, sheet, 0, 2), "=Other!C2");
    assert_eq!(formula(&mut page, other, 0, 0), "=C2+1");
    // B1 moved with A1: it reads C2 in its own block, and A5 where it was.
    assert_eq!(formula(&mut page, other, 1, 3), "=C2*Sheet!A5");
    assert_eq!(shown(&page, &page.cell(other, 1, 3)), "12");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 2)), "4");
    same_as_fresh(&mut page);
    undoes(&mut page, &before, &changes);
}

#[test]
fn r154_styles_validations_names_and_comments_move_with_the_cells() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "1"), (0, 2, "8")]);
    let (a1, c1, e5) = (page.cell(sheet, 0, 0), page.cell(sheet, 0, 2), page.cell(sheet, 4, 4));
    let mut fill = Object::new();
    fill.set("color", Slot::new(Value::text("red"))).unwrap();
    let mut rule = Object::new();
    rule.set("allow", Slot::new(Value::text("whole"))).unwrap();
    let message = || {
        let mut message = Object::new();
        for (key, value) in [("content", "check"), ("person", "Siffra"), ("timestamp", "2026-11-07")] {
            message.set(key, Slot::new(Value::text(value))).unwrap();
        }
        message
    };
    let made = page
        .apply(vec![
            Operation::AddStyle {
                look: LookParts {
                    fill: Some(fill),
                    ..LookParts::default()
                },
            },
            Operation::AddValidation { object: rule },
            Operation::SetStyle {
                at: a1.clone(),
                style: Some(StyleId::made_by(0)),
            },
            Operation::SetValidation {
                at: a1.clone(),
                validation: Some(ValidationId::made_by(1)),
            },
            Operation::AddComment {
                anchor: a1.clone(),
                message: message(),
            },
            Operation::AddComment {
                anchor: c1.clone(),
                message: message(),
            },
            Operation::AddName {
                name: "Start".into(),
                content: Named::Reference(Reference::new(a1.clone())),
            },
        ])
        .made;
    let [
        Made::Style(style),
        Made::Validation(rule),
        Made::Comment(on_a1),
        Made::Comment(on_c1),
        ..,
    ] = made[..]
    else {
        panic!("made {made:?}")
    };
    page.apply(vec![Operation::SetFormula {
        at: page.cell(sheet, 1, 0),
        text: "=Start*3".into(),
    }]);
    let before = fingerprint(page.engine.document_mut());
    // A1 onto C1, then on to E5.
    let first = moved(&mut page, sheet, (0, 0), (0, 0), sheet, (0, 2));
    let second = moved(&mut page, sheet, (0, 0), (2, 2), sheet, (4, 4));
    let doc = page.engine.document();
    let slot = doc.peek(&e5).unwrap();
    assert_eq!((slot.style, slot.validation), (Some(style), Some(rule)));
    assert!(doc.peek(&a1).is_none_or(|slot| slot.style.is_none()));
    assert_eq!(
        doc.comment(on_a1).map(|comment| comment.anchor.target.clone()),
        Some(e5.clone())
    );
    // The comment on C1 went with C1, which the first move wrote over.
    assert!(doc.comment(on_c1).is_none());
    // The name follows A1, and so does what reads it.
    assert_eq!(shown(&page, &page.cell(sheet, 1, 0)), "3");
    same_as_fresh(&mut page);
    assert!(matches!(page.send(Request::Undo(second.record)), Reply::Undo(Ok(_))));
    assert!(matches!(page.send(Request::Undo(first.record)), Reply::Undo(Ok(_))));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert!(page.engine.document().comment(on_c1).is_some());
}

#[test]
fn r154_into_a_table_the_reference_follows_to_its_field() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "4"), (0, 1, "6"), (2, 0, "=A1+B1")]);
    let mut table = Table::new(&["Start", "End"]).unwrap();
    use super::PushRow;
    table.push_row(vec![Slot::empty(), Slot::empty()]).unwrap();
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
    let before = fingerprint(page.engine.document_mut());
    let changes = moved(&mut page, sheet, (0, 0), (0, 1), tasks, (1, 0));
    let a3 = page.cell(sheet, 2, 0);
    assert_eq!(shown(&page, &a3), "10");
    let row = |field| {
        Address::block(tasks)
            .then(Step::Key(key))
            .then(Step::Field(FieldId(field), 1))
    };
    assert_eq!(shown(&page, &row(0)), "4");
    assert_eq!(shown(&page, &page.cell(sheet, 0, 0)), "");
    same_as_fresh(&mut page);
    undoes(&mut page, &before, &changes);
}

#[test]
fn r154_off_the_target_is_refused_and_changes_nothing() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "1")]);
    let refused = page.send(Request::Apply(Transaction::new(vec![Operation::MoveCells {
        from: sheet,
        rows: (0, 0),
        columns: (0, 0),
        to: sheet,
        at: (crate::limits::GRID_ROWS, 0),
    }])));
    assert!(matches!(refused, Reply::Apply(Err(EngineError::OutOfRange))));
    assert_eq!(shown(&page, &page.cell(sheet, 0, 0)), "1");
}

fn validate(page: &mut Page, at: &Address, rule: ValidationId) {
    page.apply(vec![Operation::SetValidation {
        at: at.clone(),
        validation: Some(rule),
    }]);
}

fn set(page: &mut Page, block: BlockId, row: u32, column: u32, n: f64) {
    let at = page.cell(block, row, column);
    page.apply(vec![Operation::SetValue {
        at,
        value: Value::number(n),
    }]);
}

#[test]
fn r154_a_cells_rule_follows_what_it_reads() {
    use super::line_validations::{check, rule};
    let mut page = Page::new();
    // A1 and A2 at least the cell to their right: one rule, `=$B1` as if
    // the checked cell were A1.
    let sheet = page.grid("Sheet", &[(0, 0, "5"), (1, 0, "5"), (0, 1, "3"), (1, 1, "3")]);
    let at_least = rule(
        &mut page,
        &[("allow", "decimal"), ("op", "at_least"), ("value", "=$B1")],
    );
    let (a1, a2) = (page.cell(sheet, 0, 0), page.cell(sheet, 1, 0));
    validate(&mut page, &a1, at_least);
    validate(&mut page, &a2, at_least);
    let before = fingerprint(page.engine.document_mut());
    // B1 alone moves to D5: A1's rule reads D5, A2's still reads B2.
    let changes = moved(&mut page, sheet, (0, 0), (1, 1), sheet, (4, 3));
    undoes(&mut page, &before, &changes);
    set(&mut page, sheet, 4, 3, 9.0);
    assert_eq!(check(&page, &a1), "fail");
    assert_eq!(check(&page, &a2), "pass");
    set(&mut page, sheet, 1, 1, 7.0);
    assert_eq!(check(&page, &a2), "fail");
    let doc = page.engine.document();
    let (one, two) = (doc.peek(&a1).unwrap().validation, doc.peek(&a2).unwrap().validation);
    assert_ne!(one, two, "the rule split: only A1's place changed");
    same_as_fresh(&mut page);
}

#[test]
fn r154_a_moved_cells_rule_keeps_checking_what_it_checked() {
    use super::line_validations::{check, rule};
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "5"), (0, 2, "3")]);
    let at_least = rule(&mut page, &[("allow", "decimal"), ("op", "at_least"), ("value", "=C1")]);
    let a1 = page.cell(sheet, 0, 0);
    validate(&mut page, &a1, at_least);
    let before = fingerprint(page.engine.document_mut());
    // A1 moves to E3 with its rule, which still reads C1.
    let changes = moved(&mut page, sheet, (0, 0), (0, 0), sheet, (2, 4));
    undoes(&mut page, &before, &changes);
    let e3 = page.cell(sheet, 2, 4);
    assert_eq!(check(&page, &e3), "pass");
    set(&mut page, sheet, 0, 2, 8.0);
    assert_eq!(check(&page, &e3), "fail");
    same_as_fresh(&mut page);
}

#[test]
fn r154_a_whole_lines_rule_follows_only_what_every_cell_reads() {
    use super::line_validations::{check, rule, set_line};
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[(0, 0, "5"), (1, 0, "5"), (0, 1, "3"), (1, 1, "3"), (0, 3, "4")],
    );
    let fixed = rule(
        &mut page,
        &[("allow", "decimal"), ("op", "at_least"), ("value", "=$D$1")],
    );
    set_line(&mut page, sheet, crate::lines::Axis::Columns, 0, Some(fixed));
    let before = fingerprint(page.engine.document_mut());
    // D1, which every cell of column A reads, moves to F8.
    let changes = moved(&mut page, sheet, (0, 0), (3, 3), sheet, (7, 5));
    undoes(&mut page, &before, &changes);
    set(&mut page, sheet, 7, 5, 9.0);
    assert_eq!(check(&page, &page.cell(sheet, 0, 0)), "fail");
    assert_eq!(check(&page, &page.cell(sheet, 1, 0)), "fail");
    same_as_fresh(&mut page);
}
