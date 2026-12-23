//! R195: writing slots. A slot is a tag byte and its payload; a record with
//! a style or a validation wraps its slot in tag 16. A formula is written as
//! its text (R55), printed where its slot is.

use crate::address::Root;
use crate::document::Document;
use crate::file::bytes::FileWriter;
use crate::file::refs::{Texts, address, position};
use crate::formula_printer::Printer;
use crate::functions::Functions;
use crate::grid::Grid;
use crate::kinds::ValueKind;
use crate::object::Object;
use crate::slot::{Input, Slot};
use crate::table::Table;
use crate::value::{ErrorValue, Literal, Value};

pub(crate) const T_EMPTY: u8 = 0;
pub(crate) const T_NUMBER: u8 = 1;
pub(crate) const T_TRUE: u8 = 2;
pub(crate) const T_FALSE: u8 = 3;
pub(crate) const T_TEXT: u8 = 4;
pub(crate) const T_DATE: u8 = 5;
pub(crate) const T_TIME: u8 = 6;
pub(crate) const T_DATETIME: u8 = 7;
pub(crate) const T_DURATION: u8 = 8;
pub(crate) const T_ERROR: u8 = 9;
pub(crate) const T_FORMULA: u8 = 10;
pub(crate) const T_OBJECT: u8 = 11;
pub(crate) const T_LIST: u8 = 12;
pub(crate) const T_ARRAY: u8 = 13;
pub(crate) const T_TABLE: u8 = 14;
pub(crate) const T_GRID: u8 = 15;
pub(crate) const T_RECORD: u8 = 16;
/// Tags from here up carry their length (R195, F5).
pub(crate) const T_SIZED: u8 = 64;
/// A Table with calculated fields (R239): what `T_TABLE` holds, then the
/// fields' formulas.
pub(crate) const T_CALCULATED_TABLE: u8 = 64;

/// What writes slots: the document (for key spellings and printing
/// formulas), the texts, and the root a formula is printed for.
pub(crate) struct Writer<'a> {
    pub(crate) doc: &'a Document,
    pub(crate) functions: &'a Functions,
    pub(crate) texts: &'a mut Texts,
    /// The block a formula's bare `B3` means; `None` for a named
    /// item, a comment, a look or a validation object.
    pub(crate) own: Option<Root>,
}

