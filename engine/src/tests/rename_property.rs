//! R159: `rename_property` renames a key in place, and everything that
//! reads it follows the new name. Every case goes through the
//! byte API.

use super::fingerprint::fingerprint;
use super::line_validations::{check, rule};
use super::wire::Page;
use crate::address::Reference;
use crate::names::Named;
use crate::*;

/// Form1, a block with the Properties `title` ("Inputs"), `growth` (0.08)
/// and `cfg` (an Object holding `x`, 2), and Sheet, a Grid that reads them.
struct Example {
    page: Page,
    form: BlockId,
    sheet: BlockId,
}

fn example(cells: &[(u32, u32, &str)]) -> Example {
    let mut page = Page::new();
    let mut cfg = Object::new();
    cfg.set("x", Slot::new(Value::number(2.0))).unwrap();
    let made = page.apply(vec![Operation::AddBlock]);
    let Made::Block(form) = made.made[0] else { panic!() };
    page.apply(vec![Operation::RenameBlock {
        block: form,
        name: "Form1".into(),
    }]);
    let mut e = Example {
        page,
        form,
        sheet: BlockId(0),
    };
    for (key, value) in [
        ("title", Value::text("Inputs")),
        ("growth", Value::number(0.08)),
        ("cfg", Value::from(cfg)),
    ] {
        let at = e.key(key);
        e.page.apply(vec![Operation::SetProperty {
            at,
            slot: Slot::new(value),
        }]);
    }
    e.sheet = e.page.grid("Sheet", cells);
    e
}

impl Example {
    fn key(&mut self, name: &str) -> Address {
        let key = self.page.engine.document_mut().keys.intern(name);
        Address::block(self.form).then(Step::Key(key))
    }

    fn rename(&mut self, at: &Address, name: &str) -> Result<Changes, EngineError> {
        match self
            .page
            .send(Request::Apply(Transaction::new(vec![Operation::RenameProperty {
                at: at.clone(),
                name: name.into(),
            }]))) {
            Reply::Apply(result) => result,
            other => panic!("{other:?}"),
        }
    }

    fn formula(&mut self, at: &Address) -> String {
        match self.page.ask(Asked::CellInfo(at.clone())) {
            Ok(Answer::CellInfo(info)) => info.formula.unwrap_or_default(),
            other => panic!("cell info: {other:?}"),
        }
    }

    fn shown(&self, at: &Address) -> String {
        match self.page.engine.document().result(at).expect("a result").value {
            Value::Literal(Literal::Number(n)) => n.to_string(),
            Value::Literal(Literal::Text(text)) => text.to_string(),
            Value::Error(error) => error.kind.model_name().into(),
            other => format!("{other:?}"),
        }
    }

    fn cell(&self, row: u32, column: u32) -> Address {
        self.page.cell(self.sheet, row, column)
    }

    /// The block's Properties in order, as the outline lists them.
    fn properties(&mut self) -> Vec<String> {
        match self.page.ask(Asked::Outline) {
            Ok(Answer::Outline(outline)) => outline
                .blocks
                .iter()
                .find(|block| block.id == self.form)
                .expect("Form1")
                .properties
                .clone(),
            other => panic!("outline: {other:?}"),
        }
    }

    fn same_as_fresh(&mut self) {
        let mut fresh = self.page.engine.document().clone();
        fresh.invalidate();
        fresh.recalc(&super::recalc::functions());
        assert_eq!(fingerprint(self.page.engine.document_mut()), fingerprint(&mut fresh));
    }
}

#[test]
fn r159_readers_follow_the_new_name_and_the_key_keeps_its_place() {
    let mut e = example(&[(0, 0, "=Form1.growth*100"), (1, 0, "=Form1.title")]);
    let growth = e.key("growth");
    let inside = e.key("doubled");
    e.page.apply(vec![Operation::SetFormula {
        at: inside.clone(),
        text: "=this.growth*2".into(),
    }]);
    e.rename(&growth, "rate").unwrap();
    assert_eq!(e.properties(), ["title", "rate", "cfg", "doubled"]);
    assert_eq!(e.formula(&e.cell(0, 0)), "=Form1.rate*100");
    assert_eq!(e.formula(&inside), "=this.rate*2");
    assert_eq!(e.shown(&e.cell(0, 0)), "8");
    assert_eq!(e.shown(&e.cell(1, 0)), "Inputs");
    // The value moved with its key, and a later edit still reaches readers.
    let rate = e.key("rate");
    e.page.apply(vec![Operation::SetValue {
        at: rate,
        value: Value::number(0.5),
    }]);
    assert_eq!(e.shown(&e.cell(0, 0)), "50");
    assert_eq!(e.shown(&inside), "1");
    e.same_as_fresh();
}

