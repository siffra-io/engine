//! R207: restarts reset draws; actual resumptions retain them.
use super::formula_clock::{context, contextual, numeric, value};
use super::formula_math::{evaluate, number};
use super::recalc::Sheet;
use super::wire::Page;
use crate::graph::Dependent;
use crate::*;

fn frozen_clock() -> f64 {
    0.0
}

#[test]
fn r207_dependency_rediscovery_restarts_the_same_random_sequence() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let at = p.cell(block, 0, 0);
    let dependency = p.cell(block, 0, 2);
    p.engine.document_mut().calc.steps = Some(1);
    let reply = contextual(
        &mut p,
        Request::Apply(Transaction::new(vec![
            Operation::SetFormula {
                at: at.clone(),
                // The first attempt draws before discovering its dependency.
                text: "=LET(x,RAND(),x+INDEX(C1:C2,1))".into(),
            },
            Operation::SetFormula {
                at: dependency,
                text: "=21*2".into(),
            },
        ])),
        context(44),
    );
    assert!(matches!(reply, Reply::Apply(Ok(applied)) if !applied.changed.done));
    let id = p
        .engine
        .document()
        .calc
        .graph
        .id(&Dependent::Formula(at.clone()))
        .unwrap();
    let mut attempts = 0;
    for _ in 0..200 {
        let Some(run) = &p.engine.document().calc.paused else {
            break;
        };
        attempts = attempts.max(run.rounds.get(&id).copied().unwrap_or(0));
        assert!(matches!(p.engine.reply(Request::Continue), Reply::Continue(Ok(_))));
    }
    assert!(p.engine.document().calc.paused.is_none());
    assert!(attempts >= 2, "the pending dependency must restart the formula");
    let expected = numeric(&evaluate(&mut p, &at, "=RAND()")) + 42.0;
    number(&value(&p, &at), expected);
}

#[test]
fn r207_named_lambda_discovery_restarts_without_consuming_extra_random_draws() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let made = p.apply(vec![Operation::AddName {
        name: "Noise".into(),
        content: Named::Value(Slot::empty()),
    }]);
    let Made::Name(id) = made.made[0] else { panic!() };
    p.apply(vec![Operation::SetFormula {
        at: Address::name(id),
        text: "=LAMBDA(x,RAND()+x)".into(),
    }]);
    let at = p.cell(block, 0, 0);
    contextual(
        &mut p,
        Request::Apply(Transaction::new(vec![Operation::SetFormula {
            at: at.clone(),
            text: "=RAND()+Noise(0)+RAND()".into(),
        }])),
        context(17),
    );
    let expected = evaluate(&mut p, &at, "=RAND()+RAND()+RAND()");
    assert!(crate::same::same_value(&value(&p, &at), &expected));
}

fn sheet(text: &str) -> Sheet {
    let mut s = Sheet::new();
    s.functions = crate::shapes::shaped();
    s.doc.calc.clock = Some(frozen_clock);
    s.put("A1", text);
    s.doc.set_recalc_context(Some(context(42))).unwrap();
    s
}

#[test]
fn r207_slice_resumptions_preserve_draw_position_time_and_pending_new_inputs() {
    let text = "=SUM(MAP(SEQUENCE(100),LAMBDA(x,RAND())))";
    let mut clean = sheet(text);
    assert!(clean.recalc().done);
    let expected = clean.number("A1");
    let mut sliced = sheet(text);
    sliced.doc.calc.steps = Some(1);
    assert!(!sliced.recalc().done);
    // A future context cannot replace the active one between slices.
    sliced.doc.set_recalc_context(Some(context(99))).unwrap();
    let mut slices = 0;
    while !sliced.doc.continue_run(&sliced.functions).done {
        slices += 1;
        assert!(slices < 10_000);
    }
    assert!(slices > 50);
    assert_eq!(sliced.number("A1"), expected);
    assert_eq!(sliced.doc.calc.context, Some(context(42)));
    assert_eq!(sliced.doc.calc.next_context, Some(context(99)));
    sliced.doc.calc.steps = None;
    sliced.doc.recalc_volatile(&sliced.functions);
    assert_ne!(sliced.number("A1"), expected);
    assert_eq!(sliced.doc.calc.context, Some(context(99)));
}