impl Writer<'_> {
    /// R195, R199: a formula's text, counted from the first cell. A
    /// reference text can't hold is written `#REF!`.
    pub(crate) fn formula_text(&self, tree: &crate::formula::Node, origin: (u32, u32)) -> String {
        let printer = Printer {
            doc: self.doc,
            functions: self.functions,
            origin,
            own: self.own,
            spans: None,
            unnamed_broken: true,
        };
        let mut text = String::from("=");
        match printer.node(tree, &mut text) {
            Ok(()) => text,
            Err(_) => String::from("=#REF!"),
        }
    }

    /// One slot: its record when it has a style or a validation, then its
    /// input.
    pub(crate) fn slot(&mut self, out: &mut FileWriter, slot: &Slot) {
        if slot.style.is_some() || slot.validation.is_some() {
            out.u8(T_RECORD);
            out.var(slot.style.map_or(0, |id| id.0.into()));
            out.var(slot.validation.map_or(0, |id| id.0.into()));
        }
        match &slot.input {
            Input::Value(value) => self.value(out, value),
            Input::Formula(formula) => {
                out.u8(T_FORMULA);
                let text = self.formula_text(formula.tree(), (0, 0));
                self.texts.text(out, &text);
            }
            Input::Text(text) => {
                out.u8(T_FORMULA);
                self.texts.text(out, text);
            }
        }
    }

    pub(crate) fn literal(&mut self, out: &mut FileWriter, literal: &Literal) {
        match literal {
            Literal::Number(n) => {
                out.u8(T_NUMBER);
                out.f64(*n);
            }
            Literal::Boolean(true) => out.u8(T_TRUE),
            Literal::Boolean(false) => out.u8(T_FALSE),
            Literal::Text(text) => {
                out.u8(T_TEXT);
                self.texts.text(out, text);
            }
            Literal::Date(n) => {
                out.u8(T_DATE);
                out.f64(*n);
            }
            Literal::Time(n) => {
                out.u8(T_TIME);
                out.f64(*n);
            }
            Literal::DateTime(n) => {
                out.u8(T_DATETIME);
                out.f64(*n);
            }
            Literal::Duration(n) => {
                out.u8(T_DURATION);
                out.f64(*n);
            }
        }
    }

    pub(crate) fn value(&mut self, out: &mut FileWriter, value: &Value) {
        match value {
            // A function value is never stored (R181); it can't reach here.
            Value::Empty | Value::Function(_) => out.u8(T_EMPTY),
            Value::Literal(literal) => self.literal(out, literal),
            Value::Error(error) => self.error(out, error),
            Value::Object(object) => {
                out.u8(T_OBJECT);
                self.object(out, object);
            }
            Value::List(list) => {
                out.u8(T_LIST);
                out.count(list.len());
                for slot in list.iter() {
                    self.slot(out, slot);
                }
            }
            Value::Array(array) => {
                out.u8(T_ARRAY);
                out.count(array.rows());
                out.count(array.columns());
                out.count(array.filled());
                for ((row, column), slot) in array.filled_cells() {
                    position(out, row as u32);
                    position(out, column as u32);
                    self.slot(out, slot);
                }
                for styles in [array.row_styles().collect::<Vec<_>>(), array.column_styles().collect()] {
                    out.count(styles.len());
                    for (line, style) in styles {
                        position(out, line as u32);
                        out.var(style.0.into());
                    }
                }
            }
            Value::Table(table) if table.field_formulas().next().is_some() => {
                out.u8(T_CALCULATED_TABLE);
                let mut inner = FileWriter::default();
                self.table(&mut inner, table);
                inner.count(table.field_formulas().count());
                for (field, input) in table.field_formulas() {
                    inner.var(field.0.into());
                    let text = match input {
                        Input::Formula(formula) => self.formula_text(formula.tree(), (0, 0)),
                        Input::Text(text) => text.clone(),
                        Input::Value(_) => String::new(),
                    };
                    self.texts.text(&mut inner, &text);
                }
                out.blob(&inner.bytes);
            }
            Value::Table(table) => {
                out.u8(T_TABLE);
                self.table(out, table);
            }
            Value::Grid(grid) => grid_lines(out, grid),
        }
    }

    /// An Object's entries in their order (R27).
    pub(crate) fn object(&mut self, out: &mut FileWriter, object: &Object) {
        out.count(object.len());
        for (key, slot) in object.entries() {
            self.texts.text(out, key);
            self.slot(out, slot);
        }
    }

    pub(crate) fn error(&mut self, out: &mut FileWriter, error: &ErrorValue) {
        out.u8(T_ERROR);
        self.texts.text(out, error.kind.model_name());
        let detail = error.origin.is_some() || !error.addresses.is_empty() || error.reason.is_some();
        out.u8(u8::from(detail));
        if !detail {
            return;
        }
        match &error.origin {
            None => out.u8(0),
            Some(at) => {
                out.u8(1);
                address(out, self.texts, self.doc.keys(), at);
            }
        }
        out.count(error.addresses.len());
        for at in error.addresses.iter() {
            address(out, self.texts, self.doc.keys(), at);
        }
        match &error.reason {
            None => out.u8(0),
            Some(reason) => {
                out.u8(1);
                self.texts.text(out, &reason.code);
                match &reason.function {
                    None => out.u8(0),
                    Some(function) => {
                        out.u8(1);
                        self.texts.text(out, function);
                    }
                }
                out.var(reason.argument.into());
                out.count(reason.values.len());
                for literal in &reason.values {
                    self.literal(out, literal);
                }
                out.u8(reason.received.map_or(0, kind_byte));
            }
        }
    }

    /// A Table's fields, rows and filters. A calculated cell is Empty: its
    /// formula is the field's (R239).
    fn table(&mut self, out: &mut FileWriter, table: &Table) {
        out.var(table.next_field().into());
        let fields = table.fields();
        out.count(fields.len());
        for field in fields {
            out.var(field.id.0.into());
            self.texts.text(out, &field.name);
            out.var(table.field_style(field.id).map_or(0, |id| u64::from(id.0) + 1));
            out.var(table.field_width(field.id).map_or(0, |units| u64::from(units) + 1));
            out.var(table.field_validation(field.id).map_or(0, |id| u64::from(id.0) + 1));
        }
        out.count(table.row_count());
        for row in 0..table.row_count() {
            out.var(table.row_style(row).map_or(0, |id| u64::from(id.0) + 1));
            out.var(table.row_height(row).map_or(0, |units| u64::from(units) + 1));
            for field in fields {
                match table.kept(row, field.id) {
                    Some(slot) => self.slot(out, &slot),
                    None => out.u8(T_EMPTY),
                }
            }
        }
        out.count(table.filters().len());
        for filter in table.filters() {
            out.var(filter.field.0.into());
            out.u8(filter.op.byte());
            self.value(out, &filter.value);
        }
    }
}

/// R157's received-kind byte: the kind's place in R20's list, from 1.
pub(crate) fn kind_byte(kind: ValueKind) -> u8 {
    ValueKind::ALL
        .iter()
        .position(|&k| k == kind)
        .map_or(0, |at| at as u8 + 1)
}

/// A Grid at a block's `data`: tag 15 and its line lists (R195). Its cells
/// go to `CELS` (R196).
fn grid_lines(out: &mut FileWriter, grid: &Grid) {
    out.u8(T_GRID);
    let lists: [Vec<(u32, u32)>; 6] = [
        grid.row_styles().map(|(line, id)| (line, id.0)).collect(),
        grid.column_styles().map(|(line, id)| (line, id.0)).collect(),
        grid.row_sizes().collect(),
        grid.column_sizes().collect(),
        grid.row_validations().map(|(line, id)| (line, id.0)).collect(),
        grid.column_validations().map(|(line, id)| (line, id.0)).collect(),
    ];
    for list in lists {
        out.count(list.len());
        for (line, value) in list {
            position(out, line);
            out.var(value.into());
        }
    }
}
