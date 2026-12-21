//! R141: errors that say why. A reason rides on the error value;
//! cell info sends it with a trace back to where the error started. Every
//! case goes through the byte API.

use super::PushRow;
use super::wire::Page;
use crate::address::Reference;
use crate::list::List;
use crate::names::Named;
use crate::value::Reason;
use crate::wire::answer::ErrorDetail;
use crate::*;

fn detail(page: &mut Page, at: &Address) -> ErrorDetail {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.error.expect("an error"),
        other => panic!("cell info: {other:?}"),
    }
}

fn no_error(page: &mut Page, at: &Address) {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => assert!(info.error.is_none(), "{:?}", info.error),
        other => panic!("cell info: {other:?}"),
    }
}

fn text(value: &str) -> Literal {
    Literal::Text(value.into())
}

fn reason(code: &str, function: Option<&str>, argument: u32, values: Vec<Literal>) -> Option<Reason> {
    let mut reason = Reason::new(code);
    reason.function = function.map(Into::into);
    reason.argument = argument;
    reason.values = values;
    Some(reason)
}

fn set_formula(page: &mut Page, at: &Address, text: &str) -> Changes {
    page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: text.into(),
    }])
}

/// A block `name` whose `data` is a Table with the given fields and rows of
/// numbers.
fn table(page: &mut Page, name: &str, fields: &[&str], rows: &[&[f64]]) -> (BlockId, Address) {
    let mut value = Table::new(fields).unwrap();
    for row in rows {
        value
            .push_row(row.iter().map(|&n| Slot::new(Value::number(n))).collect())
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: name.into(),
        },
    ]);
    let Made::Block(id) = changes.made[0] else { panic!() };
    (id, Address::block(id).then(Step::Key(data)))
}

#[test]
fn r141_an_a1_reference_in_a_table_says_a1_in_table() {
    let mut page = Page::new();
    let (_, data) = table(&mut page, "Orders", &["Price", "Total"], &[&[2.0, 0.0]]);
    let total = data.then(Step::Field(crate::table::FieldId(1), 0));
    set_formula(&mut page, &total, "=A1");
    let error = detail(&mut page, &total);
    assert_eq!(error.kind, ErrorKind::Ref);
    assert_eq!(error.reason, reason("a1_in_table", None, 0, vec![text("A1")]));
    assert_eq!(error.origin.as_ref(), Some(&total));
    assert_eq!(error.trace, vec![total.clone()]);
    assert!(!error.cut);
    // A range of cells is A1 too, written as it was.
    set_formula(&mut page, &total, "=TESTSUM(C3:D4)");
    let error = detail(&mut page, &total);
    assert_eq!(error.reason, reason("a1_in_table", None, 0, vec![text("C3:D4")]));
}

#[test]
fn r141_an_unknown_function_or_name_says_unknown_name() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 1, "=SUMM(C2)"), (1, 1, "=Taxx*2")]);
    let (b1, b2) = (page.cell(sheet, 0, 1), page.cell(sheet, 1, 1));
    let error = detail(&mut page, &b1);
    assert_eq!(error.kind, ErrorKind::Name);
    assert_eq!(error.reason, reason("unknown_name", None, 0, vec![text("SUMM")]));
    assert_eq!(error.origin.as_ref(), Some(&b1));
    let error = detail(&mut page, &b2);
    assert_eq!(error.reason, reason("unknown_name", None, 0, vec![text("Taxx")]));
    assert_eq!(error.trace, vec![b2.clone()]);
}

#[test]
fn r141_a_function_sets_its_reason_with_call_fail() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "=TESTFAIL(\"X\")")]);
    let a1 = page.cell(sheet, 0, 0);
    let error = detail(&mut page, &a1);
    assert_eq!(error.kind, ErrorKind::NotAvailable);
    assert_eq!(error.reason, reason("not_found", Some("TESTFAIL"), 1, vec![text("X")]));
    assert_eq!(error.origin.as_ref(), Some(&a1));
    // Only plain values are kept, at most four.
    let kept = (0..6).fold(Reason::new("x"), |r, n| r.with(Value::number(n as f64)));
    assert_eq!(kept.values.len(), 4);
    let list = Value::from(List::from_slots([Slot::new(Value::number(1.0))]).unwrap());
    assert!(Reason::new("x").with(list).with(Value::Empty).values.is_empty());
}

