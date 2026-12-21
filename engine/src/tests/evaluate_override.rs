//! R160: evaluate with trial values. Each override holds its value only for
//! the time of the question; the answer adds each one's flags and
//! validation, and the document is exactly as it was after. Every case goes
//! through the byte API.

use super::fingerprint::fingerprint;
use super::line_validations::rule;
use super::wire::Page;
use crate::wire::answer::Evaluation;
use crate::wire::codes::flag;
use crate::*;

/// Form1 with a Property `growth` of 0.3 and the rule "at most 0.5", and
/// Sheet, whose B1 reads `=Form1.growth*100`.
struct Example {
    page: Page,
    growth: Address,
    sheet: BlockId,
    at_most: ValidationId,
}

fn example() -> Example {
    let mut page = Page::new();
    let made = page.apply(vec![Operation::AddBlock]);
    let Made::Block(form) = made.made[0] else { panic!() };
    page.apply(vec![Operation::RenameBlock {
        block: form,
        name: "Form1".into(),
    }]);
    let key = page.engine.document_mut().keys.intern("growth");
    let growth = Address::block(form).then(Step::Key(key));
    let at_most = rule(&mut page, &[("allow", "decimal"), ("op", "at_most"), ("value", "0.5")]);
    page.apply(vec![
        Operation::SetValue {
            at: growth.clone(),
            value: Value::number(0.3),
        },
        Operation::SetValidation {
            at: growth.clone(),
            validation: Some(at_most),
        },
    ]);
    let sheet = page.grid("Sheet", &[(0, 1, "=Form1.growth*100")]);
    Example {
        page,
        growth,
        sheet,
        at_most,
    }
}

fn evaluate(
    page: &mut Page,
    text: &str,
    at: &Address,
    overrides: Vec<(Address, Value)>,
) -> Result<Evaluation, EngineError> {
    match page.ask(Asked::Evaluate {
        text: text.into(),
        at: at.clone(),
        overrides,
    }) {
        Ok(Answer::Evaluate(evaluated)) => Ok(evaluated),
        Ok(other) => panic!("{other:?}"),
        Err(error) => Err(error),
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Literal(Literal::Number(n)) => *n,
        other => panic!("{other:?}"),
    }
}

#[test]
fn r160_a_trial_value_is_read_checked_and_put_back() {
    let mut e = example();
    let before = fingerprint(e.page.engine.document_mut());
    let growth = e.growth.clone();
    let told = evaluate(
        &mut e.page,
        "=this.growth*2",
        &growth,
        vec![(growth.clone(), Value::number(0.8))],
    )
    .unwrap();
    assert!((number(&told.value) - 1.6).abs() < 1e-12);
    assert_eq!(told.overrides, [(flag::FAILS_VALIDATION, Some(e.at_most))]);
    // Nothing stayed: no value, no result, no check.
    assert_eq!(fingerprint(e.page.engine.document_mut()), before);
    let told = evaluate(&mut e.page, "=this.growth*2", &growth, Vec::new()).unwrap();
    assert!((number(&told.value) - 0.6).abs() < 1e-12);
    assert!(told.overrides.is_empty());
    // A value that passes.
    let told = evaluate(&mut e.page, "=1", &growth, vec![(growth.clone(), Value::number(0.4))]).unwrap();
    assert_eq!(told.overrides, [(0, Some(e.at_most))]);
}

#[test]
fn r160_formulas_and_rules_that_read_the_slot_through_others_see_the_trial_value() {
    let mut e = example();
    // Growth's rule reads Sheet!B1, which reads growth: at most 50.
    let through = rule(&mut e.page, &[("allow", "custom"), ("custom", "=Sheet!B1<=50")]);
    e.page.apply(vec![Operation::SetValidation {
        at: e.growth.clone(),
        validation: Some(through),
    }]);
    let before = fingerprint(e.page.engine.document_mut());
    let b1 = e.page.cell(e.sheet, 0, 1);
    let growth = e.growth.clone();
    let told = evaluate(&mut e.page, "=B1+1", &b1, vec![(growth.clone(), Value::number(0.8))]).unwrap();
    assert!((number(&told.value) - 81.0).abs() < 1e-9);
    assert_eq!(told.overrides, [(flag::FAILS_VALIDATION, Some(through))]);
    let told = evaluate(&mut e.page, "=B1+1", &b1, vec![(growth, Value::number(0.2))]).unwrap();
    assert!((number(&told.value) - 21.0).abs() < 1e-9);
    assert_eq!(told.overrides, [(0, Some(through))]);
    assert_eq!(fingerprint(e.page.engine.document_mut()), before);
}

#[test]
fn r160_several_overrides_answer_in_order() {
    let mut e = example();
    let a1 = e.page.cell(e.sheet, 0, 0);
    let growth = e.growth.clone();
    let told = evaluate(
        &mut e.page,
        "=A1+B1",
        &a1,
        vec![(a1.clone(), Value::number(5.0)), (growth.clone(), Value::number(0.9))],
    )
    .unwrap();
    assert!((number(&told.value) - 95.0).abs() < 1e-9);
    assert_eq!(told.overrides, [(0, None), (flag::FAILS_VALIDATION, Some(e.at_most))]);
}

#[test]
fn r160_an_override_that_cant_apply_fails_and_changes_nothing() {
    let mut e = example();
    let before = fingerprint(e.page.engine.document_mut());
    let growth = e.growth.clone();
    let missing = Address::block(BlockId(77)).then(growth.path[0]);
    assert_eq!(
        evaluate(&mut e.page, "=1", &growth, vec![(missing, Value::number(1.0))]).unwrap_err(),
        EngineError::MissingBlock
    );
    // The first override applies before the second fails: both go back.
    let a1 = e.page.cell(e.sheet, 0, 0);
    let error = evaluate(
        &mut e.page,
        "=1",
        &growth,
        vec![(a1, Value::number(4.0)), (Address::block(e.sheet), Value::number(1.0))],
    )
    .unwrap_err();
    assert_ne!(error, EngineError::OutOfRange, "{error:?}");
    assert_eq!(fingerprint(e.page.engine.document_mut()), before);
}
