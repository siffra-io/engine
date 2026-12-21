//! R67: comments, anchored to an address, holding a list of messages.

use crate::document::DATA;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

fn message(content: &str) -> Object {
    let mut message = Object::new();
    message.set("content", Slot::new(Value::text(content))).unwrap();
    message.set("person", Slot::new(Value::text("Siffra"))).unwrap();
    message
        .set("timestamp", Slot::new(Value::Literal(Literal::DateTime(1.0e12))))
        .unwrap();
    message
}

fn contents(doc: &Document, id: CommentId) -> Vec<String> {
    doc.comment(id)
        .unwrap()
        .messages()
        .unwrap()
        .iter()
        .map(|slot| match slot.value() {
            Some(Value::Object(message)) => match message.get("content").and_then(Slot::value) {
                Some(Value::Literal(Literal::Text(text))) => text.to_string(),
                other => panic!("not text: {other:?}"),
            },
            other => panic!("not a message: {other:?}"),
        })
        .collect()
}

/// A document with one block `Revenue` holding an empty Grid.
fn grid_doc() -> (Document, BlockId) {
    let mut doc = Document::new();
    let block = doc.add_block();
    doc.set_block_name(block, "Revenue").unwrap();
    doc.set_property(block, DATA, Slot::new(Grid::new().into())).unwrap();
    (doc, block)
}

fn cell(doc: &mut Document, block: BlockId, row: u32, column: u32) -> Address {
    let data = doc.keys.intern(DATA);
    Address::block(block)
        .then(Step::Key(data))
        .then(Step::Cell(row, column))
}

fn anchor(doc: &Document, id: CommentId) -> Reference {
    doc.comment(id).unwrap().anchor.clone()
}

#[test]
fn r67_a_comment_is_an_object_holding_a_list_of_messages() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 2, 1);
    let id = doc.add_comment(at.clone(), message("Check this")).unwrap();
    doc.add_message(id, message("Done")).unwrap();
    assert_eq!(contents(&doc, id), ["Check this", "Done"]);
    let comment = doc.comment(id).unwrap();
    assert_eq!(comment.anchor, Reference::new(at));
    // The messages sit under `messages`, a List, so a path can read them.
    let object = comment.object();
    assert!(matches!(
        object.get("messages").and_then(Slot::value),
        Some(Value::List(_))
    ));
    assert_eq!(doc.comments().count(), 1);
}

#[test]
fn r67_a_message_needs_content_person_and_timestamp() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 0, 0);
    for missing in ["content", "person", "timestamp"] {
        let mut partial = message("Hi");
        partial.remove(missing);
        assert_eq!(
            doc.add_comment(at.clone(), partial.clone()).map(|_| ()),
            Err(EngineError::MissingProperty),
            "{missing}"
        );
        let id = doc.add_comment(at.clone(), message("Hi")).unwrap();
        assert_eq!(doc.add_message(id, partial), Err(EngineError::MissingProperty));
        assert_eq!(contents(&doc, id), ["Hi"]);
    }
    // A required key holding Empty is missing too.
    for empty in ["content", "person", "timestamp"] {
        let mut blank = message("Hi");
        blank.set(empty, Slot::empty()).unwrap();
        assert_eq!(
            doc.add_comment(at.clone(), blank).map(|_| ()),
            Err(EngineError::MissingProperty),
            "{empty}"
        );
    }
    // Keys ignore case, more fields are stored, and only presence is checked.
    let mut other = Object::new();
    other.set("CONTENT", number(42.0)).unwrap();
    other.set("Person", Slot::new(Value::boolean(false))).unwrap();
    other.set("timeStamp", Slot::new(Value::text("yesterday"))).unwrap();
    other.set("reaction", Slot::new(Value::text("+1"))).unwrap();
    doc.add_comment(at, other).unwrap();
}

#[test]
fn r67_a_comment_id_the_document_doesnt_have_answers_missing_comment() {
    let mut doc = Document::new();
    assert_eq!(
        doc.add_message(CommentId(4), message("Hi")),
        Err(EngineError::MissingComment)
    );
    assert_eq!(
        doc.remove_comment(CommentId(4)).map(|_| ()),
        Err(EngineError::MissingComment)
    );
    assert!(doc.comment(CommentId(4)).is_none());
}

#[test]
fn r67_comment_ids_start_at_1() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 0, 0);
    assert_eq!(doc.add_comment(at.clone(), message("One")), Ok(CommentId(1)));
    assert_eq!(doc.add_comment(at, message("Two")), Ok(CommentId(2)));
    assert!(doc.comment(CommentId(0)).is_none());
}

