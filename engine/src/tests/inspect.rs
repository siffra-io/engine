//! R148: arguments a function only inspects. `TESTISREF` and
//! `TESTISFORMULA` are made up for the tests (R59): they look at where their
//! argument points, never at its value.

use super::RemoveProperty;
use super::recalc::Sheet;
use super::wire::Page;
use crate::document::DATA;
use crate::kinds::ErrorKind;
use crate::lines::Axis;
use crate::shapes::shaped;
use crate::*;

fn shown(page: &Page, at: &Address) -> Value {
    page.engine.document().result(at).unwrap().value
}

fn is(value: &Value, want: bool) -> bool {
    matches!(value, Value::Literal(Literal::Boolean(b)) if *b == want)
}

fn cycle(value: &Value) -> bool {
    matches!(value, Value::Error(error) if error.kind == ErrorKind::Cycle)
}

#[test]
fn r148_inspecting_a_reference_is_no_cycle_through_the_byte_api() {
    // The original report: =TESTISREF(A1) in A1 was #CYCLE!.
    let mut page = Page::new();
    let sheet = page.grid(
        "Sheet",
        &[
            (0, 0, "=TESTISREF(A1)"),
            (0, 1, "=TESTISREF(A2)"),
            (1, 0, "=TESTISFORMULA(A2)"),
            (2, 0, "=TESTISREF((A3:B4))"),
        ],
    );
    for (row, column) in [(0, 0), (0, 1), (1, 0), (2, 0)] {
        let value = shown(&page, &page.cell(sheet, row, column));
        assert!(is(&value, true), "{row},{column}: {value:?}");
    }
    // Filled down, each reading itself: one group, still no loop.
    let rows: Vec<Operation> = (4..8)
        .map(|row| Operation::SetFormula {
            at: page.cell(sheet, row, 3),
            text: format!("=TESTISREF(D{})", row + 1),
        })
        .collect();
    page.apply(rows);
    for row in 4..8 {
        assert!(is(&shown(&page, &page.cell(sheet, row, 3)), true), "D{}", row + 1);
    }
    // A real read in the same formula still loops.
    let a1 = page.cell(sheet, 0, 0);
    page.apply(vec![Operation::SetFormula {
        at: a1.clone(),
        text: "=TESTISREF(A1)+A1".into(),
    }]);
    assert!(cycle(&shown(&page, &a1)), "{:?}", shown(&page, &a1));
    // So does a reference inside a calculation, which is read.
    page.apply(vec![Operation::SetFormula {
        at: a1.clone(),
        text: "=TESTISREF(A1+1)".into(),
    }]);
    assert!(cycle(&shown(&page, &a1)));
}

#[test]
fn r148_what_counts_as_a_reference() {
    let mut s = Sheet::new();
    s.put("A1", "=1/0");
    let box_id = s.doc.add_block();
    s.doc.set_block_name(box_id, "Box").unwrap();
    s.doc
        .set_property(box_id, "total", Slot::new(Value::number(9.0)))
        .unwrap();
    let months = s.doc.add_block();
    s.doc.set_block_name(months, "Months").unwrap();
    let list = crate::list::List::from_slots((0..3).map(|n| Slot::new(Value::number(f64::from(n))))).unwrap();
    s.doc.set_property(months, DATA, Slot::new(list.into())).unwrap();
    s.doc.add_named_item("Rate", Slot::new(Value::number(5.0))).unwrap();
    let b2 = s.at("B2");
    s.doc.add_named_reference("Base", b2).unwrap();
    let cases = [
        ("TESTISREF(A1)", true), // an error in it doesn't matter
        ("TESTISREF(A1:A2)", true),
        ("TESTISREF(Box.total)", true),
        ("TESTISREF(Box)", true),
        ("TESTISREF(Months[3])", true),
        ("TESTISREF(Months[2:3])", true),
        ("TESTISREF(Rate)", true),
        ("TESTISREF(Base)", true),
        ("TESTISREF(Box.nothing)", false),
        ("TESTISREF(Months[9])", false),
        ("TESTISREF(Nobody)", false),
        ("TESTISREF(5)", false),
        ("TESTISREF(1+1)", false),
        ("TESTISREF({1,2})", false),
        ("TESTISREF(TESTIF(TRUE,A1,A2))", false), // until IF returns references
        ("TESTISREF(D1#)", false),                // D1 holds no formula
        ("TESTISREF(A1#)", true),                 // A1 does, whatever it answers
        ("TESTISFORMULA(A1)", true),
        ("TESTISFORMULA(A1:B2)", true),
        ("TESTISFORMULA(B2)", false),
        ("TESTISFORMULA(Box.total)", false),
    ];
    for (row, (text, _)) in cases.iter().enumerate() {
        s.put(&format!("F{}", row + 1), &format!("={text}"));
    }
    s.recalc();
    for (row, (text, want)) in cases.iter().enumerate() {
        let value = s.value(&format!("F{}", row + 1));
        assert!(is(&value, *want), "{text}: {value:?}");
    }
}

