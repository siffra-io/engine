//! R112: the find question: text in the text values of every slot, and in
//! formula text when asked.

use crate::address::{Address, Keys, Step};
use crate::document::Document;
use crate::error::EngineError;
use crate::functions::Functions;
use crate::names::Named;
use crate::slot::{Input, Slot};
use crate::value::{Literal, Value};
use crate::wire::answer::Match;
use crate::wire::codes::find;
use crate::wire::questions::units;
use crate::wire::request::FindAsk;

impl Document {
    /// Find (R112): text in the text values of every slot (results, for a
    /// formula), and with `formulas` in formula text too.
    pub(crate) fn find_text(&self, ask: &FindAsk, functions: &Functions) -> Result<Vec<Match>, EngineError> {
        if let Some(within) = &ask.within {
            crate::new_ids::outside(within)?;
        }
        let mut found = Vec::new();
        if ask.text.is_empty() {
            return Ok(found);
        }
        let mut slots = Vec::new();
        for (&id, block) in &self.blocks {
            for (key, slot) in block.object().entries() {
                if let Some(key) = self.keys.id(key) {
                    every_slot(slot, Address::block(id).then(Step::Key(key)), &self.keys, &mut slots);
                }
            }
        }
        for (&id, item) in &self.names {
            if let Named::Value(slot) = &item.content {
                every_slot(slot, Address::name(id), &self.keys, &mut slots);
            }
        }
        for (at, formula) in slots {
            if ask.within.as_ref().is_some_and(|within| !within.covers(&at)) {
                continue;
            }
            if let Ok(computed) = self.result(&at)
                && let Value::Literal(Literal::Text(text)) = &computed.value
            {
                matches_in(text, &at, ask, &mut found);
            }
            if formula && ask.options & find::FORMULAS != 0 {
                let Some(compiled) = self.formula_at(&at) else { continue };
                if let Ok(text) = self.formula_text(&compiled, &at, functions) {
                    matches_in(&text, &at, ask, &mut found);
                }
            }
        }
        Ok(found)
    }
}

/// Every slot inside a slot that holds text or a formula, with whether it
/// is a formula.
/// Keys are only looked up: one without an id can't be addressed (gate 7).
fn every_slot(slot: &Slot, address: Address, keys: &Keys, found: &mut Vec<(Address, bool)>) {
    let value = match &slot.input {
        Input::Formula(_) => {
            found.push((address, true));
            return;
        }
        Input::Value(value) => value,
        Input::Text(_) => return,
    };
    match value {
        Value::Literal(Literal::Text(_)) => found.push((address, false)),
        Value::Object(object) => {
            for (key, slot) in object.entries() {
                if let Some(key) = keys.id(key) {
                    every_slot(slot, address.clone().then(Step::Key(key)), keys, found);
                }
            }
        }
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                every_slot(slot, address.clone().then(Step::Item(index as u32)), keys, found);
            }
        }
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                let at = address.clone().then(Step::Element(row as u32, column as u32));
                every_slot(slot, at, keys, found);
            }
        }
        Value::Table(table) => {
            for row in 0..table.row_count() {
                for field in table.fields() {
                    if let Some(slot) = table.get(row, field.id) {
                        let at = address.clone().then(Step::Field(field.id, row as u32));
                        every_slot(slot, at, keys, found);
                    }
                }
            }
        }
        Value::Grid(grid) => {
            for ((row, column), slot) in grid.cells() {
                every_slot(slot, address.clone().then(Step::Cell(row, column)), keys, found);
            }
        }
        _ => {}
    }
}

/// Each place `ask.text` is in `text`, by the find options.
fn matches_in(text: &str, at: &Address, ask: &FindAsk, found: &mut Vec<Match>) {
    let case = ask.options & find::MATCH_CASE != 0;
    let same = |a: char, b: char| {
        if case {
            a == b
        } else {
            a.to_lowercase().eq(b.to_lowercase())
        }
    };
    let needle: Vec<char> = ask.text.chars().collect();
    let hay: Vec<(usize, char)> = text.char_indices().collect();
    let push = |found: &mut Vec<Match>, start: usize, end: usize| {
        found.push(Match {
            at: at.clone(),
            text: text.to_string(),
            start: units(&text[..start]),
            end: units(&text[..end]),
        });
    };
    let fits = |from: usize| {
        needle
            .iter()
            .enumerate()
            .all(|(i, &c)| hay.get(from + i).is_some_and(|&(_, h)| same(h, c)))
    };
    if ask.options & find::WHOLE != 0 {
        if hay.len() == needle.len() && fits(0) {
            push(found, 0, text.len());
        }
        return;
    }
    let mut from = 0;
    while from + needle.len() <= hay.len() {
        if fits(from) {
            let end = hay.get(from + needle.len()).map_or(text.len(), |&(at, _)| at);
            push(found, hay[from].0, end);
            from += needle.len();
        } else {
            from += 1;
        }
    }
}
