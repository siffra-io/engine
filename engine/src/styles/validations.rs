//! R65: the shared validation table.

use crate::content::Dictionary;
use crate::object::Object;
use crate::slot::ValidationId;

/// One shared table of validation objects (R65). A validation object's fields
/// are open question 2, so each is stored as an Object, kept once by content
/// like a style part (R60), and not checked. Checking slots against them comes
/// in step 6 (R66). Ids start at 1 and are never reused.
#[derive(Clone, Debug, Default)]
pub struct Validations {
    table: Dictionary,
}

impl Validations {
    pub fn get(&self, id: ValidationId) -> Option<&Object> {
        self.table.get(id.0)
    }

    pub fn contains(&self, id: ValidationId) -> bool {
        self.get(id).is_some()
    }

    pub fn len(&self) -> usize {
        self.table.len()
    }

    pub fn is_empty(&self) -> bool {
        self.table.len() == 0
    }

    /// Stores the object under a new id and answers it. Equal objects are
    /// not merged: each rule is its own (R152). The document checks it first
    /// (`Document::add_validation`).
    pub(crate) fn add(&mut self, object: Object) -> ValidationId {
        ValidationId(self.table.push(object))
    }

    /// Takes the next id with no validation under it, for an id a saved
    /// file left out (R199).
    pub(crate) fn skip_seat(&mut self) {
        self.table.skip();
    }

    /// Takes an added validation out again, for an undo (step 8).
    pub(crate) fn withdraw(&mut self, id: ValidationId) {
        self.table.withdraw(id.0);
    }

    /// Puts a withdrawn validation back under its id, for a redo (step 8).
    pub(crate) fn restore(&mut self, id: ValidationId, object: Object) {
        self.table.restore(id.0, object);
    }

    /// How many ids were ever given, withdrawn ones included.
    pub(crate) fn seats(&self) -> usize {
        self.table.seats()
    }

    /// Forgets the validations added after the first `seats` ids, for a
    /// refused transaction (R100).
    pub(crate) fn truncate(&mut self, seats: usize) {
        self.table.truncate(seats);
    }

    /// New content under an existing id (gate 6).
    pub(crate) fn replace(&mut self, id: ValidationId, object: Object) {
        self.table.replace(id.0, object);
    }
}
