//! R112: answering outline, cell info, resolve, evaluate and find. Each
//! reads the document as it is; nothing here changes it but the key ids
//! and compiled trees reading text needs (R40, R56).

use crate::address::{Address, Root, Step};
use crate::document::{DATA, Document, LAYOUT};
use crate::error::EngineError;
use crate::eval::Evaluator;
use crate::formula::{Formula, Node, Target};
use crate::functions::Functions;
use crate::names::Named;
use crate::read::Context;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::styles::PartKind;
use crate::transaction::{Operation, Transaction};
use crate::value::Value;
use crate::wire::answer::{CellInfo, ErrorDetail, Evaluation, Resolved, Spanned};
use crate::wire::codes::{flag, resolve};
use crate::wire::outline::{Outline, OutlineBlock, OutlineName, OutlineSheet, OutlineStyle, data};

/// Text measured in UTF-16 units, as the page's strings count.
pub(super) fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// A value's size as rows and columns: what a reference to it covers.
pub(super) fn size_of(value: &Value) -> (u32, u32) {
    match value {
        Value::List(list) => (list.len() as u32, 1),
        Value::Array(array) => (array.rows() as u32, array.columns() as u32),
        Value::Table(table) => (table.row_count() as u32, table.fields().len() as u32),
        Value::Grid(grid) => grid.cells().fold((0, 0), |(rows, columns), ((row, column), _)| {
            (rows.max(row + 1), columns.max(column + 1))
        }),
        _ => (1, 1),
    }
}

pub(super) const fn lines(span: (u32, u32)) -> u32 {
    span.1.saturating_sub(span.0).saturating_add(1)
}

pub(super) const MISSING: Resolved = Resolved {
    status: resolve::MISSING,
    points_at: resolve::NOTHING,
    shape: None,
    pieces: Vec::new(),
    rows: 0,
    columns: 0,
};

impl Document {
    /// Compiles text for a question: the names it holds unresolved aren't
    /// noted and its new keys get no ids, since a question changes nothing
    /// (R112).
    pub(crate) fn compile_aside(
        &mut self,
        text: &str,
        at: &Address,
        functions: &Functions,
    ) -> Result<Formula, EngineError> {
        let noted = self.unresolved.clone();
        let keys = self.keys.clone();
        let compiled = self.compile(text, at, functions);
        // A key the text names that the document doesn't have reaches
        // nothing; the key table stays as it was (gate 7).
        self.unresolved = noted;
        self.keys = keys;
        compiled
    }