#[test]
fn r148_what_it_inspects_changes_with_edits() {
    let mut s = Sheet::new();
    s.put("B1", "=TESTISFORMULA(A1)");
    s.put("B2", "=TESTISREF(A1#)");
    s.put("B3", "=TESTISREF(Box.total)");
    s.put("B4", "=TESTISREF(Later)");
    let box_id = s.doc.add_block();
    s.doc.set_block_name(box_id, "Box").unwrap();
    s.recalc();
    for at in ["B1", "B2", "B3", "B4"] {
        assert!(is(&s.value(at), false), "{at}");
    }
    // A1 takes a formula, Box a total, and Later a name.
    s.put("A1", "=2");
    s.recalc();
    assert!(is(&s.value("B1"), true) && is(&s.value("B2"), true));
    s.doc
        .set_property(box_id, "total", Slot::new(Value::number(1.0)))
        .unwrap();
    s.recalc();
    assert!(is(&s.value("B3"), true));
    s.doc.add_named_item("Later", Slot::new(Value::number(1.0))).unwrap();
    s.recalc();
    assert!(is(&s.value("B4"), true));
    // And back.
    s.put("A1", "2");
    s.doc.remove_property(box_id, "total").unwrap();
    s.recalc();
    for at in ["B1", "B2", "B3"] {
        assert!(is(&s.value(at), false), "{at}");
    }
}

#[test]
fn r148_inserted_and_deleted_lines_and_undo() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 2, "1"), (0, 0, "=TESTISREF(C1)")]);
    let a1 = page.cell(sheet, 0, 0);
    page.apply(vec![Operation::InsertLines {
        block: sheet,
        axis: Axis::Columns,
        at: 1,
        count: 1,
    }]);
    let text = |page: &mut Page| match page.ask(Asked::CellInfo(a1.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula,
        other => panic!("{other:?}"),
    };
    assert_eq!(text(&mut page).as_deref(), Some("=TESTISREF(D1)"));
    assert!(is(&shown(&page, &a1), true));
    // Deleting its column leaves `#REF!`, which is no reference.
    page.apply(vec![Operation::DeleteLines {
        block: sheet,
        axis: Axis::Columns,
        at: 3,
        count: 1,
    }]);
    assert!(is(&shown(&page, &a1), false), "{:?}", shown(&page, &a1));
    // A formula typed into B1 of another Grid, then undone.
    let other = page.grid("Other", &[(0, 0, "=TESTISFORMULA(B1)")]);
    let (a1, b1) = (page.cell(other, 0, 0), page.cell(other, 0, 1));
    assert!(is(&shown(&page, &a1), false));
    let changes = page.apply(vec![Operation::SetFormula {
        at: b1,
        text: "=1".into(),
    }]);
    assert!(is(&shown(&page, &a1), true));
    page.send(Request::Undo(changes.record));
    assert!(is(&shown(&page, &a1), false));
}

#[test]
fn r148_an_inspected_reference_hands_over_no_value() {
    let mut s = Sheet::new();
    s.functions = shaped();
    // The stub has nothing to return for an inspected argument (R59a).
    s.functions
        .define(
            "TESTINSPECTSTUB",
            Definition {
                min: 1,
                max: Some(1),
                params: vec![Param {
                    takes: Takes::Inspect,
                    timing: Timing::Eager,
                }],
                body: Some(crate::shapes::stub),
                ..Definition::default()
            },
        )
        .unwrap();
    s.put("A1", "=TESTINSPECTSTUB(A1)");
    s.put("A2", "=TESTINSPECTSTUB(A1)");
    s.put("A3", "=TESTINSPECTSTUB(5)");
    s.recalc();
    for at in ["A1", "A2"] {
        assert!(s.value(at).is_empty(), "{at}: {:?}", s.value(at));
    }
    // A value that isn't a reference is evaluated as ever.
    assert_eq!(s.number("A3"), 5.0);
}
