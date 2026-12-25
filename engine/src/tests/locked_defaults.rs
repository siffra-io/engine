//! R244: an input field that holds its default's formula can be typed over
//! while the block is locked, and take that formula back. No other formula
//! can.

use super::fingerprint::fingerprint;
use super::formula_clock::contextual;
use super::locked_inputs::{Form, names};
use super::wire::Page;
use crate::file::{KeptFile, open, save};
use crate::*;

const DEFAULT: &str = "=this.growth+Sums!A1";

fn formula(text: &str) -> Slot {
    Slot {
        input: Input::Text(text.into()),
        ..Slot::empty()
    }
}

/// `_defaults`, each a name and its formula.
fn defaults(entries: &[(&str, &str)]) -> Value {
    let mut object = Object::new();
    for (name, text) in entries {
        object.set(name, formula(text)).unwrap();
    }
    object.into()
}

/// The Form, locked, with one more input field, due, that holds `text`.
fn locked(text: &str, defaults: Value) -> Form {
    locked_on(Form::unlocked(), text, defaults)
}

fn locked_on(mut form: Form, text: &str, defaults: Value) -> Form {
    form.put("due", Value::Empty);
    let set = set(&mut form, "due", text);
    form.page.apply(vec![set]);
    form.put("_inputs", names(&["growth", "linked", "due"]));
    form.put("_defaults", defaults);
    form.put("_locked", Value::boolean(true));
    form
}

fn standard() -> Form {
    locked(DEFAULT, defaults(&[("due", DEFAULT)]))
}

fn set(form: &mut Form, name: &str, text: &str) -> Operation {
    Operation::SetFormula {
        at: form.at(name),
        text: text.into(),
    }
}

fn number(form: &mut Form, name: &str) -> f64 {
    match form.reads(name) {
        Value::Literal(Literal::Number(number)) => number,
        other => panic!("{other:?}"),
    }
}

