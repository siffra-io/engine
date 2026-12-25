//! R60, R65: parts are kept once, by content. Validation objects share the
//! table but are never merged (R152): `Dictionary::push`.
//!
//! Two Objects have the same content when they have the same keys with the
//! same values. Keys compare without case (R27, R87) and their order is
//! ignored, inside nested Objects too. Values compare exactly: text keeps its
//! case, and a List's order is part of its content.

use std::collections::HashMap;

use crate::case::fold;
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::value::{Literal, Value};

/// Objects kept once by content (R60, R65). Ids start at 1 and are never
/// reused; nothing is removed (open question 27).
#[derive(Clone, Debug, Default)]
pub(crate) struct Dictionary {
    /// `None` where an undo withdrew an added Object (step 8). Its id stays
    /// taken, and a redo puts the Object back under it.
    items: Vec<Option<Shared<Object>>>,
    ids: HashMap<Vec<u8>, u32>,
}

impl Dictionary {
    /// Stores the Object unless one with the same content is stored, and
    /// answers the id. The first one stored keeps its spelling and order.
    pub(crate) fn add(&mut self, object: Object) -> u32 {
        let key = content_key(&object);
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        self.items.push(Some(Shared::new(object)));
        let id = self.items.len() as u32;
        self.ids.insert(key, id);
        id
    }

    /// Takes the next id with nothing under it (R199).
    pub(crate) fn skip(&mut self) {
        self.items.push(None);
    }

    /// Stores the Object under a new id, even when an equal one is stored
    /// (validations, R152).
    pub(crate) fn push(&mut self, object: Object) -> u32 {
        self.items.push(Some(Shared::new(object)));
        self.items.len() as u32
    }

    /// Puts new content under an existing id, so what points at it keeps
    /// pointing (a validation formula binding a name, gate 6). Content that
    /// another id already holds stays under both ids.
    pub(crate) fn replace(&mut self, id: u32, object: Object) {
        let Some(index) = id.checked_sub(1).map(|index| index as usize) else {
            return;
        };
        let Some(Some(old)) = self.items.get(index) else { return };
        let old = content_key(old);
        if self.ids.get(&old) == Some(&id) {
            self.ids.remove(&old);
        }
        self.ids.entry(content_key(&object)).or_insert(id);
        self.items[index] = Some(Shared::new(object));
    }

    /// Forgets every Object stored after the first `seats` ids, for a
    /// refused transaction (R100): the table is as it was.
    pub(crate) fn truncate(&mut self, seats: usize) {
        self.items.truncate(seats);
        self.ids.retain(|_, id| (*id as usize) <= seats);
    }

    /// Takes an added Object out again, for an undo (step 8). Its id is
    /// never given to another Object (R11).
    pub(crate) fn withdraw(&mut self, id: u32) {
        let Some(index) = id.checked_sub(1).map(|index| index as usize) else {
            return;
        };
        if let Some(Some(old)) = self.items.get(index) {
            let old = content_key(old);
            if self.ids.get(&old) == Some(&id) {
                self.ids.remove(&old);
            }
            self.items[index] = None;
        }
    }

    /// Puts a withdrawn Object back under its id, for a redo (step 8).
    pub(crate) fn restore(&mut self, id: u32, object: Object) {
        let Some(index) = id.checked_sub(1).map(|index| index as usize) else {
            return;
        };
        if index < self.items.len() {
            self.ids.entry(content_key(&object)).or_insert(id);
            self.items[index] = Some(Shared::new(object));
        }
    }

    pub(crate) fn get(&self, id: u32) -> Option<&Object> {
        let index = id.checked_sub(1)?;
        self.items.get(index as usize)?.as_deref()
    }

    /// How many Objects are stored. A withdrawn one doesn't count.
    pub(crate) fn len(&self) -> usize {
        self.items.iter().filter(|item| item.is_some()).count()
    }

    /// How many ids were ever given, withdrawn ones included.
    pub(crate) fn seats(&self) -> usize {
        self.items.len()
    }
}

/// The content of an Object as bytes: equal bytes, equal content.
pub(crate) fn content_key(object: &Object) -> Vec<u8> {
    let mut out = Vec::new();
    write_object(&mut out, object);
    out
}

fn write_object(out: &mut Vec<u8>, object: &Object) {
    let mut entries: Vec<(String, &Slot)> = object.entries().map(|(key, slot)| (fold(key), slot)).collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    out.push(b'O');
    write_count(out, entries.len());
    for (key, slot) in entries {
        write_text(out, &key);
        write_slot(out, slot);
    }
}

