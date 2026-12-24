//! R199: a document built from a file's parts, every id as saved. Names are
//! claimed first (blocks' and named items'), so formulas bind as they
//! compile; then looks and validation objects, then everything else.
//! Each step goes through the checks an edit goes through, so a file can't
//! make a document an edit couldn't: anything refused is `damaged_file`.

use std::collections::{HashMap, HashSet};

use crate::address::{Address, Step};
use crate::document::{BlockId, DATA, Document, NAME};
use crate::error::EngineError;
use crate::file::cells::CellIn;
use crate::file::read::{NamedIn, Parts};
use crate::formula::Formula;
use crate::functions::Functions;
use crate::names::{NameId, Named};
use crate::object::same_key;
use crate::shared::Shared;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::styles::{LookParts, PartKind};
use crate::value::Value;

fn damaged<T>(result: Result<T, EngineError>) -> Result<T, EngineError> {
    result.map_err(|_| EngineError::DamagedFile)
}

fn fits(id: u64, next: u64) -> Result<(), EngineError> {
    if id < next {
        Ok(())
    } else {
        Err(EngineError::DamagedFile)
    }
}

pub(crate) fn build(
    mut parts: Parts,
    keys: crate::address::Keys,
    functions: &Functions,
) -> Result<Document, EngineError> {
    let mut doc = Document::new();
    doc.keys = keys;
    let [next_block, next_name, next_sheet, next_comment, next_style, next_rule] = parts.next;
    let narrow = |n: u64| u32::try_from(n).map_err(|_| EngineError::DamagedFile);
    let (next_name, next_sheet, next_comment) = (narrow(next_name)?, narrow(next_sheet)?, narrow(next_comment)?);
    if next_comment == 0 || next_style == 0 || next_rule == 0 {
        return Err(EngineError::DamagedFile);
    }
    // Sheets, in order, under their ids.
    for (id, name) in &parts.sheets {
        fits((*id).into(), next_sheet.into())?;
        doc.set_next_ids(next_block, next_name, *id, 0);
        damaged(doc.add_sheet(name))?;
    }
    // R218: each state once, for a sheet that is there, in tab order.
    let mut after = 0;
    for (id, hidden, color, locked) in &parts.sheet_states {
        let at = parts.sheets[after..].iter().position(|(sheet, _)| sheet == id);
        after += at.ok_or(EngineError::DamagedFile)? + 1;
        let sheet = crate::document::SheetId(*id);
        damaged(doc.set_sheet_hidden(sheet, *hidden))?;
        damaged(doc.set_sheet_color(sheet, color.as_deref()))?;
        damaged(doc.set_sheet_locked(sheet, *locked))?;
    }
    // Block names and named items' names first.
    let mut last = None;
    for (id, properties) in &parts.blocks {
        fits(*id, next_block)?;
        if last.is_some_and(|last| *id <= last) {
            return Err(EngineError::DamagedFile);
        }
        last = Some(*id);
        doc.set_next_ids(*id, next_name, next_sheet, 0);
        let block = doc.add_block();
        for (key, slot) in properties {
            let placeholder = if same_key(key, NAME) {
                Slot::new(slot.value().cloned().ok_or(EngineError::DamagedFile)?)
            } else {
                Slot::empty()
            };
            if damaged(doc.set_property(block, key, placeholder))?.is_some() {
                return Err(EngineError::DamagedFile);
            }
        }
    }
    for (id, name, _) in &parts.names {
        fits((*id).into(), next_name.into())?;
        doc.set_next_ids(next_block, *id, next_sheet, 0);
        damaged(doc.add_named_item(name, Slot::empty()))?;
    }
    doc.set_next_ids(next_block, next_name, next_sheet, next_comment - 1);
    // R227: the named styles first, so a look can be based on one; their
    // own looks are checked once the looks are in.
    if let Some((last, styles)) = parts.named_styles.take() {
        if last == 0 {
            return Err(EngineError::DamagedFile);
        }
        doc.next_named_style = last;
        for (id, name, look, removed) in styles {
            let style = crate::named_styles::NamedStyle {
                name: name.as_str().into(),
                look: StyleId(look),
                removed,
            };
            damaged(doc.put_named_style(crate::styles::NamedStyleId(id), style))?;
        }
    }
    // Looks and validation objects under their ids; ids left out stay taken.
    // Each takes its id as the file holds it, its formulas still text: a
    // formula that reads a block (a list's source `=Plan[Category]`) is
    // compiled below, once the blocks hold what it reads.
    let mut looks = std::mem::take(&mut parts.looks).into_iter().peekable();
    let mut looks_with_texts = Vec::new();
    for id in 1..next_style {
        let id = u32::try_from(id).map_err(|_| EngineError::DamagedFile)?;
        match looks.next_if(|(at, _)| *at == id) {
            Some((_, look)) => {
                if damaged(doc.add_saved_style(look.clone()))? != StyleId(id) {
                    return Err(EngineError::DamagedFile);
                }
                looks_with_texts.push((StyleId(id), look));
            }
            None => doc.styles.skip_seat(),
        }
    }
    let mut rules = std::mem::take(&mut parts.rules).into_iter().peekable();
    let mut rules_with_texts = Vec::new();
    for id in 1..next_rule {
        let id = u32::try_from(id).map_err(|_| EngineError::DamagedFile)?;
        match rules.next_if(|(at, _)| *at == id) {
            Some((_, object)) => {
                if damaged(doc.add_validation(object.clone()))? != ValidationId(id) {
                    return Err(EngineError::DamagedFile);
                }
                rules_with_texts.push((ValidationId(id), object));
            }
            None => doc.validations.skip_seat(),
        }
    }
    if looks.next().is_some() || rules.next().is_some() {
        return Err(EngineError::DamagedFile);
    }
    damaged(doc.check_named_styles())?;
    // Every property as it is but its formulas, so a formula that reads a
    // block finds the Grid, Table or value it reads (R199).
    for (id, properties) in &parts.blocks {
        for (key, slot) in properties {
            if !same_key(key, NAME) {
                damaged(doc.set_property(BlockId(*id), key, crate::formulas_as_text::texts_emptied(slot)))?;
            }
        }
    }
    // The named items the same way: a formula reads a Table a Name holds, or
    // points at, by its fields.
    for (id, _, content) in &parts.names {
        let content = match content {
            NamedIn::Value(slot) => Named::Value(crate::formulas_as_text::texts_emptied(slot)),
            NamedIn::Reference(reference) => Named::Reference(reference.clone()),
        };
        damaged(doc.change_named_item(NameId(*id), content))?;
    }
    // The looks' formulas, now that every block holds its Grid, Table or
    // value. A part two looks share is compiled once.
    let mut compiled = HashSet::new();
    for (id, look) in looks_with_texts {
        let Some(ids) = doc.styles.look(id).copied() else {
            return Err(EngineError::DamagedFile);
        };
        let at = [ids.font, ids.fill, ids.border, ids.alignment, ids.protection];
        let LookParts {
            font,
            fill,
            border,
            alignment,
            protection,
            ..
        } = look;
        for ((kind, part), object) in PartKind::ALL
            .into_iter()
            .zip(at)
            .zip([font, fill, border, alignment, protection])
        {
            let (Some(part), Some(mut object)) = (part, object) else {
                continue;
            };
            if !compiled.insert((kind as usize, part)) {
                continue;
            }
            damaged(doc.compile_object_texts(&mut object, None, true, functions))?;
            doc.styles.replace_part(kind, part, object);
        }
    }
    // The validation objects' formulas, now that every block holds its
    // Grid, Table or value.
    for (id, mut object) in rules_with_texts {
        damaged(doc.compile_object_texts(&mut object, None, true, functions))?;
        doc.validations.replace(id, object);
    }
    // Every property, with its record and compiled formulas.
    let mut cells: HashMap<u64, Vec<(u32, u32, CellIn)>> = std::mem::take(&mut parts.cells).into_iter().collect();
    for (id, properties) in std::mem::take(&mut parts.blocks) {
        let block = BlockId(id);
        for (key, mut slot) in properties {
            if let Some(Value::Grid(_)) = slot.value() {
                if !same_key(&key, DATA) {
                    return Err(EngineError::DamagedFile);
                }
                let grid = grid_cells(
                    &mut doc,
                    block,
                    &mut slot,
                    cells.remove(&id).unwrap_or_default(),
                    &parts.formulas,
                    functions,
                )?;
                slot.input = Input::Value(Value::Grid(crate::shared::Shared::new(grid)));
            } else {
                let at = Address::block(block).then(Step::Key(doc.keys.intern(&key)));
                damaged(compile_at(&mut doc, &mut slot, &at, functions))?;
            }
            let is_name = same_key(&key, NAME);
            if is_name && slot.style.is_none() && slot.validation.is_none() {
                continue;
            }
            damaged(doc.set_property(block, &key, slot))?;
            let at = Address::block(block).then(Step::Key(doc.keys.intern(&key)));
            doc.intern_opening_at(&at);
        }
    }
    if !cells.is_empty() {
        return Err(EngineError::DamagedFile);
    }
    for (id, _, content) in std::mem::take(&mut parts.names) {
        let content = match content {
            NamedIn::Value(mut slot) => {
                damaged(compile_at(&mut doc, &mut slot, &Address::name(NameId(id)), functions))?;
                Named::Value(slot)
            }
            NamedIn::Reference(reference) => Named::Reference(reference),
        };
        // A Name whose cell was deleted stays so, whatever is there now.
        let deleted = matches!(&content, Named::Reference(reference) if reference.deleted);
        damaged(doc.change_named_item(NameId(id), content))?;
        if deleted
            && let Some(Named::Reference(reference)) = doc.names.get_mut(&NameId(id)).map(|item| &mut item.content)
        {
            reference.deleted = true;
        }
    }
    for (id, anchor, mut object) in std::mem::take(&mut parts.comments) {
        fits(id.0.into(), next_comment.into())?;
        damaged(doc.compile_object_texts(&mut object, None, false, functions))?;
        damaged(doc.put_comment(id, anchor, object))?;
    }
    if let Some(settings) = parts.settings.take() {
        // An empty one is never written (R224).
        if settings.is_empty() {
            return Err(EngineError::DamagedFile);
        }
        damaged(doc.put_settings(settings))?;
    }
    Ok(doc)
}