/// The proposal's example: Summary!C9 `=C5*2`, C5 `=TESTSUM(Orders[Price])`,
/// and Orders[Price] row 3 fails.
#[test]
fn r141_the_trace_runs_from_the_cell_back_to_the_start_through_a_range() {
    let mut page = Page::new();
    let (_, data) = table(
        &mut page,
        "Orders",
        &["Name", "Price"],
        &[&[1.0, 4.0], &[2.0, 5.0], &[3.0, 0.0]],
    );
    let price3 = data.then(Step::Field(crate::table::FieldId(1), 2));
    set_formula(&mut page, &price3, "=TESTFAIL(\"X\")");
    let summary = page.grid("Summary", &[(4, 2, "=TESTSUM(Orders[Price])"), (8, 2, "=C5*2")]);
    let (c5, c9) = (page.cell(summary, 4, 2), page.cell(summary, 8, 2));
    let error = detail(&mut page, &c9);
    assert_eq!(error.trace, vec![c9.clone(), c5.clone(), price3.clone()]);
    assert!(!error.cut);
    // Forwarded, it keeps its reason and start.
    assert_eq!(error.origin.as_ref(), Some(&price3));
    assert_eq!(error.reason, reason("not_found", Some("TESTFAIL"), 1, vec![text("X")]));
}

#[test]
fn r141_a_range_steps_to_the_first_cell_holding_the_error_in_reading_order() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 1, "=TESTFAIL(\"late\")"),
            (1, 0, "=TESTFAIL(\"early\")"),
            (2, 0, "=TESTSUM(A1:B2)"),
        ],
    );
    let (b1, a3) = (page.cell(sheet, 0, 1), page.cell(sheet, 2, 0));
    let error = detail(&mut page, &a3);
    // TESTSUM keeps the first error it reads: B1 comes before A2.
    assert_eq!(error.trace, vec![a3.clone(), b1.clone()]);
    assert_eq!(
        error.reason,
        reason("not_found", Some("TESTFAIL"), 1, vec![text("late")])
    );
}

#[test]
fn r141_an_error_inside_a_list_traces_down_to_the_item() {
    let mut page = Page::new();
    let plan = page.grid("Plan", &[]);
    let cells = page.engine.document_mut().keys.intern("cells");
    let list = List::from_slots([1.0, 2.0, 3.0].map(|n| Slot::new(Value::number(n)))).unwrap();
    let property = Address::block(plan).then(Step::Key(cells));
    page.apply(vec![Operation::SetProperty {
        at: property.clone(),
        slot: Slot::new(list.into()),
    }]);
    let item = property.then(Step::Item(1));
    set_formula(&mut page, &item, "=TESTFAIL(2)");
    let sheet = page.grid("Sheet", &[(0, 0, "=TESTSUM(Plan.cells)"), (0, 1, "=Plan.cells[2]")]);
    let (a1, b1) = (page.cell(sheet, 0, 0), page.cell(sheet, 0, 1));
    let error = detail(&mut page, &a1);
    assert_eq!(error.trace, vec![a1.clone(), item.clone()]);
    assert_eq!(error.origin.as_ref(), Some(&item));
    let error = detail(&mut page, &b1);
    assert_eq!(error.trace, vec![b1.clone(), item.clone()]);
}

#[test]
fn r141_a_spilled_cell_steps_to_the_formula_that_spilled_it() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[(0, 1, "1"), (1, 1, "=TESTFAIL(\"B2\")"), (0, 0, "=TESTSPILL(B1:B2)")],
    );
    let (a1, a2, b2) = (page.cell(sheet, 0, 0), page.cell(sheet, 1, 0), page.cell(sheet, 1, 1));
    let error = detail(&mut page, &a2);
    assert_eq!(error.trace, vec![a2.clone(), a1.clone(), b2.clone()]);
    assert_eq!(error.origin.as_ref(), Some(&b2));
    // `A1#` reads the whole spill.
    let c1 = page.cell(sheet, 0, 2);
    set_formula(&mut page, &c1, "=TESTSUM(A1#)");
    assert_eq!(detail(&mut page, &c1).trace, vec![c1.clone(), a1.clone(), b2.clone()]);
}