    /// The outline (R112): every block, named item, sheet, style,
    /// validation and comment. Formulas inside values go as their text.
    pub(crate) fn outline(&self, functions: &Functions) -> Result<Outline, EngineError> {
        let mut outline = Outline::default();
        let layout_key = self.keys.id(LAYOUT);
        for (id, block) in self.blocks() {
            let layout = match layout_key {
                Some(key) => self
                    .result(&Address::block(id).then(Step::Key(key)))
                    .map_or(Value::Empty, |computed| computed.value),
                None => Value::Empty,
            };
            let layout = self.printed(layout, Some(Root::Block(id)), functions)?;
            let (filters, hidden) = match (block.get(DATA).and_then(Slot::value), self.keys.id(DATA)) {
                (Some(Value::Table(table)), Some(key)) => (
                    table.filters().to_vec(),
                    self.hidden_rows(&Address::block(id).then(Step::Key(key)), table),
                ),
                _ => (Vec::new(), Vec::new()),
            };
            // R220: the sizes set on a Grid's lines, or a Table's rows and fields.
            let (row_sizes, column_sizes) = match block.get(DATA).and_then(Slot::value) {
                Some(Value::Grid(grid)) => (grid.row_sizes().collect(), grid.column_sizes().collect()),
                Some(Value::Table(table)) => (
                    (0..table.row_count())
                        .filter_map(|row| Some((row as u32, table.row_height(row)?)))
                        .collect(),
                    (0u32..)
                        .zip(table.fields())
                        .filter_map(|(column, field)| Some((column, table.field_width(field.id)?)))
                        .collect(),
                ),
                _ => (Vec::new(), Vec::new()),
            };
            // R229: the look each line holds itself, never a cell's.
            let (row_styles, column_styles) = match block.get(DATA).and_then(Slot::value) {
                Some(Value::Grid(grid)) => (
                    grid.row_styles().map(|(line, style)| (line, style.0)).collect(),
                    grid.column_styles().map(|(line, style)| (line, style.0)).collect(),
                ),
                Some(Value::Array(array)) => (
                    array.row_styles().map(|(line, style)| (line as u32, style.0)).collect(),
                    array
                        .column_styles()
                        .map(|(line, style)| (line as u32, style.0))
                        .collect(),
                ),
                Some(Value::Table(table)) => (
                    (0..table.row_count())
                        .filter_map(|row| Some((row as u32, table.row_style(row)?.0)))
                        .collect(),
                    (0u32..)
                        .zip(table.fields())
                        .filter_map(|(column, field)| Some((column, table.field_style(field.id)?.0)))
                        .collect(),
                ),
                _ => (Vec::new(), Vec::new()),
            };
            let (kind, (rows, columns), fields) = match block.get(DATA).and_then(Slot::value) {
                None => (data::NONE, (0, 0), Vec::new()),
                Some(value @ Value::Grid(_)) => (data::GRID, size_of(value), Vec::new()),
                Some(value @ Value::Table(table)) => (
                    data::TABLE,
                    size_of(value),
                    table.fields().iter().map(|f| (f.id, f.name.to_string())).collect(),
                ),
                Some(value @ Value::List(_)) => (data::LIST, size_of(value), Vec::new()),
                Some(value @ Value::Array(_)) => (data::ARRAY, size_of(value), Vec::new()),
                Some(value) => (data::OTHER, size_of(value), Vec::new()),
            };
            // R239: each calculated field's formula, as its cells read it.
            let mut field_formulas = Vec::new();
            if let (Some(Value::Table(table)), Some(key)) = (block.get(DATA).and_then(Slot::value), self.keys.id(DATA))
            {
                let at = Address::block(id).then(Step::Key(key));
                for (field, input) in table.field_formulas() {
                    if let Input::Formula(formula) = input {
                        let first = at.clone().then(Step::Field(field, 0));
                        field_formulas.push((field, self.formula_text(formula, &first, functions)?));
                    }
                }
            }
            outline.blocks.push(OutlineBlock {
                id,
                name: self.block_name(id).map(str::to_string),
                layout,
                data: kind,
                rows,
                columns,
                fields,
                properties: block
                    .object()
                    .entries()
                    .map(|(key, _)| key)
                    .filter(|key| !key.starts_with('_') && !crate::case::same(key, DATA))
                    .map(str::to_string)
                    .collect(),
                filters,
                hidden,
                row_sizes,
                column_sizes,
                locked: self.block_locked(id),
                row_styles,
                column_styles,
                field_formulas,
            });
        }
        for (&id, item) in &self.names {
            outline.names.push(OutlineName {
                id,
                name: item.name.to_string(),
                reference: match &item.content {
                    Named::Reference(reference) => Some(Ok(reference.clone())),
                    Named::Value(_) => None,
                },
            });
        }
        outline.sheets = self
            .sheets()
            .iter()
            .map(|s| OutlineSheet {
                id: s.id,
                name: s.name.to_string(),
                hidden: s.hidden,
                color: s.color.as_ref().map(|color| color.to_string()),
                locked: s.locked,
            })
            .collect();
        // Every id ever given: a reopened file leaves gaps (R195) and so does an undo, so the ids
        // don't run 1 to the count.
        for id in 1..=self.styles.seats() as u32 {
            let Some(look) = self.styles.look(StyleId(id)) else {
                continue;
            };
            let part = |kind, id: Option<crate::styles::PartId>| {
                id.and_then(|id| self.styles.part(kind, id))
                    .map(|object| self.printed_object(object, None, functions))
                    .transpose()
            };
            outline.styles.push(OutlineStyle {
                id: StyleId(id),
                parts: [
                    part(PartKind::Font, look.font)?,
                    part(PartKind::Fill, look.fill)?,
                    part(PartKind::Border, look.border)?,
                    part(PartKind::Alignment, look.alignment)?,
                    part(PartKind::Protection, look.protection)?,
                ],
                number_format: look
                    .number_format
                    .and_then(|id| self.styles.format(id))
                    .map(str::to_string),
                based_on: look.based_on,
            });
        }
        for id in 1..=self.validations.seats() as u32 {
            if let Some(object) = self.validations.get(ValidationId(id)) {
                outline
                    .validations
                    .push((ValidationId(id), self.printed_object(object, None, functions)?));
            }
        }
        for (id, comment) in self.comments() {
            outline.comments.push((
                id,
                Ok(comment.anchor.clone()),
                self.printed_object(comment.object(), None, functions)?,
            ));
        }
        outline.settings = self.settings().clone();
        for (id, style) in self.named_styles() {
            outline.named_styles.push(crate::wire::outline::OutlineNamedStyle {
                id,
                name: style.name.to_string(),
                look: style.look,
                removed: style.removed,
            });
        }
        Ok(outline)
    }