#[test]
fn r159_a_key_inside_an_object_renames_and_paths_through_it_follow() {
    let mut e = example(&[(0, 0, "=Form1.cfg.x"), (1, 0, "=TESTSUM(Form1.cfg.x, 1)")]);
    let x = e.key("cfg");
    let x = {
        let key = e.page.engine.document_mut().keys.intern("x");
        x.then(Step::Key(key))
    };
    e.rename(&x, "y").unwrap();
    assert_eq!(e.formula(&e.cell(0, 0)), "=Form1.cfg.y");
    assert_eq!(e.shown(&e.cell(0, 0)), "2");
    // Renaming the Object's own key carries the readers of what is inside.
    let cfg = e.key("cfg");
    e.rename(&cfg, "settings").unwrap();
    assert_eq!(e.formula(&e.cell(0, 0)), "=Form1.settings.y");
    assert_eq!(e.formula(&e.cell(1, 0)), "=TESTSUM(Form1.settings.y, 1)");
    assert_eq!(e.shown(&e.cell(0, 0)), "2");
    e.same_as_fresh();
}

#[test]
fn r159_names_validation_rules_comments_and_return_follow() {
    let mut e = example(&[(0, 0, "=Rate*2"), (1, 0, "=Calc.growth"), (2, 0, "0.5")]);
    let growth = e.key("growth");
    e.page.apply(vec![
        Operation::AddName {
            name: "Rate".into(),
            content: Named::Reference(Reference::new(growth.clone())),
        },
        Operation::AddName {
            name: "Calc".into(),
            content: Named::Reference(Reference::new(Address::block(e.form))),
        },
        Operation::AddComment {
            anchor: growth.clone(),
            message: {
                let mut message = Object::new();
                for (key, value) in [("content", "check"), ("person", "Siffra"), ("timestamp", "2026-11-07")] {
                    message.set(key, Slot::new(Value::text(value))).unwrap();
                }
                message
            },
        },
    ]);
    let rule = rule(
        &mut e.page,
        &[("allow", "decimal"), ("op", "at_least"), ("value", "=Form1.growth")],
    );
    let checked = e.cell(2, 0);
    e.page.apply(vec![Operation::SetValidation {
        at: checked.clone(),
        validation: Some(rule),
    }]);
    let returned = e.key("_return");
    e.page.apply(vec![Operation::SetValue {
        at: returned.clone(),
        value: Value::text("Growth"),
    }]);
    e.page.apply(vec![Operation::SetFormula {
        at: e.cell(3, 0),
        text: "=Form1".into(),
    }]);
    assert_eq!(e.shown(&e.cell(3, 0)), "0.08");
    e.rename(&growth, "rate").unwrap();
    let rate = e.key("rate");
    assert_eq!(e.shown(&e.cell(0, 0)), "0.16");
    assert_eq!(e.formula(&e.cell(1, 0)), "=Calc.rate");
    assert_eq!(e.shown(&e.cell(1, 0)), "0.08");
    let doc = e.page.engine.document();
    let name = doc.names.values().find(|item| &*item.name == "Rate").unwrap();
    assert!(matches!(&name.content, Named::Reference(r) if r.target == rate));
    assert!(doc.comments.values().all(|comment| comment.anchor.target == rate));
    assert!(matches!(
        doc.result(&returned).unwrap().value,
        Value::Literal(Literal::Text(ref t)) if &**t == "rate"
    ));
    assert_eq!(e.shown(&e.cell(3, 0)), "0.08");
    // The rule reads the new name: 0.5 passes, and a rate above it fails.
    assert_eq!(check(&e.page, &checked), "pass");
    e.page.apply(vec![Operation::SetValue {
        at: rate,
        value: Value::number(0.9),
    }]);
    assert_eq!(check(&e.page, &checked), "fail");
    e.same_as_fresh();
}