/// A block's Grid with its cells: each `FMLA` entry compiled once for the
/// block, as if typed in its cell there, and shared by every cell using it
/// (R56, R196).
fn grid_cells(
    doc: &mut Document,
    block: BlockId,
    slot: &mut Slot,
    cells: Vec<(u32, u32, CellIn)>,
    formulas: &[(String, u32, u32)],
    functions: &Functions,
) -> Result<crate::grid::Grid, EngineError> {
    let Some(Value::Grid(grid)) = slot.value() else {
        return Err(EngineError::DamagedFile);
    };
    let mut grid = (**grid).clone();
    let data = doc.keys.intern(DATA);
    let base = Address::block(block).then(Step::Key(data));
    let mut compiled: HashMap<u32, Formula> = HashMap::new();
    for (row, column, cell) in cells {
        let cell = match cell {
            CellIn::Slot(mut slot) => {
                damaged(compile_at(
                    doc,
                    &mut slot,
                    &base.clone().then(Step::Cell(row, column)),
                    functions,
                ))?;
                slot
            }
            CellIn::Formula(index, style, validation) => {
                let formula = match compiled.get(&index) {
                    Some(formula) => formula.clone(),
                    None => {
                        let (text, at_row, at_column) = formulas.get(index as usize).ok_or(EngineError::DamagedFile)?;
                        let at = base.clone().then(Step::Cell(*at_row, *at_column));
                        let formula = damaged(doc.compile_saved(text, &at, functions))?;
                        compiled.insert(index, formula.clone());
                        formula
                    }
                };
                Slot {
                    input: Input::Formula(formula),
                    style,
                    validation,
                }
            }
        };
        if damaged(grid.set(row, column, cell))?.is_some() {
            return Err(EngineError::DamagedFile);
        }
    }
    Ok(grid)
}

