//! R205: modes and grouping arithmetic, including independently calculated totals.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn page() -> (Page, Address) {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let at = p.cell(block, 0, 9);
    (p, at)
}

#[test]
fn r205_hierarchy_subtotals_and_grand_totals_include_original_records() {
    let (mut p, at) = page();
    for (depth, expected) in [(0, 4), (1, 5), (2, 7), (-2, 7)] {
        let result = evaluate(
            &mut p,
            &at,
            &format!(
                "=GROUPBY({{\"B\",\"y\";\"A\",\"z\";\"B\",\"x\";\"A\",\"y\";\"A\",\"z\";\"B\",\"x\"}},[10,20,30,40,50,60],SUM,0,{depth})"
            ),
        );
        let Value::Array(array) = &result else { panic!("Array") };
        assert_eq!(array.rows(), expected);
        if depth == 2 {
            number(&crate::ops::item(&result, 2, 2), 110.0);
            number(&crate::ops::item(&result, 5, 2), 100.0);
            number(&crate::ops::item(&result, 6, 2), 210.0);
            assert!(
                matches!(crate::ops::item(&result,6,0),Value::Literal(Literal::Text(text)) if text.as_ref()=="Grand Total")
            );
        }
        if depth == -2 {
            number(&crate::ops::item(&result, 0, 2), 210.0);
        }
    }
    let result = evaluate(
        &mut p,
        &at,
        "=GROUPBY({\"a\",\"x\";\"a\",\"x\";\"a\",\"y\"},[2,4,12],AVERAGE,0,2)",
    );
    number(&crate::ops::item(&result, 2, 2), 6.0);
    number(&crate::ops::item(&result, 3, 2), 6.0);
}

#[test]
fn r205_multivalue_pivot_totals_are_aggregations_not_sums_of_displayed_means() {
    let (mut p, at) = page();
    let result = evaluate(
        &mut p,
        &at,
        "=PIVOTBY([\"a\",\"a\",\"b\"],[1,2,1],{2,20;4,40;8,80},AVERAGE,0,1,,1)",
    );
    number(&crate::ops::item(&result, 1, 5), 3.0);
    number(&crate::ops::item(&result, 1, 6), 30.0);
    number(&crate::ops::item(&result, 2, 5), 8.0);
    number(&crate::ops::item(&result, 2, 6), 80.0);
    number(&crate::ops::item(&result, 3, 5), 14.0 / 3.0);
    number(&crate::ops::item(&result, 3, 6), 140.0 / 3.0);
}

#[test]
fn r205_two_argument_callbacks_receive_the_selected_relative_scope() {
    let (mut p, at) = page();
    for (relative, expected) in [
        (0, 50.0 / 60.0),
        (1, 50.0 / 70.0),
        (2, 50.0 / 210.0),
        (3, 50.0 / 70.0),
        (4, 1.0),
    ] {
        let result = evaluate(
            &mut p,
            &at,
            &format!(
                "=PIVOTBY({{\"B\",\"y\";\"A\",\"z\";\"B\",\"x\";\"A\",\"y\";\"A\",\"z\";\"B\",\"x\"}},{{2024,\"Q1\";2024,\"Q2\";2025,\"Q1\";2025,\"Q2\";2024,\"Q1\";2025,\"Q1\"}},[10,20,30,40,50,60],LAMBDA(part,whole,SUM(part)/SUM(whole)),0,2,,2,,,{relative})"
            ),
        );
        number(&crate::ops::item(&result, 3, 2), expected);
    }
}