#[test]
fn r159_refusals_change_nothing() {
    let mut e = example(&[(0, 0, "=Form1.growth")]);
    let before = fingerprint(e.page.engine.document_mut());
    let growth = e.key("growth");
    let missing = e.key("nothing");
    let data = e.key("data");
    assert_eq!(e.rename(&missing, "other").unwrap_err(), EngineError::MissingProperty);
    assert_eq!(e.rename(&growth, "TITLE").unwrap_err(), EngineError::NameTaken);
    for bad in ["two words", "1st", "", "data", "_name", "_layout", "_return"] {
        assert_eq!(e.rename(&growth, bad).unwrap_err(), EngineError::InvalidName, "{bad:?}");
    }
    let sheet_data = Address::block(e.sheet).then(data.path[0]);
    assert_eq!(e.rename(&sheet_data, "cells").unwrap_err(), EngineError::InvalidName);
    assert_eq!(
        e.rename(&Address::block(e.form), "x").unwrap_err(),
        EngineError::InvalidReference
    );
    assert_eq!(fingerprint(e.page.engine.document_mut()), before);
}

#[test]
fn r159_a_change_of_case_only_respells_the_key() {
    let mut e = example(&[(0, 0, "=Form1.growth")]);
    let growth = e.key("growth");
    e.rename(&growth, "Growth").unwrap();
    assert_eq!(e.properties(), ["title", "Growth", "cfg"]);
    assert_eq!(e.shown(&e.cell(0, 0)), "0.08");
    e.same_as_fresh();
}

#[test]
fn r159_undo_and_redo_put_everything_back() {
    let mut e = example(&[(0, 0, "=Form1.growth"), (1, 0, "=Form1.cfg.x")]);
    let growth = e.key("growth");
    e.page.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Reference(Reference::new(growth.clone())),
    }]);
    let before = fingerprint(e.page.engine.document_mut());
    let changes = e.rename(&growth, "rate").unwrap();
    let after = fingerprint(e.page.engine.document_mut());
    assert!(matches!(
        e.page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(e.page.engine.document_mut()), before);
    assert_eq!(e.properties(), ["title", "growth", "cfg"]);
    assert_eq!(e.formula(&e.cell(0, 0)), "=Form1.growth");
    e.same_as_fresh();
    assert!(matches!(e.page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(e.page.engine.document_mut()), after);
    assert_eq!(e.formula(&e.cell(0, 0)), "=Form1.rate");
    e.same_as_fresh();
}

/// R159: random renames, edits and formulas over Form1's keys. After each
/// one the results are what a fresh recalculation gives, and undoing
/// everything gives the first document. `RENAME_FUZZ=<runs>` runs more.
#[test]
fn r159_random_renames_match_a_fresh_recalculation() {
    use super::undo_fuzz::Random;
    let runs = std::env::var("RENAME_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40u64);
    let keys = ["title", "growth", "cfg", "rate", "speed", "note"];
    for seed in 0..runs {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut e = example(&[
            (0, 0, "=Form1.growth"),
            (1, 0, "=TESTSUM(Form1.rate, Form1.cfg.x)"),
            (2, 0, "=Form1"),
            (3, 0, "=Rate"),
        ]);
        let growth = e.key("growth");
        e.page.apply(vec![Operation::AddName {
            name: "Rate".into(),
            content: Named::Reference(Reference::new(growth)),
        }]);
        let first = fingerprint(e.page.engine.document_mut());
        let mut records = Vec::new();
        for step in 0..14 {
            let from = keys[random.below(keys.len() as u64) as usize];
            let at = e.key(from);
            let operation = match random.below(5) {
                0 | 1 => Operation::RenameProperty {
                    at,
                    name: keys[random.below(keys.len() as u64) as usize].into(),
                },
                2 => Operation::SetFormula {
                    at,
                    text: format!("=this.{}+1", keys[random.below(keys.len() as u64) as usize]),
                },
                3 => Operation::SetProperty {
                    at: e.key("_return"),
                    slot: Slot::new(Value::text(from)),
                },
                _ => Operation::SetValue {
                    at,
                    value: Value::number(random.below(9) as f64),
                },
            };
            let changes = match e.page.send(Request::Apply(Transaction::new(vec![operation]))) {
                Reply::Apply(Ok(changes)) => changes,
                Reply::Apply(Err(_)) => continue,
                other => panic!("{other:?}"),
            };
            records.push(changes.record);
            let mut fresh = e.page.engine.document().clone();
            fresh.invalidate();
            fresh.recalc(&super::recalc::functions());
            assert_eq!(
                fingerprint(e.page.engine.document_mut()),
                fingerprint(&mut fresh),
                "seed {seed} step {step}"
            );
        }
        for record in records.into_iter().rev() {
            assert!(
                matches!(e.page.send(Request::Undo(record)), Reply::Undo(Ok(_))),
                "seed {seed}"
            );
        }
        assert_eq!(fingerprint(e.page.engine.document_mut()), first, "seed {seed}: undo");
    }
}