/// Compiles every formula text inside a slot where it sits, as `apply`
/// compiles one set there: a Table cell's `[@Field]` finds its row (R153).
pub(crate) fn compile_at(
    doc: &mut Document,
    slot: &mut Slot,
    at: &Address,
    functions: &Functions,
) -> Result<(), EngineError> {
    if !crate::formulas_as_text::has_texts(slot) {
        return Ok(());
    }
    match &mut slot.input {
        Input::Text(text) => {
            let formula = doc.compile_saved(text, at, functions)?;
            slot.input = Input::Formula(formula);
        }
        Input::Value(value) => match value {
            Value::Object(object) => {
                let object = Shared::make_mut(object);
                let keys: Vec<String> = object.keys().map(str::to_string).collect();
                for key in keys {
                    let Some(mut inner) = object.get(&key).cloned() else {
                        continue;
                    };
                    let step = Step::Key(doc.keys.intern(&key));
                    compile_at(doc, &mut inner, &at.clone().then(step), functions)?;
                    object.insert(&key, inner)?;
                }
            }
            Value::List(list) => {
                let list = Shared::make_mut(list);
                for index in 0..list.len() {
                    let Some(mut inner) = list.get(index).cloned() else {
                        continue;
                    };
                    compile_at(doc, &mut inner, &at.clone().then(Step::Item(index as u32)), functions)?;
                    list.set(index, inner)?;
                }
            }
            Value::Array(array) => {
                let array = Shared::make_mut(array);
                let cells: Vec<_> = array.filled_cells().map(|(at, slot)| (at, slot.clone())).collect();
                for ((row, column), mut inner) in cells {
                    let step = Step::Element(row as u32, column as u32);
                    compile_at(doc, &mut inner, &at.clone().then(step), functions)?;
                    array.set(row, column, inner)?;
                }
            }
            Value::Table(table) => {
                let table = Shared::make_mut(table);
                // R239: a calculated field's text once, for all its cells.
                let formulas: Vec<_> = table
                    .field_formulas()
                    .map(|(field, input)| (field, input.clone()))
                    .collect();
                for (field, input) in formulas {
                    let mut inner = Slot { input, ..Slot::empty() };
                    let first = at.clone().then(Step::Field(field, 0));
                    compile_at(doc, &mut inner, &first, functions)?;
                    table.set_field_formula(field, Some(inner.input))?;
                }
                let plain = |field: &crate::table::FieldId| table.field_formula(*field).is_none();
                let fields: Vec<_> = table.fields().iter().map(|field| field.id).filter(plain).collect();
                for row in 0..table.row_count() {
                    for &field in &fields {
                        let Some(mut inner) = table.get(row, field).cloned() else {
                            continue;
                        };
                        let step = Step::Field(field, row as u32);
                        compile_at(doc, &mut inner, &at.clone().then(step), functions)?;
                        table.set(row, field, inner)?;
                    }
                }
            }
            _ => {}
        },
        Input::Formula(_) => {}
    }
    Ok(())
}