fn write_slot(out: &mut Vec<u8>, slot: &Slot) {
    write_id(out, slot.style.map(|style| style.0));
    write_id(out, slot.validation.map(|validation| validation.0));
    match slot.value() {
        Some(value) => write_value(out, value),
        // A formula by its tree's content (R56), or by its text while a
        // file is being opened (R199).
        None => match &slot.input {
            Input::Text(text) => {
                out.push(b'=');
                write_text(out, text);
            }
            _ => {
                out.push(b'F');
                if let Some(formula) = slot.compiled() {
                    formula.tree().key(out);
                }
            }
        },
    }
}

fn write_value(out: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Empty => out.push(b'E'),
        // R182: never in a slot; written for completeness.
        Value::Function(_) => out.push(b'F'),
        Value::Literal(literal) => write_literal(out, literal),
        Value::Error(error) => {
            out.push(b'!');
            // The kind, where it started, and a cycle's addresses (R20).
            write_text(out, &format!("{error:?}"));
        }
        Value::Object(object) => write_object(out, object),
        Value::List(list) => {
            out.push(b'L');
            write_count(out, list.len());
            for slot in list.iter() {
                write_slot(out, slot);
            }
        }
        Value::Array(array) => {
            out.push(b'A');
            write_count(out, array.rows());
            write_count(out, array.columns());
            write_count(out, array.filled());
            for ((row, column), slot) in array.filled_cells() {
                write_count(out, row);
                write_count(out, column);
                write_slot(out, slot);
            }
            write_lines(out, array.row_styles().map(|(line, style)| (line, style.0)));
            write_lines(out, array.column_styles().map(|(line, style)| (line, style.0)));
        }
        Value::Table(table) => {
            out.push(b'T');
            let fields = table.fields();
            write_count(out, fields.len());
            for field in fields {
                write_text(out, &field.name);
                write_id(out, table.field_style(field.id).map(|style| style.0));
                write_id(out, table.field_width(field.id));
                write_id(out, table.field_validation(field.id).map(|id| id.0));
                if let Some(input) = table.field_formula(field.id) {
                    let input = input.clone();
                    write_slot(out, &Slot { input, ..Slot::empty() });
                }
            }
            write_count(out, table.row_count());
            for row in 0..table.row_count() {
                write_id(out, table.row_style(row).map(|style| style.0));
                write_id(out, table.row_height(row));
                for field in fields {
                    if let Some(slot) = table.get(row, field.id) {
                        write_slot(out, slot);
                    }
                }
            }
        }
        Value::Grid(grid) => {
            // A Grid is never inside an Object (R21); written for completeness.
            out.push(b'G');
            write_count(out, grid.len());
            for ((row, column), slot) in grid.cells_current() {
                write_count(out, row as usize);
                write_count(out, column as usize);
                write_slot(out, &slot);
            }
            write_lines(out, grid.row_styles().map(|(line, style)| (line as usize, style.0)));
            write_lines(out, grid.column_styles().map(|(line, style)| (line as usize, style.0)));
            write_lines(out, grid.row_validations().map(|(line, id)| (line as usize, id.0)));
            write_lines(out, grid.column_validations().map(|(line, id)| (line as usize, id.0)));
        }
    }
}

fn write_literal(out: &mut Vec<u8>, literal: &Literal) {
    let (tag, number) = match literal {
        Literal::Text(text) => {
            out.push(b's');
            write_text(out, text);
            return;
        }
        Literal::Boolean(boolean) => {
            out.push(if *boolean { b'1' } else { b'0' });
            return;
        }
        Literal::Number(n) => (b'n', *n),
        Literal::Date(n) => (b'd', *n),
        Literal::Time(n) => (b't', *n),
        Literal::DateTime(n) => (b'D', *n),
        Literal::Duration(n) => (b'u', *n),
    };
    out.push(tag);
    // 0 and -0 are the same number.
    let bits = if number == 0.0 { 0 } else { number.to_bits() };
    out.extend_from_slice(&bits.to_le_bytes());
}

fn write_lines(out: &mut Vec<u8>, lines: impl Iterator<Item = (usize, u32)>) {
    let lines: Vec<(usize, u32)> = lines.collect();
    write_count(out, lines.len());
    for (line, id) in lines {
        write_count(out, line);
        out.extend_from_slice(&id.to_le_bytes());
    }
}

fn write_id(out: &mut Vec<u8>, id: Option<u32>) {
    match id {
        Some(id) => {
            out.push(1);
            out.extend_from_slice(&id.to_le_bytes());
        }
        None => out.push(0),
    }
}

fn write_count(out: &mut Vec<u8>, count: usize) {
    out.extend_from_slice(&(count as u64).to_le_bytes());
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    write_count(out, text.len());
    out.extend_from_slice(text.as_bytes());
}
