//! R186 (a run in slices, kept between them,
//! cancelled by an edit) and R187 (the time guard).
//!
//! Slices here are counted in machine steps (`calc.steps`), not the clock,
//! so every cut repeats.

use super::formula_math::number;
use super::graph_fuzz::{Random, World, compare_results, formula};
use super::recalc::Sheet;
use super::wire::Page;
use crate::calc_slice::TIMED_OUT;
use crate::document::DATA;
use crate::transaction::{Operation, Transaction};
use crate::wire::reply::Reply;
use crate::wire::request::Request;
use crate::*;

fn wall_clock() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
}

/// Goes on until the run is done; answers the slots recalculated on the
/// way and how many slices it took.
fn finish(s: &mut Sheet) -> (Vec<Address>, usize) {
    let mut all = Vec::new();
    let mut slices = 0;
    loop {
        let report = s.doc.continue_run(&s.functions);
        slices += 1;
        all.extend(report.formulas);
        if report.done {
            return (all, slices);
        }
        assert!(slices < 1_000_000, "the run never ends");
    }
}

#[test]
fn r186_a_paused_run_keeps_its_place_and_settles_each_formula_once() {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("A2", "=A1+1");
    s.put("A3", "=A2+1");
    s.put("A4", "=A3+1");
    s.recalc();
    s.doc.calc.steps = Some(1);
    s.put("A1", "10");
    let first = s.recalc();
    assert!(!first.done);
    // Not yet recalculated: the last result, read as stale.
    let a4 = s.computed("A4");
    assert!(a4.stale);
    assert!(matches!(a4.value, Value::Literal(Literal::Number(4.0))));
    let (rest, slices) = finish(&mut s);
    assert!(slices > 3, "one step at a time takes many slices");
    let mut all = first.formulas;
    all.extend(rest);
    // Kept, not dropped: each formula once, in order.
    let want = [s.at("A2"), s.at("A3"), s.at("A4")];
    assert_eq!(all, want);
    assert_eq!(s.number("A4"), 13.0);
    assert!(!s.computed("A4").stale);
}

#[test]
fn r186_between_slices_a_read_is_final_or_stale_never_old() {
    // A chain off A1, a side chain off B1 that the edit doesn't reach,
    // and a formula whose value comes out the same.
    let build = |s: &mut Sheet| {
        s.put("A1", "1");
        s.put("B1", "5");
        for row in 2..=40 {
            s.put(&format!("A{row}"), &format!("=A{}+A1", row - 1));
            s.put(&format!("B{row}"), &format!("=B{}+1", row - 1));
        }
        s.put("C1", "=A1*0");
        s.put("C2", "=C1+1");
    };
    let mut done = Sheet::new();
    build(&mut done);
    done.recalc();
    done.put("A1", "3");
    done.recalc();
    let mut s = Sheet::new();
    build(&mut s);
    s.recalc();
    for steps in [1, 2, 3, 7] {
        s.doc.calc.steps = Some(steps);
        s.put("A1", if steps % 2 == 1 { "3" } else { "1" });
        let mut report = s.recalc();
        while !report.done {
            for column in ["A", "B", "C"] {
                for row in 1..=40 {
                    let text = format!("{column}{row}");
                    let at = s.at(&text);
                    let Ok(got) = s.doc.result(&at) else { continue };
                    if got.stale {
                        continue;
                    }
                    if steps % 2 == 1 {
                        let want = done.doc.result(&at).unwrap();
                        assert!(
                            crate::same::same_value(&got.value, &want.value),
                            "{text} read {:?} as final, the end is {:?}",
                            got.value,
                            want.value
                        );
                    }
                }
            }
            report = s.doc.continue_run(&s.functions);
        }
    }
    assert_eq!(s.number("A40"), 3.0 + 39.0 * 3.0);
}

/// Formulas that keep the machine busy: recursion, the LAMBDA helpers,
/// lazy arguments, LET, chains, lists.
const BUSY: &[&str] = &[
    "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,300))",
    "=REDUCE(0,SEQUENCE(200),LAMBDA(a,v,a+v*2))",
    "=SUM(MAP(SEQUENCE(50),LAMBDA(v,IFERROR(1/(v-25),100))))",
    "=LET(f,LAMBDA(self,n,IFERROR(CHOOSE(IF(n=0,1,2),0,1+self(self,n-1)),-1)),f(f,120))",
    "=SUM(SCAN(0,SEQUENCE(30),LAMBDA(a,v,a+v)))+LET(x,2,y,x*3,x+y)",
    "=SUM(BYROW(MAKEARRAY(6,4,LAMBDA(r,c,r*c)),LAMBDA(row,SUM(row))))",
    "=1+2*3-4/2&\"\"",
    "=SUM({1,2;3,4})+SUM([1,2,3])+-(2)+50%",
];

