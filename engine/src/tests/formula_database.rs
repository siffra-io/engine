//! R189: typed database filtering through the normal byte requests.
use super::PushRow;
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

const NAMES: &[&str] = &[
    "DSUM", "DCOUNT", "DCOUNTA", "DAVERAGE", "DMAX", "DMIN", "DGET", "DPRODUCT", "DSTDEV", "DSTDEVP", "DVAR", "DVARP",
];

fn fixture() -> (Page, BlockId, Address) {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "Region"),
            (0, 1, "Amount"),
            (0, 2, "Units"),
            (1, 0, "West"),
            (1, 1, "10"),
            (1, 2, "1"),
            (2, 0, "East"),
            (2, 1, "20"),
            (2, 2, "2"),
            (3, 0, "West"),
            (3, 1, "30"),
            (3, 2, "3"),
            (0, 5, "Region"),
            (1, 5, "West"),
        ],
    );
    let at = page.cell(block, 0, 10);
    (page, block, at)
}

#[test]
fn r189_database_reductions_and_fields_use_the_typed_plain_contracts() {
    let (mut page, _, at) = fixture();
    for (name, expected) in [
        ("DSUM", 40.0),
        ("DCOUNT", 2.0),
        ("DCOUNTA", 2.0),
        ("DAVERAGE", 20.0),
        ("DMAX", 30.0),
        ("DMIN", 10.0),
        ("DPRODUCT", 300.0),
        ("DSTDEV", 200.0_f64.sqrt()),
        ("DSTDEVP", 10.0),
        ("DVAR", 200.0),
        ("DVARP", 100.0),
    ] {
        let value = evaluate(&mut page, &at, &format!("={name}(A1:C4,\"Amount\",F1:F2)"));
        assert!(
            matches!(value,Value::Literal(Literal::Number(n)) if (n-expected).abs()<1e-11),
            "{name}: {value:?}"
        );
    }
    for name in NAMES {
        for field in ["TRUE", "[2]", "0", "4", "\"Missing\""] {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}(A1:C4,{field},F1:F2)")).error_kind(),
                Some(ErrorKind::Value)
            );
        }
    }
    number(&evaluate(&mut page, &at, "=DSUM(A1:C4,2.9,F1:F2)"), 40.0);
    assert_eq!(
        evaluate(&mut page, &at, "=DGET(A1:C4,2,F1:F2)").error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r189_database_criteria_keep_typed_matching_and_count_each_record_once() {
    let (mut page, block, at) = fixture();
    page.apply(vec![
        Operation::SetValue {
            at: page.cell(block, 2, 5),
            value: Value::text("West"),
        },
        Operation::SetValue {
            at: page.cell(block, 0, 7),
            value: Value::text("Units"),
        },
        Operation::SetValue {
            at: page.cell(block, 1, 7),
            value: Value::text("1"),
        },
    ]);
    number(&evaluate(&mut page, &at, "=DSUM(A1:C4,2,F1:F3)"), 40.0);
    number(&evaluate(&mut page, &at, "=DCOUNT(A1:C4,2,H1:H2)"), 0.0);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 7),
        value: Value::text(">1"),
    }]);
    number(&evaluate(&mut page, &at, "=DSUM(A1:C4,2,H1:H2)"), 50.0);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 2, 5),
        value: Value::Empty,
    }]);
    number(&evaluate(&mut page, &at, "=DSUM(A1:C4,2,F1:F3)"), 60.0);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 5),
        value: Value::text("Computed"),
    }]);
    let Value::Error(error) = evaluate(&mut page, &at, "=DSUM(A1:C4,2,F1:F2)") else {
        panic!("expected error")
    };
    assert_eq!(error.kind, ErrorKind::Value);
    assert_eq!(
        error.reason.as_ref().unwrap().code.as_ref(),
        "unsupported_computed_criteria"
    );
}

#[test]
fn r189_database_results_follow_edits_and_undo_and_keep_counting_errors_typed() {
    let (mut page, block, at) = fixture();
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 8),
        text: "=DSUM(A1:C4,2,F1:F2)".into(),
    }]);
    number(&evaluate(&mut page, &at, "=I1"), 40.0);
    let changed = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 1),
        value: Value::text("note"),
    }]);
    assert_eq!(evaluate(&mut page, &at, "=I1").error_kind(), Some(ErrorKind::Value));
    number(&evaluate(&mut page, &at, "=DCOUNT(A1:C4,2,F1:F2)"), 1.0);
    number(&evaluate(&mut page, &at, "=DCOUNTA(A1:C4,2,F1:F2)"), 2.0);
    assert!(matches!(page.send(Request::Undo(changed.record)), Reply::Undo(Ok(_))));
    number(&evaluate(&mut page, &at, "=I1"), 40.0);
    assert!(evaluate(&mut page, &at, "=I2").is_empty());
}

#[test]
fn r189_table_databases_and_criteria_read_computed_fields_and_follow_history() {
    let (mut page, sheet, at) = fixture();
    let orders = page.grid("Orders", &[]);
    let filters = page.grid("Filters", &[]);
    let data = page.engine.document_mut().keys.intern("data");
    let mut table = Table::new(&["Region", "Amount"]).unwrap();
    let region = table.field_id("Region").unwrap();
    let amount = table.field_id("Amount").unwrap();
    for (name, value) in [("West", 10.0), ("East", 20.0)] {
        table
            .push_row(vec![Slot::new(Value::text(name)), Slot::new(Value::number(value))])
            .unwrap();
    }
    let mut criteria = Table::new(&["Region"]).unwrap();
    let criterion = criteria.field_id("Region").unwrap();
    criteria.push_row(vec![Slot::new(Value::text("West"))]).unwrap();
    let table_at = Address::block(orders).then(Step::Key(data));
    page.apply(vec![
        Operation::SetProperty {
            at: table_at.clone(),
            slot: Slot::new(table.into()),
        },
        Operation::SetProperty {
            at: Address::block(filters).then(Step::Key(data)),
            slot: Slot::new(criteria.into()),
        },
        Operation::SetFormula {
            at: page.cell(sheet, 0, 8),
            text: "=DSUM(Orders,\"Amount\",Filters)".into(),
        },
    ]);
    number(&evaluate(&mut page, &at, "=I1"), 10.0);
    let changed = page.apply(vec![
        Operation::SetValue {
            at: table_at.clone().then(Step::Field(region, 1)),
            value: Value::text("West"),
        },
        Operation::SetValue {
            at: table_at.clone().then(Step::Field(amount, 1)),
            value: Value::number(50.0),
        },
    ]);
    number(&evaluate(&mut page, &at, "=I1"), 60.0);
    assert!(matches!(page.send(Request::Undo(changed.record)), Reply::Undo(Ok(_))));
    number(&evaluate(&mut page, &at, "=I1"), 10.0);
    page.apply(vec![Operation::SetFormula {
        at: table_at.then(Step::Field(amount, 0)),
        text: "=Sheet!B2*2".into(),
    }]);
    number(&evaluate(&mut page, &at, "=I1"), 20.0);
    page.apply(vec![Operation::SetValue {
        at: page.cell(sheet, 1, 1),
        value: Value::number(9.0),
    }]);
    number(&evaluate(&mut page, &at, "=I1"), 18.0);
    page.apply(vec![Operation::SetValue {
        at: Address::block(filters)
            .then(Step::Key(data))
            .then(Step::Field(criterion, 0)),
        value: Value::text("East"),
    }]);
    number(&evaluate(&mut page, &at, "=I1"), 20.0);
}
