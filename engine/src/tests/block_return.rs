//! R156: `_return` names what a bare reference to a block reads.
//! Every case goes through the byte API.

use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::address::Reference;
use crate::list::List;
use crate::names::Named;
use crate::*;

/// Months, a block whose `data` is the List Jan, Feb, Mar, with a property
/// `total` of 3, and Summary, a Grid that reads it.
struct Example {
    page: Page,
    months: BlockId,
    summary: BlockId,
}

fn example(cells: &[(u32, u32, &str)]) -> Example {
    let mut page = Page::new();
    let list = List::from_slots(["Jan", "Feb", "Mar"].map(|month| Slot::new(Value::text(month)))).unwrap();
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let total = page.engine.document_mut().keys.intern("total");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(Value::from(list)),
        },
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(total)),
            slot: Slot::new(Value::number(3.0)),
        },
        Operation::RenameBlock {
            block: new,
            name: "Months".into(),
        },
    ]);
    let Made::Block(months) = changes.made[0] else { panic!() };
    let summary = page.grid("Summary", cells);
    Example { page, months, summary }
}

impl Example {
    fn set_return(&mut self, value: Value) -> Changes {
        let key = self.page.engine.document_mut().keys.intern("_return");
        self.page.apply(vec![Operation::SetProperty {
            at: Address::block(self.months).then(Step::Key(key)),
            slot: Slot::new(value),
        }])
    }

    fn set_property(&mut self, name: &str, value: Value) {
        let key = self.page.engine.document_mut().keys.intern(name);
        self.page.apply(vec![Operation::SetProperty {
            at: Address::block(self.months).then(Step::Key(key)),
            slot: Slot::new(value),
        }]);
    }

    fn shown(&self, block: BlockId, row: u32, column: u32) -> String {
        let at = self.page.cell(block, row, column);
        match self.page.engine.document().result(&at).expect("a result").value {
            Value::Literal(Literal::Number(n)) => n.to_string(),
            Value::Literal(Literal::Text(text)) => text.to_string(),
            Value::List(list) => format!("List of {}", list.len()),
            Value::Object(_) => "Object".into(),
            Value::Error(error) => error.kind.model_name().into(),
            other => format!("{other:?}"),
        }
    }

    /// What Summary's A1 shows.
    fn a1(&self) -> String {
        self.shown(self.summary, 0, 0)
    }
}

#[test]
fn r156_a_bare_block_reads_what_its_return_names() {
    let mut e = example(&[(0, 0, "=Months")]);
    // No `_return`: the whole block, as before.
    assert_eq!(e.a1(), "Object");
    e.set_return(Value::text("data"));
    assert_eq!(e.a1(), "List of 3");
    e.set_return(Value::text("TOTAL"));
    assert_eq!(e.a1(), "3");
}

#[test]
fn r156_a_return_that_names_nothing_reads_the_whole_block_without_an_error() {
    let mut e = example(&[(0, 0, "=Months")]);
    for value in [
        Value::text("missing"),
        Value::text("_return"),
        Value::text(""),
        Value::number(1.0),
        Value::Empty,
    ] {
        e.set_return(value);
        assert_eq!(e.a1(), "Object");
    }
}

#[test]
fn r156_only_a_bare_reference_changes() {
    let mut e = example(&[(0, 0, "=Months[2]"), (0, 1, "=Months.total"), (0, 2, "=Months.data")]);
    e.set_return(Value::text("total"));
    assert_eq!(e.shown(e.summary, 0, 0), "Feb");
    assert_eq!(e.shown(e.summary, 0, 1), "3");
    assert_eq!(e.shown(e.summary, 0, 2), "List of 3");
}

#[test]
fn r156_readers_follow_a_change_to_return_or_to_what_it_names() {
    let mut e = example(&[(0, 0, "=Months")]);
    let changes = e.set_return(Value::text("total"));
    assert_eq!(e.a1(), "3");
    e.set_property("total", Value::number(4.0));
    assert_eq!(e.a1(), "4");
    // A property named now that wasn't there before.
    e.set_return(Value::text("count"));
    assert_eq!(e.a1(), "Object");
    e.set_property("count", Value::number(12.0));
    assert_eq!(e.a1(), "12");
    let mut fresh = e.page.engine.document().clone();
    fresh.invalidate();
    fresh.recalc(&super::recalc::functions());
    assert_eq!(fingerprint(e.page.engine.document_mut()), fingerprint(&mut fresh));
    let _ = changes;
}