#[test]
fn r67_a_comment_always_has_a_message() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 0, 0);
    let id = doc.add_comment(at, message("First")).unwrap();
    assert_eq!(doc.comment(id).unwrap().messages().map(List::len), Some(1));
}

#[test]
fn r67_comment_ids_are_never_reused() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 0, 0);
    let first = doc.add_comment(at.clone(), message("One")).unwrap();
    let removed = doc.remove_comment(first).unwrap();
    assert_eq!(removed.messages().unwrap().len(), 1);
    let second = doc.add_comment(at, message("Two")).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        doc.add_message(first, message("Late")),
        Err(EngineError::MissingComment)
    );
}

#[test]
fn r67_an_anchor_is_stored_as_it_is() {
    let mut doc = Document::new();
    let nowhere = Address::block(BlockId(42)).then(Step::Cell(0, 0));
    let id = doc.add_comment(nowhere.clone(), message("Orphan")).unwrap();
    assert_eq!(anchor(&doc, id), Reference::new(nowhere));
}

#[test]
fn r67_a_message_with_a_dangling_style_answers_missing_style() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 0, 0);
    let mut styled = message("Hi");
    styled.set("content", number(1.0).with_style(StyleId(3))).unwrap();
    assert_eq!(doc.add_comment(at, styled).map(|_| ()), Err(EngineError::MissingStyle));
    assert_eq!(doc.comments().count(), 0);
}

#[test]
fn r67_comments_move_with_inserted_and_deleted_lines() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 10, 3);
    let id = doc.add_comment(at, message("Here")).unwrap();
    doc.shift_lines(block, Axis::Rows, LineShift::Insert { at: 5, count: 2 })
        .unwrap();
    assert_eq!(anchor(&doc, id), Reference::new(cell(&mut doc, block, 12, 3)));
    doc.shift_lines(block, Axis::Columns, LineShift::Delete { at: 0, count: 2 })
        .unwrap();
    assert_eq!(anchor(&doc, id), Reference::new(cell(&mut doc, block, 12, 1)));
    // A comment before the change stays.
    let before = cell(&mut doc, block, 0, 0);
    let still = doc.add_comment(before.clone(), message("Top")).unwrap();
    doc.shift_lines(block, Axis::Rows, LineShift::Insert { at: 5, count: 1 })
        .unwrap();
    assert_eq!(anchor(&doc, still), Reference::new(before));
}

#[test]
fn r67_a_comment_on_deleted_lines_is_kept_and_marked_deleted() {
    let (mut doc, block) = grid_doc();
    let at = cell(&mut doc, block, 4, 0);
    let id = doc.add_comment(at.clone(), message("Gone")).unwrap();
    doc.shift_lines(block, Axis::Rows, LineShift::Delete { at: 3, count: 2 })
        .unwrap();
    let kept = anchor(&doc, id);
    assert!(kept.deleted);
    assert_eq!(kept.target, at);
    assert_eq!(contents(&doc, id), ["Gone"]);
    // Later changes leave it where it was.
    doc.shift_lines(block, Axis::Rows, LineShift::Insert { at: 0, count: 1 })
        .unwrap();
    assert_eq!(anchor(&doc, id).target, at);
}

#[test]
fn r67_a_comment_pushed_past_the_edge_answers_out_of_range() {
    let (mut doc, block) = grid_doc();
    let edge = cell(&mut doc, block, 1_048_575, 0);
    let id = doc.add_comment(edge.clone(), message("Edge")).unwrap();
    assert_eq!(
        doc.shift_lines(block, Axis::Rows, LineShift::Insert { at: 0, count: 1 })
            .map(|_| ()),
        Err(EngineError::OutOfRange)
    );
    assert_eq!(anchor(&doc, id), Reference::new(edge));
}

#[test]
fn r67_comments_on_other_blocks_dont_move() {
    let (mut doc, block) = grid_doc();
    let other = doc.add_block();
    doc.set_property(other, DATA, Slot::new(Grid::new().into())).unwrap();
    let there = cell(&mut doc, other, 9, 9);
    let id = doc.add_comment(there.clone(), message("Elsewhere")).unwrap();
    doc.shift_lines(block, Axis::Rows, LineShift::Insert { at: 0, count: 3 })
        .unwrap();
    assert_eq!(anchor(&doc, id), Reference::new(there));
}