    /// Cell info (R112): the slot's formula text with each reference's span
    /// and where it points now, the error detail, and the spill.
    pub(crate) fn cell_info(&self, at: &Address, functions: &Functions) -> Result<CellInfo, EngineError> {
        crate::new_ids::outside(at)?;
        self.reach(at)?;
        let mut info = CellInfo::default();
        let formula = self.formula_at(at);
        if let Some(formula) = &formula {
            let (text, spans) = self.formula_spans(formula, at, functions)?;
            for (start, end, reference) in spans {
                let resolved = self.resolve_ref(&reference, Context::of(at));
                info.references.push(Spanned {
                    start: units(&text[..start]),
                    end: units(&text[..end]),
                    status: resolved.status,
                    shape: resolved.shape,
                    pieces: resolved.pieces,
                });
            }
            info.formula = Some(text);
        }
        if let Ok(computed) = self.result(at)
            && let Value::Error(error) = &computed.value
        {
            let mut names = Vec::new();
            if let Some(formula) = &formula {
                unbound(formula.tree(), &mut names);
            }
            let (trace, cut) = self.trace(at, error);
            info.error = Some(ErrorDetail {
                kind: error.kind,
                origin: error.origin.clone(),
                addresses: error.addresses.to_vec(),
                names,
                reason: error.reason.as_deref().cloned(),
                trace,
                cut,
            });
        }
        if let Some((&Step::Cell(row, column), grid)) = at.path.split_last() {
            let grid = Address {
                root: at.root,
                path: grid.to_vec(),
            };
            if let Some(spill) = self.calc.spills.get(&grid).and_then(|s| s.get(&(row, column))) {
                info.spill = Some((spill.area, spill.placed));
            }
        }
        (info.flags, info.validation) = self.slot_flags(at);
        Ok(info)
    }

    /// Evaluate (R112): formula text for the slot it sits in, without
    /// saving anything. Stale when any result waits to be recalculated.
    /// R160: with overrides, each slot holds its trial value for the time
    /// of the question; the answer adds each one's flags and validation,
    /// and the document is put back exactly as it was, with no record.
    pub(crate) fn evaluate_text(
        &mut self,
        text: &str,
        at: &Address,
        overrides: &[(Address, Value)],
        functions: &Functions,
    ) -> Result<Evaluation, EngineError> {
        crate::new_ids::outside(at)?;
        if overrides.is_empty() {
            let (flags, value) = self.evaluate_here(text, at, functions)?;
            return Ok(Evaluation {
                flags,
                value,
                overrides: Vec::new(),
            });
        }
        for (slot, _) in overrides {
            crate::new_ids::outside(slot)?;
        }
        let trial = Transaction::new(
            overrides
                .iter()
                .map(|(at, value)| Operation::SetValue {
                    at: at.clone(),
                    value: value.clone(),
                })
                .collect(),
        );
        // A trial is a question, not a new environmental event. In particular,
        // it must not consume inputs queued for a later actual calculation.
        let pending = self.calc.next_context.take();
        let answer = (|| {
            let applied = self.apply(trial, functions)?;
            let answer = self
                .evaluate_here(text, at, functions)
                .map(|(flags, value)| Evaluation {
                    flags,
                    value,
                    overrides: overrides.iter().map(|(slot, _)| self.slot_flags(slot)).collect(),
                });
            self.undo(&applied.record, functions)?;
            answer
        })();
        self.calc.next_context = pending;
        answer
    }