/// Undo and redo of the record give both states back exactly.
fn there_and_back(form: &mut Form, operation: Operation) {
    let before = fingerprint(form.page.engine.document_mut());
    let record = form.send(vec![operation]).unwrap().record;
    let after = fingerprint(form.page.engine.document_mut());
    assert_ne!(before, after);
    assert!(matches!(
        form.page.send(Request::Undo(record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(form.page.engine.document_mut()), before);
    assert!(matches!(form.page.send(Request::Redo(record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(form.page.engine.document_mut()), after);
}

#[test]
fn r244_a_default_is_typed_over_and_brought_back() {
    for access in [Access::Owner, Access::Other] {
        let mut form = standard();
        form.access(access);
        assert_eq!(number(&mut form, "due"), 6.0);
        let typed = form.type_in("due", Value::number(9.0));
        there_and_back(&mut form, typed);
        assert_eq!(number(&mut form, "due"), 9.0);
        // Emptied, it stays empty until the default is set.
        let emptied = form.type_in("due", Value::Empty);
        form.send(vec![emptied]).unwrap();
        assert!(matches!(form.reads("due"), Value::Empty));
        let back = set(&mut form, "due", DEFAULT);
        there_and_back(&mut form, back);
        // It follows what it reads again.
        let growth = form.type_in("growth", Value::number(2.0));
        form.send(vec![growth]).unwrap();
        assert_eq!(number(&mut form, "due"), 7.0);
    }
}

#[test]
fn r244_today_follows_the_day_until_a_date_is_typed() {
    let page = Page::with_functions(crate::shapes::shaped());
    let mut form = locked_on(Form::on(page), "=TODAY()", defaults(&[("due", "=TODAY()")]));
    let day = |form: &mut Form, day: f64| {
        let context = RecalcContext {
            utc_millis: day * 86_400_000.0,
            offset_minutes: 0,
            seed: 1,
        };
        contextual(&mut form.page, Request::RecalcVolatile, context);
        format!("{:?}", form.reads("due"))
    };
    let date = |days: f64| format!("{:?}", Value::Literal(Literal::Date(days)));
    assert_eq!(day(&mut form, 20.0), date(20.0));
    assert_eq!(day(&mut form, 21.0), date(21.0));
    let typed = form.type_in("due", Value::Literal(Literal::Date(30.0)));
    form.send(vec![typed]).unwrap();
    assert_eq!(day(&mut form, 22.0), date(30.0));
    // The spelling doesn't matter.
    let back = set(&mut form, "due", "= today( )");
    form.send(vec![back]).unwrap();
    assert_eq!(day(&mut form, 23.0), date(23.0));
}

#[test]
fn r244_what_the_default_gives_doesnt_matter() {
    // A List, and an error.
    for text in ["=Regions", "=Gone.name"] {
        let mut form = Form::unlocked();
        form.page.apply(vec![Operation::AddName {
            name: "Regions".into(),
            content: Named::Value(Slot::new(names(&["North", "East"]))),
        }]);
        let mut form = locked_on(form, text, defaults(&[("due", text)]));
        let typed = form.type_in("due", names(&["East"]));
        form.send(vec![typed]).unwrap();
        let back = set(&mut form, "due", text);
        form.send(vec![back]).unwrap();
        let typed = form.type_in("due", Value::number(1.0));
        form.send(vec![typed]).unwrap();
    }
}

#[test]
fn r244_defaults_are_written_with_a_rename_in_any_order() {
    for first in [true, false] {
        let mut form = standard();
        form.access(Access::Editing);
        let (due, inputs, defaults_at) = (form.at("due"), form.at("_inputs"), form.at("_defaults"));
        let mut operations = vec![
            Operation::RenameProperty {
                at: due,
                name: "deliver_by".into(),
            },
            Operation::SetProperty {
                at: inputs,
                slot: Slot::new(names(&["growth", "deliver_by"])),
            },
            Operation::SetProperty {
                at: defaults_at,
                slot: Slot::new(defaults(&[("deliver_by", DEFAULT)])),
            },
        ];
        if !first {
            operations.reverse();
        }
        form.send(operations).unwrap();
        form.access(Access::Owner);
        let typed = form.type_in("deliver_by", Value::number(9.0));
        form.send(vec![typed]).unwrap();
        let back = set(&mut form, "deliver_by", DEFAULT);
        form.send(vec![back]).unwrap();
    }
}

#[test]
fn r244_no_other_formula_is_typed_over() {
    // Another formula in the field, or one in a field with no default.
    let mut form = locked("=this.growth*2", defaults(&[("due", DEFAULT)]));
    for name in ["due", "linked"] {
        let typed = form.type_in(name, Value::number(9.0));
        form.closed(vec![typed]);
    }
}

#[test]
fn r244_no_other_formula_is_set() {
    let mut form = standard();
    for (name, text) in [
        ("due", "=this.growth"),
        ("due", "=this.growth+Sums!A2"),
        ("growth", DEFAULT),
        ("linked", "=Sums!A1"),
        ("note", DEFAULT),
        ("gone", DEFAULT),
    ] {
        let operation = set(&mut form, name, text);
        form.closed(vec![operation]);
    }
}

#[test]
fn r244_defaults_themselves_are_closed_and_open_only_input_fields() {
    let mut form = locked(DEFAULT, defaults(&[("due", DEFAULT), ("note", DEFAULT)]));
    let whole = form.type_in("_defaults", Value::Empty);
    form.closed(vec![whole]);
    let due = form.page.engine.document_mut().keys.intern("due");
    let inside = form.at("_defaults").then(Step::Key(due));
    form.closed(vec![Operation::SetFormula {
        at: inside.clone(),
        text: "=1".into(),
    }]);
    form.closed(vec![Operation::SetValue {
        at: inside,
        value: Value::Empty,
    }]);
    // note has a default, and `_inputs` doesn't list it.
    let note = set(&mut form, "note", DEFAULT);
    form.closed(vec![note]);
}

#[test]
fn r244_without_a_formula_there_nothing_opens() {
    let mut plain = Object::new();
    plain.set("due", Slot::new(Value::number(6.0))).unwrap();
    for value in [
        Value::Empty,
        Value::number(1.0),
        names(&["due"]),
        plain.into(),
        defaults(&[]),
    ] {
        let mut form = locked(DEFAULT, value);
        let typed = form.type_in("due", Value::number(9.0));
        form.closed(vec![typed]);
        let back = set(&mut form, "due", DEFAULT);
        form.closed(vec![back]);
    }
}

#[test]
fn r244_a_renamed_property_and_block_keep_the_default() {
    let mut form = standard();
    form.access(Access::Editing);
    let growth = form.at("growth");
    form.page.apply(vec![
        Operation::RenameProperty {
            at: growth,
            name: "rate".into(),
        },
        Operation::RenameBlock {
            block: form.sums,
            name: "Totals".into(),
        },
    ]);
    form.access(Access::Owner);
    let typed = form.type_in("due", Value::number(9.0));
    form.send(vec![typed]).unwrap();
    let back = set(&mut form, "due", "=this.rate+Totals!A1");
    form.send(vec![back]).unwrap();
    assert_eq!(number(&mut form, "due"), 6.0);
}

#[test]
fn r244_a_copy_of_the_block_has_its_own_defaults() {
    let mut form = standard();
    let made = form.send(vec![Operation::CopyBlock {
        block: form.form,
        name: "Inputs 2".into(),
        layout: Value::Empty,
    }]);
    let Made::Block(copy) = made.unwrap().made[0] else {
        panic!()
    };
    form.form = copy;
    form.put("_locked", Value::boolean(true));
    let growth = form.type_in("growth", Value::number(3.0));
    let typed = form.type_in("due", Value::number(9.0));
    form.send(vec![growth, typed]).unwrap();
    let back = set(&mut form, "due", DEFAULT);
    form.send(vec![back]).unwrap();
    assert_eq!(number(&mut form, "due"), 8.0);
}

#[test]
fn r244_a_saved_form_opens_with_its_defaults() {
    let mut form = standard();
    let functions = super::recalc::functions();
    let saved = save(form.page.engine.document_mut(), &functions, false, &KeptFile::default()).bytes;
    let (doc, _, _) = open(&saved, &functions).unwrap();
    *form.page.engine.document_mut() = doc;
    let typed = form.type_in("due", Value::number(9.0));
    form.send(vec![typed]).unwrap();
    let back = set(&mut form, "due", DEFAULT);
    form.send(vec![back]).unwrap();
    let other = set(&mut form, "due", "=this.growth");
    form.closed(vec![other]);
}
