//! R67: comments, each an Object anchored to an address, holding a list of
//! messages.

use crate::address::{Address, Reference};
use crate::document::Document;
use crate::error::EngineError;
use crate::list::List;
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::Slot;
use crate::value::Value;

/// A comment's stable id (R67). Ids are counted per document and never reused
/// (R11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommentId(pub u32);

/// The key a comment keeps its messages under, as a List (R67).
pub(crate) const MESSAGES: &str = "messages";

/// The keys every message has (R67).
pub(crate) const MESSAGE_KEYS: [&str; 3] = ["content", "person", "timestamp"];

/// A comment (R67): an Object holding its messages under `messages`, anchored
/// to an address. The anchor is stored as it is, even when nothing is there
/// (R50). Grid inserts and deletes move it like a named reference, and an
/// anchor in deleted lines is kept and marked deleted (R42).
#[derive(Clone, Debug)]
pub struct Comment {
    pub anchor: Reference,
    object: Object,
}

impl Comment {
    /// A comment from its anchor and Object, for a sealed record put back
    /// (step 7).
    pub(crate) fn from_parts(anchor: Reference, object: Object) -> Comment {
        Comment { anchor, object }
    }

    pub fn object(&self) -> &Object {
        &self.object
    }

    /// The messages, oldest first. Only `add_comment` makes a comment, always
    /// with a List, so this is `None` only if that ever changes.
    pub fn messages(&self) -> Option<&List> {
        match self.object.get(MESSAGES).and_then(Slot::value) {
            Some(Value::List(list)) => Some(list),
            _ => None,
        }
    }
}

impl Document {
    /// A comment thread by its id (R67).
    pub fn comment(&self, id: CommentId) -> Option<&Comment> {
        self.comments.get(&id)
    }

    /// Every comment thread, with its id.
    pub fn comments(&self) -> impl Iterator<Item = (CommentId, &Comment)> {
        self.comments.iter().map(|(&id, comment)| (id, comment))
    }

    /// R67: a message is an Object with at least `content`, `person` and
    /// `timestamp`; one without them, or with one of them Empty, answers
    /// `missing_property`. Only the keys' presence is checked, not their values'
    /// kinds. Its ids must point at
    /// something (R60, R65).
    fn check_message(&self, message: &Object) -> Result<(), EngineError> {
        let missing = |key: &&str| {
            message
                .get(key)
                .is_none_or(|slot| slot.value().is_some_and(Value::is_empty))
        };
        if MESSAGE_KEYS.iter().any(missing) {
            return Err(EngineError::MissingProperty);
        }
        self.check_object_pointers(message)
    }
}

/// Changes, crate-only: the outside world goes through `Document::apply` (step 8).
impl Document {
    /// Starts a comment at an address with its first message (R67).
    pub(crate) fn add_comment(&mut self, anchor: Address, message: Object) -> Result<CommentId, EngineError> {
        self.check_message(&message)?;
        let messages = List::from_slots([Slot::new(message.into())])?;
        let mut object = Object::new();
        object.set(MESSAGES, Slot::new(messages.into()))?;
        // Comment ids start at 1, like style and validation ids (R67).
        self.next_comment += 1;
        let id = CommentId(self.next_comment);
        let anchor = Reference::new(anchor);
        self.comments.insert(id, Comment { anchor, object });
        Ok(id)
    }

    /// Adds a message to the end of a comment (R67). A comment id the document
    /// doesn't have answers `missing_comment`.
    pub(crate) fn add_message(&mut self, id: CommentId, message: Object) -> Result<(), EngineError> {
        if !self.comments.contains_key(&id) {
            return Err(EngineError::MissingComment);
        }
        self.check_message(&message)?;
        let comment = self.comments.get_mut(&id).ok_or(EngineError::MissingComment)?;
        comment
            .object
            .update(MESSAGES, |slot| match &mut slot.input {
                crate::slot::Input::Value(Value::List(list)) => Shared::make_mut(list).push(Slot::new(message.into())),
                _ => Err(EngineError::InvalidReference),
            })
            .ok_or(EngineError::MissingProperty)?
    }

    /// R184: puts `object` in place of a comment's whole Object,
    /// keeping its id and anchor, as `set_property` does for a property.
    /// R67 still holds: `messages` is a List of one message or more, each
    /// with `content`, `person` and `timestamp` (`missing_property`
    /// otherwise); anything else under `messages` is `invalid_shape`.
    pub(crate) fn set_comment(&mut self, id: CommentId, object: Object) -> Result<(), EngineError> {
        if !self.comments.contains_key(&id) {
            return Err(EngineError::MissingComment);
        }
        let Some(Value::List(messages)) = object.get(MESSAGES).and_then(Slot::value) else {
            return Err(EngineError::MissingProperty);
        };
        if messages.is_empty() {
            return Err(EngineError::MissingProperty);
        }
        for slot in messages.iter() {
            match slot.value() {
                Some(Value::Object(message)) => self.check_message(message)?,
                _ => return Err(EngineError::InvalidShape),
            }
        }
        self.check_object_pointers(&object)?;
        let comment = self.comments.get_mut(&id).ok_or(EngineError::MissingComment)?;
        comment.object = object;
        Ok(())
    }

    /// R199: a comment a file holds, under its own id, with R184's checks.
    pub(crate) fn put_comment(&mut self, id: CommentId, anchor: Reference, object: Object) -> Result<(), EngineError> {
        if id.0 == 0 || self.comments.contains_key(&id) {
            return Err(EngineError::InvalidShape);
        }
        self.comments.insert(
            id,
            Comment {
                anchor,
                object: Object::new(),
            },
        );
        let checked = self.set_comment(id, object);
        if checked.is_err() {
            self.comments.remove(&id);
        }
        checked
    }

    /// Removes a comment and hands it back. Its id is never reused (R11).
    pub(crate) fn remove_comment(&mut self, id: CommentId) -> Result<Comment, EngineError> {
        self.comments.remove(&id).ok_or(EngineError::MissingComment)
    }
}