    fn evaluate_here(&mut self, text: &str, at: &Address, functions: &Functions) -> Result<(u8, Value), EngineError> {
        let formula = self.compile_aside(text, at, functions)?;
        let evaluator = Evaluator {
            doc: self,
            functions,
            ctx: Context::of(at),
            wants: None,
            env: None,
            calls: 0,
            spare: None,
            regex: None,
            reads: None,
            reference_mode: None,
        };
        let value = evaluator.formula(formula.tree()).value?;
        let value = self.printed(value, Some(at.root), functions)?;
        let stale = !self.calc.built || self.calc.marks.count() > 0;
        Ok((if stale { flag::STALE } else { 0 }, value))
    }
}

impl Document {
    /// R158: the flags and validation id of any slot, as a window's lanes
    /// give them for a cell (R112, R146).
    pub(crate) fn slot_flags(&self, at: &Address) -> (u8, Option<ValidationId>) {
        let slot = match self.reach(at) {
            Ok(crate::reach::Reached::Slot(slot)) => Some(slot),
            _ => None,
        };
        let validation = slot
            .and_then(|slot| slot.validation)
            .or_else(|| self.line_validation_at(at));
        let mut bits = 0;
        if self.result(at).is_ok_and(|computed| computed.stale) {
            bits |= flag::STALE;
        }
        if matches!(self.check(at), Ok(Some(checked)) if checked.passes == Some(false)) {
            bits |= flag::FAILS_VALIDATION;
        }
        if let Some((&Step::Cell(row, column), grid)) = at.path.split_last() {
            let grid = Address {
                root: at.root,
                path: grid.to_vec(),
            };
            if self
                .calc
                .spill_over(&grid, row, column)
                .is_some_and(|(anchor, _)| anchor != (row, column))
            {
                bits |= flag::UNDER_SPILL;
            }
        }
        if self.comments.values().any(|comment| &comment.anchor.target == at) {
            bits |= flag::HAS_COMMENT;
        }
        if slot.is_some_and(|slot| slot.compiled().is_some()) {
            bits |= flag::FORMULA;
        }
        (bits, validation)
    }
}

/// The unbound names a formula holds, in order, once each.
fn unbound(node: &Node, names: &mut Vec<String>) {
    match node {
        Node::Reference(reference) => {
            if let Target::Unresolved(name) = &reference.target
                && !names.iter().any(|n| n == &**name)
            {
                names.push(name.to_string());
            }
        }
        Node::Array(rows) => rows.iter().flatten().for_each(|n| unbound(n, names)),
        Node::List(items) => items.iter().for_each(|n| unbound(n, names)),
        Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => unbound(inner, names),
        Node::Chain(first, rest) => {
            unbound(first, names);
            rest.iter().for_each(|(_, n)| unbound(n, names));
        }
        Node::Call(_, arguments) | Node::UnknownCall(_, arguments) => arguments.iter().for_each(|n| unbound(n, names)),
        Node::Let(bindings, result) => {
            bindings.iter().for_each(|(_, n)| unbound(n, names));
            unbound(result, names);
        }
        Node::Lambda(lambda) => unbound(&lambda.body, names),
        Node::Invoke(callee, arguments) => {
            unbound(callee, names);
            arguments.iter().for_each(|n| unbound(n, names));
        }
        _ => {}
    }
}