#[test]
fn r207_keep_going_preserves_randoms_and_new_edits_cancel_the_old_stream() {
    let text = "=SUM(MAP(SEQUENCE(10000),LAMBDA(x,RAND())))";
    let mut clean = sheet(text);
    assert!(clean.recalc().done);
    let expected = clean.number("A1");
    let mut held = sheet(text);
    held.doc.calc.guard = Some(0.0);
    assert!(held.recalc().held.is_some());
    assert!(held.doc.continue_run(&held.functions).held.is_some());
    assert!(held.doc.keep_going(&held.functions).done);
    assert_eq!(held.number("A1"), expected);
    held.doc.set_recalc_context(Some(context(43))).unwrap();
    assert!(held.doc.recalc_volatile(&held.functions).held.is_some());
    held.doc.calc.guard = None;
    held.put("A1", "=RAND()+RAND()");
    held.doc.set_recalc_context(Some(context(91))).unwrap();
    assert!(held.recalc().done);
    let at = held.at("A1");
    let actual = held.doc.result(&at).unwrap().value;
    let formula = held.doc.compile("=RAND()+RAND()", &at, &held.functions).unwrap();
    let evaluator = crate::eval::Evaluator {
        doc: &held.doc,
        functions: &held.functions,
        ctx: crate::read::Context::of(&at),
        wants: None,
        env: None,
        calls: 0,
        spare: None,
        reads: None,
        reference_mode: None,
        regex: None,
    };
    assert!(crate::same::same_value(
        &actual,
        &evaluator.formula(formula.tree()).value.unwrap()
    ));
}

#[test]
fn r207_refused_transactions_and_queries_do_not_activate_a_new_context() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=RAND()")]);
    contextual(&mut p, Request::RecalcVolatile, context(1));
    let at = p.cell(block, 0, 0);
    let expected = value(&p, &at);
    let side = p.cell(block, 0, 1);
    let failed = contextual(
        &mut p,
        Request::Apply(Transaction::new(vec![
            Operation::SetValue {
                at: side,
                value: Value::number(2.0),
            },
            Operation::RenameBlock {
                block: BlockId(u64::MAX - 1),
                name: "Missing".into(),
            },
        ])),
        context(2),
    );
    assert!(matches!(failed, Reply::Apply(Err(_))));
    assert_eq!(p.engine.document().calc.context, Some(context(1)));
    assert!(crate::same::same_value(&value(&p, &at), &expected));
    p.engine.document_mut().set_recalc_context(Some(context(77))).unwrap();
    let answer = p
        .ask(Asked::Evaluate {
            at: at.clone(),
            text: "=RAND()".into(),
            overrides: vec![(p.cell(block, 0, 1), Value::number(3.0))],
        })
        .unwrap();
    let Answer::Evaluate(answer) = answer else { panic!() };
    assert!(crate::same::same_value(&answer.value, &expected));
    assert!(crate::same::same_value(&value(&p, &at), &expected));
    assert_eq!(p.engine.document().calc.context, Some(context(1)));
    assert_eq!(p.engine.document().calc.next_context, Some(context(77)));
}

#[test]
fn r207_metadata_only_edits_recalculate_volatile_values_with_their_new_inputs() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=NOW()"), (0, 1, "=RAND()")]);
    contextual(&mut p, Request::RecalcVolatile, context(1));
    let at = p.cell(block, 0, 1);
    let before = value(&p, &at);
    let later = RecalcContext {
        utc_millis: context(2).utc_millis + 1000.0,
        ..context(2)
    };
    contextual(
        &mut p,
        Request::Apply(Transaction::new(vec![Operation::RenameBlock {
            block,
            name: "Renamed".into(),
        }])),
        later,
    );
    assert!(!crate::same::same_value(&value(&p, &at), &before));
    assert!(
        matches!(value(&p, &p.cell(block, 0, 0)), Value::Literal(Literal::DateTime(ms)) if ms == later.local_millis())
    );
    let latest = RecalcContext {
        utc_millis: later.utc_millis + 1000.0,
        seed: 3,
        ..later
    };
    contextual(&mut p, Request::Apply(Transaction::new(Vec::new())), latest);
    assert!(
        matches!(value(&p, &p.cell(block, 0, 0)), Value::Literal(Literal::DateTime(ms)) if ms == latest.local_millis())
    );
}
