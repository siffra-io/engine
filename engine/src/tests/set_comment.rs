//! R184: `set_comment` changes a comment where it stands, keeping
//! its id and anchor: resolve and reopen, edit a message, remove a reply.

use super::recalc::Sheet;
use crate::*;

fn apply(s: &mut Sheet, operations: Vec<Operation>) -> Result<Applied, EngineError> {
    s.doc.apply(Transaction::new(operations), &s.functions)
}

fn message(text: &str) -> Object {
    let mut message = Object::new();
    for (key, value) in [
        ("content", text),
        ("person", "Siffra"),
        ("timestamp", "2026-11-09T12:00:00"),
    ] {
        message.set(key, Slot::new(Value::text(value))).unwrap();
    }
    message
}

/// A comment's Object: these messages, and `resolved_by` when given.
fn object(messages: &[&str], resolved_by: Option<&str>) -> Object {
    let list = List::from_slots(messages.iter().map(|m| Slot::new(message(m).into()))).unwrap();
    let mut object = Object::new();
    object.set("messages", Slot::new(list.into())).unwrap();
    if let Some(person) = resolved_by {
        object.set("resolved_by", Slot::new(Value::text(person))).unwrap();
    }
    object
}

fn contents(s: &Sheet, comment: CommentId) -> Vec<String> {
    let messages = s.doc.comment(comment).unwrap().messages().unwrap();
    messages
        .iter()
        .map(|slot| match slot.value() {
            Some(Value::Object(m)) => match m.get("content").and_then(Slot::value) {
                Some(Value::Literal(Literal::Text(t))) => t.to_string(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect()
}

fn resolved(s: &Sheet, comment: CommentId) -> bool {
    s.doc.comment(comment).unwrap().object().get("resolved_by").is_some()
}

/// A comment on A1 with three messages.
fn thread() -> (Sheet, CommentId) {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.recalc();
    let anchor = s.at("A1");
    let made = apply(
        &mut s,
        vec![
            Operation::AddComment {
                anchor,
                message: message("first"),
            },
            Operation::AddMessage {
                comment: CommentId::made_by(0),
                message: message("second"),
            },
            Operation::AddMessage {
                comment: CommentId::made_by(0),
                message: message("third"),
            },
        ],
    )
    .unwrap()
    .made;
    let [Made::Comment(comment)] = made[..] else {
        panic!("{made:?}")
    };
    (s, comment)
}

fn set(s: &mut Sheet, comment: CommentId, object: Object) -> Result<Applied, EngineError> {
    apply(s, vec![Operation::SetComment { comment, object }])
}

#[test]
fn r184_a_thread_is_resolved_and_reopened_where_it_stands() {
    let (mut s, comment) = thread();
    let anchor = s.doc.comment(comment).unwrap().anchor.clone();
    set(&mut s, comment, object(&["first", "second", "third"], Some("Siffra"))).unwrap();
    assert!(resolved(&s, comment));
    assert_eq!(s.doc.comments().count(), 1);
    assert_eq!(
        format!("{:?}", s.doc.comment(comment).unwrap().anchor),
        format!("{anchor:?}")
    );
    set(&mut s, comment, object(&["first", "second", "third"], None)).unwrap();
    assert!(!resolved(&s, comment));
    // Undo puts back exactly what was there, in one step.
    let reopen = set(&mut s, comment, object(&["first", "second", "third"], Some("Ana"))).unwrap();
    s.doc.undo(&reopen.record, &s.functions).unwrap();
    assert!(!resolved(&s, comment));
    s.doc.redo(&reopen.record, &s.functions).unwrap();
    assert!(resolved(&s, comment));
}

#[test]
fn r184_a_message_is_edited_as_one_undo_step() {
    let (mut s, comment) = thread();
    let edit = set(&mut s, comment, object(&["first", "second, edited", "third"], None)).unwrap();
    assert_eq!(contents(&s, comment), ["first", "second, edited", "third"]);
    s.doc.undo(&edit.record, &s.functions).unwrap();
    assert_eq!(contents(&s, comment), ["first", "second", "third"]);
    s.doc.redo(&edit.record, &s.functions).unwrap();
    assert_eq!(contents(&s, comment), ["first", "second, edited", "third"]);
}

#[test]
fn r184_a_reply_is_removed_as_one_undo_step() {
    let (mut s, comment) = thread();
    let removed = set(&mut s, comment, object(&["first", "third"], None)).unwrap();
    assert_eq!(contents(&s, comment), ["first", "third"]);
    s.doc.undo(&removed.record, &s.functions).unwrap();
    assert_eq!(contents(&s, comment), ["first", "second", "third"]);
}

#[test]
fn r184_r67_still_holds_after_every_change() {
    let (mut s, comment) = thread();
    // No messages at all, or none left.
    assert_eq!(
        set(&mut s, comment, Object::new()).unwrap_err(),
        EngineError::MissingProperty
    );
    assert_eq!(
        set(&mut s, comment, object(&[], None)).unwrap_err(),
        EngineError::MissingProperty
    );
    // A message without its person.
    let mut bad = object(&["first"], None);
    let mut lacking = message("x");
    lacking.remove("person");
    bad.set(
        "messages",
        Slot::new(List::from_slots([Slot::new(lacking.into())]).unwrap().into()),
    )
    .unwrap();
    assert_eq!(set(&mut s, comment, bad).unwrap_err(), EngineError::MissingProperty);
    // `messages` holding something other than message Objects.
    let mut odd = Object::new();
    odd.set(
        "messages",
        Slot::new(List::from_slots([Slot::new(Value::number(1.0))]).unwrap().into()),
    )
    .unwrap();
    assert_eq!(set(&mut s, comment, odd).unwrap_err(), EngineError::InvalidShape);
    // A comment that isn't there.
    assert_eq!(
        set(&mut s, CommentId(99), object(&["first"], None)).unwrap_err(),
        EngineError::MissingComment
    );
    // Every refusal left the thread as it was.
    assert_eq!(contents(&s, comment), ["first", "second", "third"]);
}