#[test]
fn r156_setting_return_undoes_in_one_step() {
    let mut e = example(&[(0, 0, "=Months")]);
    let before = fingerprint(e.page.engine.document_mut());
    let changes = e.set_return(Value::text("total"));
    assert!(matches!(e.page.send(Request::Undo(changes.record)), Reply::Undo(Ok(_))));
    assert_eq!(fingerprint(e.page.engine.document_mut()), before);
    assert_eq!(e.a1(), "Object");
}

#[test]
fn r156_this_and_a_name_that_points_at_the_block_follow_return_too() {
    let mut e = example(&[]);
    e.page.apply(vec![Operation::AddName {
        name: "Calendar".into(),
        content: Named::Reference(Reference::new(Address::block(e.months))),
    }]);
    let note = e.page.engine.document_mut().keys.intern("note");
    let at = Address::block(e.months).then(Step::Key(note));
    e.page.apply(vec![
        Operation::SetFormula {
            at: at.clone(),
            text: "=this".into(),
        },
        Operation::SetFormula {
            at: e.page.cell(e.summary, 0, 0),
            text: "=Calendar".into(),
        },
    ]);
    let note = |e: &Example| format!("{:?}", e.page.engine.document().result(&at).unwrap().value.kind());
    assert_eq!(e.a1(), "Object");
    e.set_return(Value::text("total"));
    assert_eq!(e.a1(), "3");
    assert_eq!(note(&e), format!("{:?}", ValueKind::Literal));
    e.set_property("total", Value::number(5.0));
    assert_eq!(e.a1(), "5");
}

#[test]
fn r156_a_duplicated_block_keeps_its_return() {
    let mut e = example(&[(0, 0, "=Copy")]);
    e.set_return(Value::text("total"));
    let made = e.page.apply(vec![Operation::CopyBlock {
        block: e.months,
        name: "Copy".into(),
        layout: Value::Empty,
    }]);
    assert!(matches!(made.made[..], [Made::Block(_)]));
    assert_eq!(e.a1(), "3");
}

/// R156: random changes to Months' `_return`, to the properties it may name
/// and to formulas reading Months bare, from Summary, from a Name and from
/// inside Months (`this`). After each one the results must be what a fresh
/// recalculation gives, and undoing everything gives the first document.
/// `RETURN_FUZZ=<runs>` runs more.
#[test]
fn r156_random_return_changes_match_a_fresh_recalculation() {
    use super::undo_fuzz::Random;
    let runs = std::env::var("RETURN_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(60u64);
    for seed in 0..runs {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut e = example(&[(0, 0, "=Months"), (1, 0, "=TESTSUM(Calendar)"), (2, 0, "=Months.total")]);
        e.page.apply(vec![Operation::AddName {
            name: "Calendar".into(),
            content: Named::Reference(Reference::new(Address::block(e.months))),
        }]);
        let first = fingerprint(e.page.engine.document_mut());
        let mut records = Vec::new();
        for step in 0..12 {
            let keys = ["_return", "total", "count", "note", "data"];
            let name = keys[random.below(keys.len() as u64) as usize];
            let key = e.page.engine.document_mut().keys.intern(name);
            let at = Address::block(e.months).then(Step::Key(key));
            let operation = match (name, random.below(4)) {
                ("_return", 0) => Operation::RemoveProperty { at },
                ("_return", _) => {
                    let names = ["data", "total", "count", "note", "_return", "nothing"];
                    Operation::SetProperty {
                        at,
                        slot: Slot::new(Value::text(names[random.below(names.len() as u64) as usize])),
                    }
                }
                ("data", _) => continue,
                (_, 0) => Operation::RemoveProperty { at },
                ("note", 1) => Operation::SetFormula {
                    at,
                    text: "=TESTSUM(this)".into(),
                },
                ("note", _) => Operation::SetFormula {
                    at,
                    text: "=this".into(),
                },
                (_, _) => Operation::SetProperty {
                    at,
                    slot: Slot::new(Value::number(random.below(9) as f64)),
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
