//! R158: cell info answers any slot's flags and the validation that
//! applies, as the window's lanes do for a cell, so a Property (a form's
//! field) shows whether it passes its validation. Every case goes through
//! the byte API.

use super::line_validations::{rule, set_line};
use super::wire::Page;
use crate::lines::Axis;
use crate::wire::answer::CellInfo;
use crate::wire::codes::{flag, lane};
use crate::*;

fn info(page: &mut Page, at: &Address) -> CellInfo {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info,
        other => panic!("cell info: {other:?}"),
    }
}

/// A block Inputs with a Property `growth` holding `value`.
fn growth(page: &mut Page, value: f64) -> Address {
    let key = page.engine.document_mut().keys.intern("growth");
    let made = page.apply(vec![Operation::AddBlock]);
    let Made::Block(block) = made.made[0] else { panic!() };
    let at = Address::block(block).then(Step::Key(key));
    page.apply(vec![Operation::SetValue {
        at: at.clone(),
        value: Value::number(value),
    }]);
    at
}

#[test]
fn r158_a_property_answers_whether_it_passes_its_validation() {
    let mut page = Page::new();
    let at = growth(&mut page, 0.8);
    assert_eq!(info(&mut page, &at).flags, 0);
    assert_eq!(info(&mut page, &at).validation, None);
    let at_most = rule(&mut page, &[("allow", "decimal"), ("op", "at_most"), ("value", "0.5")]);
    page.apply(vec![Operation::SetValidation {
        at: at.clone(),
        validation: Some(at_most),
    }]);
    let answer = info(&mut page, &at);
    assert_eq!(answer.flags, flag::FAILS_VALIDATION);
    assert_eq!(answer.validation, Some(at_most));
    page.apply(vec![Operation::SetValue {
        at: at.clone(),
        value: Value::number(0.3),
    }]);
    assert_eq!(info(&mut page, &at).flags, 0);
    // A formula's result is checked too, and the slot says it is a formula.
    page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: "=0.4*2".into(),
    }]);
    assert_eq!(info(&mut page, &at).flags, flag::FAILS_VALIDATION | flag::FORMULA);
}

#[test]
fn r158_a_rule_reading_another_slot_follows_it() {
    let mut page = Page::new();
    let at = growth(&mut page, 0.3);
    let sheet = page.grid("Limits", &[(0, 0, "0.5")]);
    let below = rule(
        &mut page,
        &[("allow", "decimal"), ("op", "at_most"), ("value", "=Limits!A1")],
    );
    page.apply(vec![Operation::SetValidation {
        at: at.clone(),
        validation: Some(below),
    }]);
    assert_eq!(info(&mut page, &at).flags, 0);
    page.apply(vec![Operation::SetValue {
        at: page.cell(sheet, 0, 0),
        value: Value::number(0.1),
    }]);
    assert_eq!(info(&mut page, &at).flags, flag::FAILS_VALIDATION);
}

/// Every cell of a window answers the same flags and validation through
/// cell info: formulas, a spill, a comment, a cell's own validation and a
/// column's.
#[test]
fn r158_cell_info_agrees_with_the_window_on_every_cell() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 0, "=TESTSPILL({1;2;3})"),
            (0, 1, "7"),
            (1, 1, "12"),
            (2, 2, "=B1+1"),
            (3, 2, "hello"),
        ],
    );
    let small = rule(&mut page, &[("allow", "whole"), ("op", "less"), ("value", "10")]);
    let short = rule(&mut page, &[("allow", "text_length"), ("op", "less"), ("value", "3")]);
    set_line(&mut page, sheet, Axis::Columns, 2, Some(small));
    page.apply(vec![
        Operation::SetValidation {
            at: page.cell(sheet, 3, 2),
            validation: Some(short),
        },
        Operation::AddComment {
            anchor: page.cell(sheet, 2, 2),
            message: {
                let mut message = Object::new();
                for (key, value) in [("content", "check"), ("person", "Siffra"), ("timestamp", "2026-11-07")] {
                    message.set(key, Slot::new(Value::text(value))).unwrap();
                }
                message
            },
        },
    ]);
    let window = match page.ask(Asked::Window(crate::wire::request::WindowAsk {
        block: sheet,
        rows: (0, 4),
        columns: (0, 3),
        lanes: lane::ALL,
    })) {
        Ok(Answer::Window(window)) => window,
        other => panic!("window: {other:?}"),
    };
    let flags = window.flags.clone().unwrap();
    let validations = window.validations.clone().unwrap();
    let mut seen = 0;
    for (i, &position) in window.positions.iter().enumerate() {
        let (row, column) = (position / 4, position % 4);
        let at = page.cell(sheet, row, column);
        let answer = info(&mut page, &at);
        assert_eq!(answer.flags, flags[i], "flags of row {row} column {column}");
        assert_eq!(
            answer.validation.map_or(0, |id| id.0),
            validations[i],
            "validation of row {row} column {column}"
        );
        seen |= flags[i];
    }
    // The example covers every bit but stale.
    assert_eq!(
        seen,
        flag::FAILS_VALIDATION | flag::UNDER_SPILL | flag::HAS_COMMENT | flag::FORMULA
    );
    // A blank cell no window lists still answers its column's validation.
    let at = page.cell(sheet, 9, 2);
    let blank = info(&mut page, &at);
    assert_eq!((blank.flags, blank.validation), (0, Some(small)));
}

#[test]
fn r158_a_whole_block_or_its_data_answers_no_flags() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "1")]);
    let answer = info(&mut page, &Address::block(sheet));
    assert_eq!((answer.flags, answer.validation), (0, None));
}
