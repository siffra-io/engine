//! R104: whether what the document holds is exactly what a change record
//! says it holds. Stored content only: input, style id, validation id, key
//! order and spelling (R27, R31). Results are never compared (R33). Shared
//! values that are the same pointer are the same without looking inside
//! (R24).

use crate::array::Array;
use crate::comments::Comment;
use crate::document::{Block, Sheet};
use crate::filters::RowFilter;
use crate::grid::Grid;
use crate::list::List;
use crate::names::{Named, NamedItem};
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::table::{Table, TableRow};
use crate::value::{Literal, Value};

pub(crate) fn same_slot(a: &Slot, b: &Slot) -> bool {
    a.style == b.style && a.validation == b.validation && same_input(&a.input, &b.input)
}

pub(crate) fn same_option<T>(a: Option<&T>, b: Option<&T>, same: impl Fn(&T, &T) -> bool) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (None, None) => true,
        _ => false,
    }
}

pub(crate) fn same_input(a: &Input, b: &Input) -> bool {
    match (a, b) {
        (Input::Formula(a), Input::Formula(b)) => {
            if a.same_tree(b) {
                return true;
            }
            let (mut x, mut y) = (Vec::new(), Vec::new());
            a.tree().key(&mut x);
            b.tree().key(&mut y);
            x == y
        }
        (Input::Value(a), Input::Value(b)) => same_value(a, b),
        (Input::Text(a), Input::Text(b)) => a == b,
        _ => false,
    }
}

pub(crate) fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Empty, Value::Empty) => true,
        (Value::Literal(a), Value::Literal(b)) => same_literal(a, b),
        (Value::Error(a), Value::Error(b)) => Shared::ptr_eq(a, b) || **a == **b,
        (Value::Object(a), Value::Object(b)) => Shared::ptr_eq(a, b) || same_object(a, b),
        (Value::List(a), Value::List(b)) => Shared::ptr_eq(a, b) || same_list(a, b),
        (Value::Array(a), Value::Array(b)) => Shared::ptr_eq(a, b) || same_array(a, b),
        (Value::Table(a), Value::Table(b)) => Shared::ptr_eq(a, b) || same_table(a, b),
        (Value::Grid(a), Value::Grid(b)) => Shared::ptr_eq(a, b) || same_grid(a, b),
        _ => false,
    }
}

/// Numbers compare by their bits: what is stored, exactly.
fn same_literal(a: &Literal, b: &Literal) -> bool {
    match (a, b) {
        (Literal::Text(a), Literal::Text(b)) => a == b,
        (Literal::Boolean(a), Literal::Boolean(b)) => a == b,
        (Literal::Number(a), Literal::Number(b))
        | (Literal::Date(a), Literal::Date(b))
        | (Literal::Time(a), Literal::Time(b))
        | (Literal::DateTime(a), Literal::DateTime(b))
        | (Literal::Duration(a), Literal::Duration(b)) => a.to_bits() == b.to_bits(),
        _ => false,
    }
}

/// Keys in the same order with the same spelling (R27).
pub(crate) fn same_object(a: &Object, b: &Object) -> bool {
    a.len() == b.len()
        && a.entries()
            .zip(b.entries())
            .all(|((x, s), (y, t))| x == y && same_slot(s, t))
}

fn same_list(a: &List, b: &List) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(s, t)| same_slot(s, t))
}

fn same_array(a: &Array, b: &Array) -> bool {
    a.rows() == b.rows()
        && a.columns() == b.columns()
        && a.filled() == b.filled()
        && a.filled_cells()
            .zip(b.filled_cells())
            .all(|((x, s), (y, t))| x == y && same_slot(s, t))
        && a.row_styles().eq(b.row_styles())
        && a.column_styles().eq(b.column_styles())
}

fn same_table(a: &Table, b: &Table) -> bool {
    let (fields, others) = (a.fields(), b.fields());
    if fields.len() != others.len() || a.row_count() != b.row_count() {
        return false;
    }
    let fields_same = fields.iter().zip(others).all(|(f, g)| {
        f.id == g.id
            && f.name == g.name
            && a.field_style(f.id) == b.field_style(g.id)
            && a.field_width(f.id) == b.field_width(g.id)
            && a.field_validation(f.id) == b.field_validation(g.id)
            && same_option(a.field_formula(f.id), b.field_formula(g.id), same_input)
    });
    fields_same
        && same_filters(a.filters(), b.filters())
        && (0..a.row_count()).all(|row| {
            a.row_style(row) == b.row_style(row)
                && a.row_height(row) == b.row_height(row)
                && fields
                    .iter()
                    .all(|field| same_option(a.get(row, field.id), b.get(row, field.id), same_slot))
        })
}

pub(crate) fn same_filters(a: &[RowFilter], b: &[RowFilter]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(f, g)| f.field == g.field && f.op == g.op && same_value(&f.value, &g.value))
}

/// Rows with the same cells, style and height, in the same order (R240).
pub(crate) fn same_rows(a: &[TableRow], b: &[TableRow]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.style == b.style
                && a.height == b.height
                && a.cells.len() == b.cells.len()
                && a.cells.iter().zip(&b.cells).all(|(s, t)| same_slot(s, t))
        })
}

pub(crate) fn same_grid(a: &Grid, b: &Grid) -> bool {
    a.len() == b.len()
        && a.cells_current()
            .zip(b.cells_current())
            .all(|((x, s), (y, t))| x == y && same_slot(&s, &t))
        && a.row_styles().eq(b.row_styles())
        && a.column_styles().eq(b.column_styles())
        && a.row_sizes().eq(b.row_sizes())
        && a.column_sizes().eq(b.column_sizes())
        && a.row_validations().eq(b.row_validations())
        && a.column_validations().eq(b.column_validations())
}

pub(crate) fn same_block(a: &Block, b: &Block) -> bool {
    same_object(a.object(), b.object())
}

pub(crate) fn same_named(a: &NamedItem, b: &NamedItem) -> bool {
    a.name == b.name && same_named_content(&a.content, &b.content)
}

pub(crate) fn same_named_content(a: &Named, b: &Named) -> bool {
    match (a, b) {
        (Named::Value(s), Named::Value(t)) => same_slot(s, t),
        (Named::Reference(r), Named::Reference(q)) => r == q,
        _ => false,
    }
}

pub(crate) fn same_comment(a: &Comment, b: &Comment) -> bool {
    a.anchor == b.anchor && same_object(a.object(), b.object())
}

pub(crate) fn same_sheet(a: &Sheet, b: &Sheet) -> bool {
    a.id == b.id && a.name == b.name && a.hidden == b.hidden && a.color == b.color && a.locked == b.locked
}