#[test]
fn r186_one_formula_pauses_between_steps_and_resumes_with_the_same_answer() {
    let mut whole = Sheet::new();
    whole.functions = crate::shapes::shaped();
    for (i, text) in BUSY.iter().enumerate() {
        whole.put(&format!("A{}", i + 1), text);
    }
    whole.recalc();
    for steps in [1, 2, 5, 13, 64] {
        let mut s = Sheet::new();
        s.functions = crate::shapes::shaped();
        s.doc.calc.steps = Some(steps);
        for (i, text) in BUSY.iter().enumerate() {
            s.put(&format!("A{}", i + 1), text);
        }
        let first = s.recalc();
        assert!(!first.done);
        let (_, slices) = finish(&mut s);
        assert!(slices > BUSY.len(), "{steps} steps a slice: {slices} slices");
        for i in 1..=BUSY.len() {
            let text = format!("A{i}");
            let (got, want) = (s.value(&text), whole.value(&text));
            assert!(
                crate::same::same_value(&got, &want),
                "{text} at {steps} steps a slice: {got:?}, whole {want:?}"
            );
        }
    }
    number(&whole.value("A1"), 300.0);
}

#[test]
fn r186_a_names_lambda_resumes_too() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "1")]);
    let made = p.apply(vec![Operation::AddName {
        name: "Fact".into(),
        content: crate::names::Named::Value(Slot::new(Value::Empty)),
    }]);
    let crate::transaction::Made::Name(id) = made.made[0] else {
        panic!("made {:?}", made.made)
    };
    p.apply(vec![Operation::SetFormula {
        at: Address::name(id),
        text: "=LAMBDA(n,IF(n<=1,1,n*Fact(n-1)))".into(),
    }]);
    p.engine.document_mut().calc.steps = Some(3);
    let at = p.cell(block, 0, 1);
    let changes = p.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: "=Fact(10)+SUM(MAP(SEQUENCE(5),Fact))".into(),
    }]);
    let mut done = changes.changed.done;
    let mut slices = 0;
    while !done {
        let Reply::Continue(Ok(changed)) = p.send(Request::Continue) else {
            panic!("continue")
        };
        done = changed.done;
        slices += 1;
    }
    assert!(slices > 2);
    let value = p.engine.document().result(&at).unwrap().value;
    number(&value, 3_628_800.0 + 1.0 + 2.0 + 6.0 + 24.0 + 120.0);
}

