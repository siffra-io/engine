//! A document written out as text, to compare two documents exactly
//! (step 8): every stored thing (blocks with their keys in order and
//! spelling, slots whole, named items, sheets, comments, looks, validation
//! objects, the namespace and the names held unresolved), and every
//! recalculated result, validation answer and spill.

use std::fmt::Write;

use crate::names::Owner;
use crate::same::same_input;
use crate::*;

pub(crate) fn fingerprint(doc: &mut Document) -> String {
    let mut out = String::new();
    for (id, block) in doc.blocks() {
        let _ = write!(out, "block {}: ", id.0);
        object(block.object(), &mut out);
        out.push('\n');
    }
    for (id, item) in &doc.names {
        let _ = write!(out, "name {} {:?}: ", id.0, item.name);
        match &item.content {
            Named::Value(s) => slot(s, &mut out),
            Named::Reference(reference) => {
                let _ = write!(out, "{reference:?}");
            }
        }
        out.push('\n');
    }
    for sheet in doc.sheets() {
        let _ = writeln!(
            out,
            "sheet {} {:?} hidden {} colour {:?} locked {}",
            sheet.id.0, sheet.name, sheet.hidden, sheet.color, sheet.locked
        );
    }
    for (id, style) in doc.named_styles() {
        let _ = writeln!(out, "named style {}: {style:?}", id.0);
    }
    if !doc.settings().is_empty() {
        out.push_str("settings: ");
        object(doc.settings(), &mut out);
        out.push('\n');
    }
    for (id, comment) in doc.comments() {
        let _ = write!(out, "comment {} {:?}: ", id.0, comment.anchor);
        object(comment.object(), &mut out);
        out.push('\n');
    }
    for id in 1..=doc.styles.seats() as u32 {
        if let Some(look) = doc.styles().look(StyleId(id)) {
            let _ = writeln!(out, "look {id}: {look:?}");
        }
    }
    for id in 1..=doc.validations.seats() as u32 {
        if let Some(rule) = doc.validations().get(ValidationId(id)) {
            let _ = write!(out, "validation {id}: ");
            object(rule, &mut out);
            out.push('\n');
        }
    }
    let _ = writeln!(out, "namespace {:?}", doc.namespace());
    let _ = writeln!(out, "unresolved {:?}", doc.unresolved);
    let mut formulas = doc.formula_slots();
    formulas.sort();
    for at in formulas {
        let _ = writeln!(out, "result {at:?}: {}", answer(doc.result(&at)));
    }
    let mut checks = doc.readers_inside(None).1;
    checks.sort();
    for at in checks {
        let _ = writeln!(out, "check {at:?}: {:?}", doc.check(&at));
    }
    // A Grid whose spills all went keeps an empty entry until the next
    // rebuild: bookkeeping, not a difference.
    let spills: Vec<_> = doc
        .calc
        .spills
        .iter()
        .filter(|(_, spills)| !spills.is_empty())
        .collect();
    let _ = writeln!(out, "spills {spills:?}");
    out
}

pub(crate) fn answer(result: Result<Computed, EngineError>) -> String {
    match result {
        Ok(computed) => format!("{:?} stale {}", computed.value, computed.stale),
        Err(error) => format!("{error:?}"),
    }
}

fn object(o: &Object, out: &mut String) {
    out.push('{');
    for (key, s) in o.entries() {
        let _ = write!(out, "{key}=");
        slot(s, out);
        out.push(',');
    }
    out.push('}');
}

fn slot(s: &Slot, out: &mut String) {
    let _ = write!(out, "[{:?} {:?} ", s.style, s.validation);
    match &s.input {
        Input::Formula(formula) => {
            let _ = write!(out, "formula {:?}", formula.tree());
        }
        Input::Value(v) => value(v, out),
        Input::Text(text) => {
            let _ = write!(out, "text {text:?}");
        }
    }
    out.push(']');
}

fn value(v: &Value, out: &mut String) {
    match v {
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {
            let _ = write!(out, "{v:?}");
        }
        Value::Object(o) => object(o, out),
        Value::List(list) => {
            out.push_str("list(");
            list.iter().for_each(|s| slot(s, out));
            out.push(')');
        }
        Value::Array(array) => {
            let _ = write!(out, "array {}x{} (", array.rows(), array.columns());
            for (at, s) in array.filled_cells() {
                let _ = write!(out, "{at:?}");
                slot(s, out);
            }
            let rows: Vec<_> = array.row_styles().collect();
            let columns: Vec<_> = array.column_styles().collect();
            let _ = write!(out, ") {rows:?} {columns:?}");
        }
        Value::Table(table) => {
            out.push_str("table(");
            for field in table.fields() {
                let _ = write!(
                    out,
                    "{} {:?} {:?} {:?} {:?};",
                    field.id.0,
                    field.name,
                    table.field_style(field.id),
                    table.field_width(field.id),
                    table.field_validation(field.id)
                );
            }
            // R239: every calculated cell has its field's formula, whatever
            // was done, undone or redone. Every fuzz takes this print.
            for (field, formula) in table.field_formulas() {
                let _ = write!(out, "formula {} ", field.0);
                match formula {
                    Input::Formula(formula) => {
                        let _ = write!(out, "{:?};", formula.tree());
                    }
                    other => panic!("a calculated field holds {other:?}"),
                }
                for row in 0..table.row_count() {
                    let cell = table.get(row, field).expect("the field is there");
                    assert!(
                        same_input(&cell.input, formula),
                        "row {row} of the calculated field {} holds {:?}, not {formula:?}",
                        field.0,
                        cell.input
                    );
                }
            }
            for filter in table.filters() {
                let _ = write!(out, "filter {} {:?} {:?};", filter.field.0, filter.op, filter.value);
            }
            for row in 0..table.row_count() {
                let _ = write!(out, "row {:?} {:?}:", table.row_style(row), table.row_height(row));
                for field in table.fields() {
                    if let Some(s) = table.get(row, field.id) {
                        slot(s, out);
                    }
                }
            }
            out.push(')');
        }
        Value::Grid(grid) => {
            out.push_str("grid(");
            // Formulas as they read now (`grid_lag.rs`).
            for (at, s) in grid.cells_current() {
                let _ = write!(out, "{at:?}");
                slot(&s, out);
            }
            let lines: [Vec<(u32, u32)>; 4] = [
                grid.row_styles().map(|(line, style)| (line, style.0)).collect(),
                grid.column_styles().map(|(line, style)| (line, style.0)).collect(),
                grid.row_sizes().collect(),
                grid.column_sizes().collect(),
            ];
            let _ = write!(out, ") {lines:?}");
        }
    }
}

/// Every block and named item holds its name in the namespace, and the
/// namespace holds nothing else.
pub(crate) fn namespace_fits(doc: &Document) -> bool {
    let blocks = doc
        .blocks()
        .filter_map(|(id, _)| doc.block_name(id).map(|name| (name.to_string(), Owner::Block(id))));
    let names = doc
        .names
        .iter()
        .map(|(&id, item)| (item.name.to_string(), Owner::Name(id)));
    let owners: Vec<(String, Owner)> = blocks.chain(names).collect();
    // The Debug text holds one `: ` for `taken` and one per name.
    owners
        .iter()
        .all(|(name, owner)| doc.namespace().owner(name) == Some(*owner))
        && format!("{:?}", doc.namespace()).matches(": ").count() == owners.len() + 1
}