#[test]
fn r205_table_relationship_and_value_sorting_have_distinct_group_order() {
    let (mut p, at) = page();
    let hierarchy = evaluate(&mut p, &at, "=GROUPBY({\"A\",\"z\";\"B\",\"a\"},[2,1],SUM,0,0,2,,0)");
    let table = evaluate(&mut p, &at, "=GROUPBY({\"A\",\"z\";\"B\",\"a\"},[2,1],SUM,0,0,2,,1)");
    assert!(matches!(crate::ops::item(&hierarchy,0,0),Value::Literal(Literal::Text(text)) if text.as_ref()=="A"));
    assert!(matches!(crate::ops::item(&table,0,0),Value::Literal(Literal::Text(text)) if text.as_ref()=="B"));
    let value = evaluate(
        &mut p,
        &at,
        "=GROUPBY([\"a\",\"b\",\"b\"],[100,2,3],HSTACK(SUM,COUNT),0,0,3)",
    );
    number(&crate::ops::item(&value, 1, 2), 1.0);
    let invalid = evaluate(&mut p, &at, "=GROUPBY({\"A\",\"z\";\"B\",\"a\"},[2,1],SUM,0,0,{1,1})");
    assert_eq!(invalid.error_kind(), Some(ErrorKind::Value));
}

#[test]
fn r205_list_and_array_function_vectors_keep_their_orientation() {
    let (mut p, at) = page();
    let horizontal = evaluate(&mut p, &at, "=GROUPBY([1,2],[10,20],HSTACK(SUM,COUNT),0,0)");
    let vertical = evaluate(&mut p, &at, "=GROUPBY([1,2],[10,20],VSTACK(SUM,COUNT),0,0)");
    let list = evaluate(&mut p, &at, "=GROUPBY([1,2],[10,20],TOCOL(HSTACK(SUM,COUNT)),0,0)");
    assert!(matches!(horizontal,Value::Array(array) if (array.rows(),array.columns())==(3,3)));
    assert!(matches!(vertical,Value::Array(array) if (array.rows(),array.columns())==(4,3)));
    assert!(matches!(list,Value::Array(array) if (array.rows(),array.columns())==(4,3)));
}

#[test]
fn r205_named_callbacks_follow_captured_dependencies_and_history() {
    let (mut p, at) = page();
    let source = p.grid("Source", &[(0, 0, "2")]);
    let made = p.apply(vec![Operation::AddName {
        name: "Scale".into(),
        content: crate::names::Named::Value(Slot::new(Value::Empty)),
    }]);
    let Made::Name(id) = made.made[0] else { panic!("Name") };
    let name = Address::name(id);
    p.apply(vec![
        Operation::SetFormula {
            at: name.clone(),
            text: "=LAMBDA(part,SUM(part)*Source!A1)".into(),
        },
        Operation::SetFormula {
            at: at.clone(),
            text: "=GROUPBY([1,2],[10,20],Scale,0,0)".into(),
        },
    ]);
    let read = |p: &mut Page| crate::ops::item(&evaluate(p, &p.cell(BlockId(0), 0, 12), "=J1"), 0, 1);
    number(&read(&mut p), 20.0);
    let change = p.apply(vec![Operation::SetValue {
        at: p.cell(source, 0, 0),
        value: Value::number(3.0),
    }]);
    number(&read(&mut p), 30.0);
    assert!(matches!(p.send(Request::Undo(change.record)), Reply::Undo(Ok(_))));
    number(&read(&mut p), 20.0);
    let change = p.apply(vec![Operation::SetFormula {
        at: name,
        text: "=LAMBDA(part,SUM(part)+Source!A1)".into(),
    }]);
    number(&read(&mut p), 12.0);
    assert!(matches!(p.send(Request::Undo(change.record)), Reply::Undo(Ok(_))));
    number(&read(&mut p), 20.0);
}

#[test]
fn r205_requested_captions_share_canonical_scalar_serialization() {
    let (mut p, at) = page();
    for (column, expected) in [
        ("[2024,2025]", "2024"),
        ("VSTACK(DATE(2024,1,1),DATE(2025,1,1))", "2024-01-01"),
    ] {
        let result = evaluate(&mut p, &at, &format!("=PIVOTBY([1,2],{column},[10,20],SUM,3,0,,0)"));
        assert!(matches!(crate::ops::item(&result,0,1),Value::Literal(Literal::Text(text)) if text.as_ref()==expected));
        if column.starts_with('V') {
            assert!(matches!(
                crate::ops::item(&result, 1, 1),
                Value::Literal(Literal::Date(_))
            ));
        } else {
            number(&crate::ops::item(&result, 1, 1), 2025.0);
        }
    }
}