#[test]
fn r141_a_step_through_a_name_shows_the_name_then_where_it_points() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 3, "=TESTFAIL(\"rate\")"), (0, 4, "=Rates*2")]);
    let (d1, e1) = (page.cell(sheet, 0, 3), page.cell(sheet, 0, 4));
    page.apply(vec![Operation::AddName {
        name: "Rates".into(),
        content: Named::Reference(Reference::new(d1.clone())),
    }]);
    let Some(crate::names::Owner::Name(rates)) = page.engine.document().namespace().owner("Rates") else {
        panic!("Rates is a name");
    };
    // E1 was #NAME? until Rates existed; now it reads D1 through Rates.
    let error = detail(&mut page, &e1);
    assert_eq!(error.trace, vec![e1.clone(), Address::name(rates), d1.clone()]);
    assert_eq!(
        error.reason,
        reason("not_found", Some("TESTFAIL"), 1, vec![text("rate")])
    );
}

#[test]
fn r141_a_trace_keeps_31_steps_and_the_start_and_says_it_was_cut() {
    let mut page = Page::new();
    let mut cells = vec![(0, 0, "=TESTFAIL(1)".to_string())];
    for row in 1..40u32 {
        cells.push((row, 0, format!("=A{row}+1")));
    }
    let cells: Vec<(u32, u32, &str)> = cells.iter().map(|(r, c, t)| (*r, *c, t.as_str())).collect();
    let sheet = page.grid("Sheet", &cells);
    let last = page.cell(sheet, 39, 0);
    let error = detail(&mut page, &last);
    assert_eq!(error.trace.len(), 32);
    assert!(error.cut);
    let expected: Vec<Address> = (9..40u32)
        .rev()
        .map(|row| page.cell(sheet, row, 0))
        .chain([page.cell(sheet, 0, 0)])
        .collect();
    assert_eq!(error.trace, expected);
    // 32 steps exactly fit.
    let fits = page.cell(sheet, 31, 0);
    let error = detail(&mut page, &fits);
    assert_eq!(error.trace.len(), 32);
    assert!(!error.cut);
}

#[test]
fn r141_a_name_that_comes_to_exist_clears_the_error() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "=Taxx*2")]);
    let a1 = page.cell(sheet, 0, 0);
    assert_eq!(detail(&mut page, &a1).kind, ErrorKind::Name);
    page.apply(vec![Operation::AddName {
        name: "Taxx".into(),
        content: Named::Value(Slot::new(Value::number(3.0))),
    }]);
    no_error(&mut page, &a1);
    assert_eq!(
        format!("{:?}", page.engine.document().result(&a1).unwrap().value),
        format!("{:?}", Value::number(6.0))
    );
}

#[test]
fn r141_undo_and_redo_bring_the_error_and_its_reason_back() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "=TESTFAIL(\"X\")"), (0, 1, "=A1*2")]);
    let (a1, b1) = (page.cell(sheet, 0, 0), page.cell(sheet, 0, 1));
    let before = detail(&mut page, &b1);
    let changes = page.apply(vec![Operation::SetValue {
        at: a1.clone(),
        value: Value::number(4.0),
    }]);
    no_error(&mut page, &b1);
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    let after = detail(&mut page, &b1);
    assert_eq!(after.reason, before.reason);
    assert_eq!(after.trace, vec![b1.clone(), a1.clone()]);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    no_error(&mut page, &b1);
}

#[test]
fn r141_a_reason_never_changes_a_result() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 0, "=TESTFAIL(1)"),
            (1, 0, "=1/0"),
            (0, 1, "=TESTIF(A1=A1,1,2)"),
            (1, 1, "=A1=A2"),
        ],
    );
    let doc = page.engine.document();
    let shown = |row, column| format!("{:?}", doc.result(&page.cell(sheet, row, column)).unwrap().value);
    // An error passes through comparisons and conditions by its kind alone.
    assert!(shown(0, 1).contains("NotAvailable"), "{}", shown(0, 1));
    assert!(shown(1, 1).contains("NotAvailable"), "{}", shown(1, 1));
}