#[test]
fn r186_an_edit_cancels_a_paused_run_and_the_end_is_a_full_run() {
    let total: u64 = std::env::var("SLICE_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_200);
    let per = 300;
    for seed in 0..total.div_ceil(per) {
        fuzz(seed + 1, per.min(total - seed * per));
    }
}

const ROWS: u64 = 12;
const COLUMNS: u64 = 5;

fn fuzz(seed: u64, steps: u64) {
    let mut random = Random(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
    let mut s = Sheet::new();
    let other = s.doc.add_block();
    s.doc.set_block_name(other, "Other").unwrap();
    s.doc
        .set_property(other, DATA, Slot::new(crate::grid::Grid::new().into()))
        .unwrap();
    let world = World {
        sheet: s.sheet,
        other,
        data: s.doc.keys.intern(DATA),
    };
    let cell = |block, row: u64, column: u64| {
        Address::block(block)
            .then(Step::Key(world.data))
            .then(Step::Cell(row as u32, column as u32))
    };
    s.recalc();
    let mut records = Vec::new();
    let mut cancelled = 0;
    for step in 0..steps {
        s.doc.calc.steps = Some(random.below(40) + 1);
        let block = if random.chance(85) { world.sheet } else { world.other };
        let (row, column) = (random.below(ROWS), random.below(COLUMNS));
        let kind = random.below(100);
        let mut operations = Vec::new();
        if kind < 35 {
            operations.push(Operation::SetValue {
                at: cell(block, row, column),
                value: Value::number(random.below(9) as f64),
            });
        } else if kind < 80 {
            let text = formula(random.below(12), random.below(5) as i64 - 2, row, column, "Other");
            operations.push(Operation::SetFormula {
                at: cell(block, row, column),
                text,
            });
        } else if kind < 90 {
            operations.push(Operation::SetValue {
                at: cell(block, row, column),
                value: Value::Empty,
            });
        } else if let Some(record) = records.pop() {
            if s.doc.calc.paused.is_some() {
                cancelled += 1;
            }
            s.doc.undo(&record, &s.functions).unwrap();
        }
        if !operations.is_empty() {
            if s.doc.calc.paused.is_some() {
                cancelled += 1;
            }
            if let Ok(applied) = s.doc.apply(Transaction::new(operations), &s.functions) {
                records.push(applied.record);
                if records.len() > 20 {
                    records.remove(0);
                }
            }
        }
        // Sometimes a few slices, sometimes none: the next edit cancels.
        for _ in 0..random.below(4) {
            s.doc.continue_run(&s.functions);
        }
        if step % 10 == 9 {
            finish(&mut s);
            compare_results(&s.doc, seed, step);
        }
    }
    assert!(steps < 100 || cancelled > 0, "seed {seed}: no edit cancelled a run");
}

#[test]
fn r186_a_copy_of_a_paused_document_finishes_the_same() {
    let mut s = Sheet::new();
    s.functions = crate::shapes::shaped();
    s.put("A1", "2");
    s.put("A2", "=REDUCE(0,SEQUENCE(100),LAMBDA(a,v,a+v*A1))");
    s.put("A3", "=A2+1");
    s.recalc();
    s.doc.calc.steps = Some(20);
    s.put("A1", "3");
    assert!(!s.recalc().done);
    s.doc.continue_run(&s.functions);
    assert!(s.doc.calc.paused.as_ref().is_some_and(|p| p.halfway.is_some()));
    let mut copy = Sheet {
        doc: s.doc.clone(),
        functions: crate::shapes::shaped(),
        sheet: s.sheet,
    };
    finish(&mut s);
    finish(&mut copy);
    assert_eq!(s.number("A3"), 15_151.0);
    assert_eq!(copy.number("A3"), 15_151.0);
}

/// A sheet whose A2 takes far more than 4,096 steps, with a guard of 0 ms
/// on the wall clock: the first look at the clock holds it.
fn guarded() -> Sheet {
    let mut s = Sheet::new();
    s.functions = crate::shapes::shaped();
    s.doc.calc.clock = Some(wall_clock);
    s.put("A1", "1");
    s.put("A2", "=REDUCE(0,SEQUENCE(20000),LAMBDA(a,v,a+v*A1))");
    s.put("A3", "=A2+1");
    s.put("B1", "=A1*2");
    s.doc.calc.guard = Some(0.0);
    s
}

#[test]
fn r187_the_guard_holds_a_formula_until_keep_going_and_it_goes_on_from_there() {
    let mut s = guarded();
    let first = s.recalc();
    assert!(!first.done);
    let (at, _) = first.held.clone().expect("held");
    assert_eq!(at, s.at("A2"));
    // Held: going on does nothing; reads still answer.
    let again = s.doc.continue_run(&s.functions);
    assert!(!again.done && again.formulas.is_empty());
    assert_eq!(again.held.map(|(at, _)| at), Some(s.at("A2")));
    assert!(s.computed("A2").stale);
    assert!(s.computed("A3").stale);
    let report = s.doc.keep_going(&s.functions);
    assert!(report.done, "kept going to the end: {report:?}");
    assert_eq!(s.number("A2"), 200_010_000.0);
    assert_eq!(s.number("A3"), 200_010_001.0);
}

#[test]
fn r187_stop_gives_calc_saying_it_timed_out_and_the_next_edit_starts_afresh() {
    let mut s = guarded();
    assert!(s.recalc().held.is_some());
    let report = s.doc.stop_held(&s.functions);
    assert!(report.done);
    let error = s.error("A2");
    assert_eq!(error.kind, ErrorKind::Calc);
    let reason = error.reason.expect("a reason");
    assert_eq!(&*reason.code, TIMED_OUT);
    assert_eq!(s.error("A3").kind, ErrorKind::Calc);
    assert!(!s.computed("A2").stale);
    // The next edit works it out afresh, here with no guard.
    s.doc.calc.guard = None;
    s.put("A1", "2");
    assert!(s.recalc().done);
    assert_eq!(s.number("A2"), 400_020_000.0);
}

#[test]
fn r187_an_edit_cancels_a_held_run() {
    let mut s = guarded();
    assert!(s.recalc().held.is_some());
    s.doc.calc.guard = None;
    s.put("A2", "=A1+5");
    assert!(s.recalc().done);
    assert_eq!(s.number("A3"), 7.0);
}

#[test]
fn r187_held_and_continue_go_through_the_wire() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    p.engine.document_mut().calc.clock = Some(wall_clock);
    p.engine.document_mut().calc.guard = Some(0.0);
    let block = p.grid("Sheet", &[(0, 0, "1")]);
    let at = p.cell(block, 0, 1);
    let changes = p.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: "=REDUCE(0,SEQUENCE(20000),LAMBDA(a,v,a+v))".into(),
    }]);
    assert!(!changes.changed.done);
    assert_eq!(changes.changed.held.as_ref().map(|(held, _)| held), Some(&at));
    let Reply::Continue(Ok(changed)) = p.send(Request::Continue) else {
        panic!("continue")
    };
    assert!(changed.held.is_some());
    let Reply::KeepGoing(Ok(changed)) = p.send(Request::KeepGoing) else {
        panic!("keep going")
    };
    assert!(changed.done && changed.held.is_none());
    number(&p.engine.document().result(&at).unwrap().value, 200_010_000.0);
    // Stop with nothing held goes on like continue.
    let Reply::Stop(Ok(changed)) = p.send(Request::Stop) else {
        panic!("stop")
    };
    assert!(changed.done);
}
