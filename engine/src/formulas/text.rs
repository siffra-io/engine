//! R41: the display text built from an address.

use crate::address::{Address, Root, Step, column_letters};
use crate::document::{DATA, Document};
use crate::error::EngineError;
use crate::formula_printer::quote_field;
use crate::reach::At;
use crate::value::Value;

impl Document {
    // --- Display text (R41) ------------------------------------------------

    /// The display text for an address (R41). Names come from the document as
    /// it is now, so a renamed block or field shows its new name. A block with
    /// no `_name` answers `unnamed_block`.
    pub fn address_text(&self, address: &Address) -> Result<String, EngineError> {
        crate::new_ids::outside(address)?;
        let mut text = match address.root {
            Root::Block(id) => {
                self.blocks.get(&id).ok_or(EngineError::MissingBlock)?;
                quote_name(self.block_name(id).ok_or(EngineError::UnnamedBlock)?)
            }
            Root::Name(id) => quote_name(&self.names.get(&id).ok_or(EngineError::MissingBlock)?.name),
        };
        let mut reached = self.reach_root(address.root)?;
        for (index, &step) in address.path.iter().enumerate() {
            let at = reached.at()?;
            let next = self.step(reached, step)?;
            match step {
                Step::Key(id) => {
                    // The short form: a block's `data` is left out before a
                    // position or a cell, never before a key (R41).
                    let short = matches!(address.root, Root::Block(_))
                        && index == 0
                        && self.keys.key(id) == Some(DATA)
                        && matches!(
                            address.path.get(1),
                            Some(Step::Item(_) | Step::Element(..) | Step::Field(..) | Step::Cell(..))
                        );
                    if !short {
                        let object = match at {
                            At::Object(object) => object,
                            At::Value(Value::Object(object)) => object,
                            _ => return Err(EngineError::InvalidReference),
                        };
                        let key = self.keys.key(id).ok_or(EngineError::InvalidReference)?;
                        text.push('.');
                        text.push_str(object.spelling(key).unwrap_or(key));
                    }
                }
                Step::Item(index) => text.push_str(&format!("[{}]", index as u64 + 1)),
                Step::Element(row, column) => text.push_str(&format!("[{}][{}]", row as u64 + 1, column as u64 + 1)),
                Step::Cell(row, column) => text.push_str(&format!("!{}{}", column_letters(column), row as u64 + 1)),
                Step::Field(field, row) => {
                    let At::Value(Value::Table(table)) = at else {
                        return Err(EngineError::InvalidReference);
                    };
                    let name = &table
                        .fields()
                        .iter()
                        .find(|f| f.id == field)
                        .ok_or(EngineError::MissingField)?
                        .name;
                    text.push('[');
                    text.push_str(&quote_field(name));
                    text.push_str(&format!("][{}]", row as u64 + 1));
                }
            }
            reached = next;
        }
        Ok(text)
    }
}

/// R41: a name with a space is quoted with single quotes.
fn quote_name(name: &str) -> String {
    if name.contains(' ') {
        quote(name)
    } else {
        name.to_string()
    }
}

/// Single quotes around the text, with a quote inside doubled, as in Excel:
/// `'Bob''s list'` (R41).
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}
