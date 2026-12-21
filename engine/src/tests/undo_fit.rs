//! Gate 8: records that don't fit change nothing, refused transactions
//! leave every counter as it was, named items in the changed list, "new #k"
//! outside `apply`, and copying beyond Grids.

use super::fingerprint::{fingerprint, namespace_fits};
use super::recalc::Sheet;
use crate::document::DATA;
use crate::*;

fn apply(s: &mut Sheet, operations: Vec<Operation>) -> Result<Applied, EngineError> {
    s.doc.apply(Transaction::new(operations), &s.functions)
}

#[test]
fn r104_a_record_whose_name_was_taken_since_does_not_fit_and_changes_nothing() {
    let mut s = Sheet::new();
    let made = apply(
        &mut s,
        vec![
            Operation::AddName {
                name: "Kx".into(),
                content: Named::Value(Slot::new(Value::number(1.0))),
            },
            Operation::AddBlock,
        ],
    )
    .unwrap()
    .made;
    let [Made::Name(kx), Made::Block(other)] = made[..] else {
        panic!()
    };
    let removed = apply(&mut s, vec![Operation::RemoveName { name: kx }]).unwrap();
    apply(
        &mut s,
        vec![Operation::RenameBlock {
            block: other,
            name: "Kx".into(),
        }],
    )
    .unwrap();
    let before = fingerprint(&mut s.doc);
    let error = s.doc.undo(&removed.record, &s.functions).unwrap_err();
    assert_eq!(error, EngineError::RecordMismatch);
    assert_eq!(fingerprint(&mut s.doc), before);
    assert!(namespace_fits(&s.doc));
    assert!(s.doc.named_item(kx).is_none());
}

#[test]
fn r104_a_removed_block_whose_name_was_taken_since_does_not_come_back() {
    let mut s = Sheet::new();
    let sheet = s.sheet;
    let removed = apply(&mut s, vec![Operation::RemoveBlock { block: sheet }]).unwrap();
    apply(
        &mut s,
        vec![Operation::AddName {
            name: "sheet".into(),
            content: Named::Value(Slot::new(Value::number(1.0))),
        }],
    )
    .unwrap();
    let before = fingerprint(&mut s.doc);
    assert_eq!(
        s.doc.undo(&removed.record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
    assert_eq!(fingerprint(&mut s.doc), before);
    assert!(namespace_fits(&s.doc));
}

#[test]
fn r104_a_sheet_whose_name_was_taken_since_does_not_come_back() {
    let mut s = Sheet::new();
    let made = apply(&mut s, vec![Operation::AddSheet { name: "One".into() }])
        .unwrap()
        .made;
    let [Made::Sheet(one)] = made[..] else { panic!() };
    let removed = apply(&mut s, vec![Operation::RemoveSheet { sheet: one }]).unwrap();
    apply(&mut s, vec![Operation::AddSheet { name: "one".into() }]).unwrap();
    let before = fingerprint(&mut s.doc);
    assert_eq!(
        s.doc.undo(&removed.record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
    assert_eq!(fingerprint(&mut s.doc), before);
}

#[test]
fn r100_a_refused_transaction_uses_up_no_ids() {
    let mut s = Sheet::new();
    let counters = s.doc.counters();
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(42.0))).unwrap();
    let a1 = s.at("A1");
    let error = apply(
        &mut s,
        vec![
            Operation::AddBlock,
            Operation::AddSheet { name: "One".into() },
            Operation::AddName {
                name: "Rates".into(),
                content: Named::Value(Slot::new(Value::number(1.0))),
            },
            Operation::AddComment {
                anchor: a1.clone(),
                message: {
                    let mut message = Object::new();
                    for key in ["content", "person", "timestamp"] {
                        message.set(key, Slot::new(Value::text("x"))).unwrap();
                    }
                    message
                },
            },
            Operation::AddStyle {
                look: LookParts {
                    fill: Some(fill),
                    number_format: Some("0.0".into()),
                    ..LookParts::default()
                },
            },
            Operation::AddValidation { object: Object::new() },
            Operation::SetFormula {
                at: a1,
                text: "=1+".into(),
            },
        ],
    )
    .unwrap_err();
    assert_eq!(error, EngineError::InvalidFormula);
    assert_eq!(s.doc.counters(), counters);
    // The next add gets the id the refused one would have had.
    let made = apply(&mut s, vec![Operation::AddBlock]).unwrap().made;
    assert_eq!(made, vec![Made::Block(BlockId(counters.0))]);
}

#[test]
fn r107_the_changed_list_names_named_items_whose_result_changed() {
    let mut s = Sheet::new();
    let a1 = s.at("A1");
    let made = apply(
        &mut s,
        vec![
            Operation::AddName {
                name: "Rates".into(),
                content: Named::Reference(Reference::new(a1.clone())),
            },
            Operation::AddName {
                name: "Again".into(),
                content: Named::Reference(Reference::new(Address::name(NameId::made_by(0)))),
            },
        ],
    )
    .unwrap()
    .made;
    let [Made::Name(rates), Made::Name(again)] = made[..] else {
        panic!()
    };
    let applied = apply(
        &mut s,
        vec![Operation::SetValue {
            at: a1,
            value: Value::number(3.0),
        }],
    )
    .unwrap();
    assert!(applied.changed.properties.contains(&Address::name(rates)));
    assert!(applied.changed.properties.contains(&Address::name(again)));
    let b1 = s.at("B1");
    let applied = apply(
        &mut s,
        vec![Operation::SetValue {
            at: b1,
            value: Value::number(3.0),
        }],
    )
    .unwrap();
    assert!(!applied.changed.properties.contains(&Address::name(rates)));
}

#[test]
fn r108_new_k_outside_apply_is_invalid_reference() {
    let mut s = Sheet::new();
    let data = s.doc.keys.intern(DATA);
    for at in [
        Address::block(BlockId::made_by(0))
            .then(Step::Key(data))
            .then(Step::Cell(0, 0)),
        Address::name(NameId::made_by(1)),
    ] {
        assert_eq!(s.doc.result(&at).unwrap_err(), EngineError::InvalidReference);
        assert_eq!(s.doc.check(&at).unwrap_err(), EngineError::InvalidReference);
        assert_eq!(s.doc.shown_style(&at).unwrap_err(), EngineError::InvalidReference);
        assert_eq!(s.doc.address_text(&at).unwrap_err(), EngineError::InvalidReference);
        assert!(s.doc.reach(&at).is_err());
    }
    assert!(s.doc.block(BlockId::made_by(0)).is_none());
    assert!(s.doc.named_item(NameId::made_by(0)).is_none());
}

#[test]
fn r104_withdrawing_a_look_something_still_uses_does_not_fit() {
    let mut s = Sheet::new();
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(5.0))).unwrap();
    let added = apply(
        &mut s,
        vec![Operation::AddStyle {
            look: LookParts {
                fill: Some(fill),
                ..LookParts::default()
            },
        }],
    )
    .unwrap();
    let [Made::Style(style)] = added.made[..] else { panic!() };
    let a1 = s.at("A1");
    apply(
        &mut s,
        vec![Operation::SetStyle {
            at: a1,
            style: Some(style),
        }],
    )
    .unwrap();
    let before = fingerprint(&mut s.doc);
    assert_eq!(
        s.doc.undo(&added.record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
    assert_eq!(fingerprint(&mut s.doc), before);
    assert!(s.doc.styles().contains(style));
}