#[test]
fn r141_errors_the_engine_makes_without_a_reason_send_none() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "=1/0"), (0, 1, "=A1+1")]);
    let (a1, b1) = (page.cell(sheet, 0, 0), page.cell(sheet, 0, 1));
    let error = detail(&mut page, &b1);
    assert_eq!(error.kind, ErrorKind::Div0);
    assert_eq!(error.reason, None);
    assert_eq!(error.trace, vec![b1.clone(), a1.clone()]);
}

/// R157: the reason an error value carries, read back from an evaluate
/// answer's bytes.
fn evaluated(page: &mut Page, text: &str, at: &Address) -> Value {
    match page.ask(Asked::Evaluate {
        text: text.into(),
        at: at.clone(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(crate::wire::answer::Evaluation { value, .. })) => value,
        other => panic!("evaluate: {other:?}"),
    }
}

fn reason_of(value: &Value) -> Option<Reason> {
    match value {
        Value::Error(error) => error.reason.as_deref().cloned(),
        other => panic!("not an error: {other:?}"),
    }
}

#[test]
fn r157_a_preview_carries_the_reason_with_the_error() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[]);
    let a1 = page.cell(sheet, 0, 0);
    let value = evaluated(&mut page, "=NOSUCH(1)", &a1);
    assert_eq!(reason_of(&value), reason("unknown_name", None, 0, vec![text("NOSUCH")]));
    let value = evaluated(&mut page, "=TESTFAIL(\"X\")", &a1);
    assert_eq!(
        reason_of(&value),
        reason("not_found", Some("TESTFAIL"), 1, vec![text("X")])
    );
    // An error with no reason comes back with none.
    assert_eq!(reason_of(&evaluated(&mut page, "=1/0", &a1)), None);
}

#[test]
fn r157_an_error_inside_a_list_keeps_its_reason() {
    let mut page = Page::new();
    let plan = page.grid("Plan", &[]);
    let cells = page.engine.document_mut().keys.intern("cells");
    let list = List::from_slots([1.0, 2.0, 3.0].map(|n| Slot::new(Value::number(n)))).unwrap();
    let property = Address::block(plan).then(Step::Key(cells));
    page.apply(vec![Operation::SetProperty {
        at: property.clone(),
        slot: Slot::new(list.into()),
    }]);
    set_formula(&mut page, &property.clone().then(Step::Item(1)), "=TESTFAIL(2)");
    let a1 = page.cell(plan, 0, 0);
    let Value::List(list) = evaluated(&mut page, "=Plan.cells", &a1) else {
        panic!("a List")
    };
    let item = list.iter().nth(1).and_then(Slot::value).cloned().expect("item 2");
    assert_eq!(
        reason_of(&item),
        reason("not_found", Some("TESTFAIL"), 1, vec![Literal::Number(2.0)])
    );
}

#[test]
fn r157_the_window_sends_each_errors_reason_by_its_place() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (0, 1, "=NOSUCH(1)"),
            (0, 2, "=1/0"),
            (1, 0, "=TESTFAIL(5)"),
        ],
    );
    let Ok(Answer::Window(window)) = page.ask(Asked::Window(WindowAsk {
        block: sheet,
        rows: (0, 1),
        columns: (0, 2),
        lanes: 0,
    })) else {
        panic!("window")
    };
    // Filled in reading order: A1, B1, C1, A2. Only B1 and A2 say why.
    assert_eq!(window.positions, [0, 1, 2, 3]);
    let reasons: Vec<(u32, String)> = window
        .reasons
        .iter()
        .map(|(place, reason)| (*place, reason.code.to_string()))
        .collect();
    assert_eq!(reasons, [(1, "unknown_name".into()), (3, "not_found".into())]);
}

#[test]
fn r157_a_reason_says_the_kind_it_received_when_it_cant_show_the_value() {
    let mut page = Page::new();
    let plan = page.grid("Plan", &[]);
    let cells = page.engine.document_mut().keys.intern("cells");
    let list = List::from_slots([Slot::new(Value::number(1.0))]).unwrap();
    page.apply(vec![Operation::SetProperty {
        at: Address::block(plan).then(Step::Key(cells)),
        slot: Slot::new(list.into()),
    }]);
    let a1 = page.cell(plan, 0, 0);
    let got = reason_of(&evaluated(&mut page, "=TESTFAIL(Plan.cells)", &a1)).expect("a reason");
    assert_eq!(got.received, Some(ValueKind::List));
    assert!(got.values.is_empty());
    let got = reason_of(&evaluated(&mut page, "=TESTFAIL(Plan)", &a1)).expect("a reason");
    assert_eq!(got.received, Some(ValueKind::Object));
    // A plain value is shown, so no kind is noted.
    let got = reason_of(&evaluated(&mut page, "=TESTFAIL(3)", &a1)).expect("a reason");
    assert_eq!(got.received, None);
    assert_eq!(got.values, [Literal::Number(3.0)]);
}

#[test]
fn r232_a_property_that_was_never_there_says_missing_property() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Calc",
        &[
            (0, 0, "=Calc.nothere"),
            (1, 0, "=this.nothere+1"),
            (2, 0, "=Calc.rate"),
            (3, 0, "=Calc.box.inside"),
            (4, 0, "=Calc.box.nothere"),
            (5, 0, "=TESTSUM(Calc.nothere)"),
        ],
    );
    let keys = &mut page.engine.document_mut().keys;
    let (rate, r#box) = (keys.intern("rate"), keys.intern("box"));
    let mut inside = Object::new();
    inside.set("inside", Slot::new(Value::number(3.0))).unwrap();
    page.apply(vec![
        Operation::SetProperty {
            at: Address::block(sheet).then(Step::Key(rate)),
            slot: Slot::new(Value::number(0.2)),
        },
        Operation::SetProperty {
            at: Address::block(sheet).then(Step::Key(r#box)),
            slot: Slot::new(inside.into()),
        },
    ]);
    for (row, name) in [(0, "nothere"), (1, "nothere"), (4, "nothere"), (5, "nothere")] {
        let at = page.cell(sheet, row, 0);
        let error = detail(&mut page, &at);
        assert_eq!(error.kind, ErrorKind::Ref, "row {row}");
        assert_eq!(
            error.reason,
            reason("missing_property", None, 0, vec![text(name)]),
            "row {row}"
        );
        assert_eq!(error.origin.as_ref(), Some(&at));
    }
    // A property that is there, and one inside an Object, read as ever.
    for row in [2, 3] {
        let at = page.cell(sheet, row, 0);
        no_error(&mut page, &at);
    }
}

#[test]
fn r232_a_deleted_block_keeps_ref_with_no_reason() {
    let mut page = Page::new();
    let other = page.grid("Other", &[(0, 0, "1")]);
    let sheet = page.grid("Calc", &[(0, 0, "=Other.rate"), (1, 0, "=Other!A1#")]);
    page.apply(vec![Operation::RemoveBlock { block: other }]);
    for row in [0, 1] {
        let at = page.cell(sheet, row, 0);
        let error = detail(&mut page, &at);
        assert_eq!(error.kind, ErrorKind::Ref);
        assert_eq!(error.reason, None, "row {row}");
    }
}

#[test]
fn r232_a_spill_reference_to_a_cell_that_does_not_spill_says_not_a_spill() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Calc",
        &[
            (0, 1, "5"),
            (0, 2, "=TESTSPILL(TESTSEQ(3))"),
            (0, 4, "=B1#"),
            (1, 4, "=TESTSUM(B1#)"),
            (2, 4, "=TESTSUM(C1#)"),
            (3, 4, "=$B$1#+1"),
            (4, 4, "=Z9#"),
        ],
    );
    for (row, cell) in [(0, "B1"), (1, "B1"), (3, "$B$1"), (4, "Z9")] {
        let at = page.cell(sheet, row, 4);
        let error = detail(&mut page, &at);
        assert_eq!(error.kind, ErrorKind::Ref, "row {row}");
        assert_eq!(
            error.reason,
            reason("not_a_spill", None, 0, vec![text(cell)]),
            "row {row}"
        );
    }
    // A cell that spills reads as ever.
    let at = page.cell(sheet, 2, 4);
    no_error(&mut page, &at);
}
