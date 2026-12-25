//! R55–R57: formulas in a document. Compiling text into a shared tree, the
//! text rebuilt from it, finding every formula slot, and binding unresolved
//! names when a name appears. Moving formula references on Grid inserts
//! and deletes lives in `shift.rs`, with every other stored reference.

pub(crate) mod calendar;
pub(crate) mod conditions;
pub(crate) mod day_count;
pub(crate) mod eval;
pub(crate) mod eval_local;
pub(crate) mod eval_machine;
pub(crate) mod eval_numbers;
pub(crate) mod eval_pause;
pub(crate) mod eval_reference;
pub(crate) mod format_host;
pub(crate) mod formula;
pub(crate) mod formula_functions;
pub(crate) mod formula_printer;
pub(crate) mod formulas_as_text;
pub(crate) mod functions;
pub(crate) mod inspect;
pub(crate) mod ops;
pub(crate) mod parse;
pub(crate) mod parse_local;
pub(crate) mod shapes;
pub(crate) mod text;
pub(crate) mod typing;

use std::collections::HashMap;

use crate::address::{Address, Keys, Root, Step};
use crate::case::fold;
use crate::document::{DATA, Document};
use crate::error::EngineError;
use crate::formula::{Formula, FormulaRef, Node, RefStep, Target};
use crate::formula_printer::Printer;
use crate::functions::Functions;
use crate::limits::MAX_FORMULA_CHARS;
use crate::names::{Named, Owner};
use crate::object::Object;
use crate::parse::Compiler;
use crate::shared::{Shared, WeakShared};
use crate::slot::{Input, Slot};
use crate::table::Table;
use crate::value::Value;

/// Every compiled tree in a document, kept once by content (R56). It holds
/// weak pointers, so a tree no slot uses any more is freed.
#[derive(Clone, Debug, Default)]
pub struct Trees {
    map: HashMap<Vec<u8>, WeakShared<Node>>,
}

impl Trees {
    /// The stored tree with this content, or this one, stored now.
    fn intern(&mut self, node: Node) -> Formula {
        let mut key = Vec::new();
        node.key(&mut key);
        if let Some(tree) = self.map.get(&key).and_then(WeakShared::upgrade) {
            return Formula::new(tree);
        }
        // Drop the entries of freed trees now and then, so the map doesn't grow
        // without end.
        if self.map.len() >= 1024 && self.map.len().is_power_of_two() {
            self.map.retain(|_, tree| tree.strong_count() > 0);
        }
        let tree = Shared::new(node);
        self.map.insert(key, Shared::downgrade(&tree));
        Formula::new(tree)
    }

    /// How many stored trees are in use.
    pub fn len(&self) -> usize {
        self.map.values().filter(|tree| tree.strong_count() > 0).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Where a formula's relative grid parts are measured from: its Grid cell, or
/// A1 for every other slot (R55).
pub(crate) fn origin(at: &Address) -> (u32, u32) {
    match at.path.last() {
        Some(Step::Cell(row, column)) => (*row, *column),
        _ => (0, 0),
    }
}

impl Document {
    /// R55: compiles formula text for the slot at `at`, with the functions in
    /// `functions`. Text must start with `=` and be at most 8,192 characters
    /// (R90: `out_of_range`). Text that doesn't parse answers
    /// `invalid_formula`. The tree is kept once per document (R56), so
    /// the same formula, relative to its slot, always gives the same tree.
    ///
    /// Compiling doesn't place the formula: put it in a slot with
    /// `Slot::from(formula)`.
    pub(crate) fn compile(&mut self, text: &str, at: &Address, functions: &Functions) -> Result<Formula, EngineError> {
        self.compile_text(text, at, functions, false)
    }

    /// `compile` for a text a file holds: a formula an older engine took,
    /// and this one refuses, still opens (R199). A `[@Field]` in a property
    /// reads `#REF!`, as it did. So does one whose steps no longer fit what
    /// they read, and one a rename made longer than can be typed.
    pub(crate) fn compile_saved(
        &mut self,
        text: &str,
        at: &Address,
        functions: &Functions,
    ) -> Result<Formula, EngineError> {
        self.compile_text(text, at, functions, true)
    }

    fn compile_text(
        &mut self,
        text: &str,
        at: &Address,
        functions: &Functions,
        saved: bool,
    ) -> Result<Formula, EngineError> {
        if !saved && text.chars().count() > MAX_FORMULA_CHARS {
            return Err(EngineError::OutOfRange);
        }
        let own = match at.root {
            Root::Block(id) => Some(id),
            Root::Name(_) => None,
        };
        let outside_table =
            !saved && matches!(at.path.first(), Some(Step::Key(key)) if self.keys.id(DATA) != Some(*key));
        let node = Compiler {
            doc: self,
            functions,
            text,
            at: 0,
            origin: origin(at),
            own,
            any_block: false,
            outside_table,
            saved,
            as_written: false,
            depth: 0,
            locals: Vec::new(),
        }
        .formula()?;
        Ok(self.trees.intern(node))
    }

    /// Compiles a validation object's or a look's formula: it is checked against a cell, so its text is written as
    /// if that cell were A1, and a bare `B3` means the checked cell's own
    /// block, whichever it is.
    /// `saved` when a file holds it, as `compile_saved` says.
    pub(crate) fn compile_for_check(
        &mut self,
        text: &str,
        functions: &Functions,
        saved: bool,
    ) -> Result<Formula, EngineError> {
        if !saved && text.chars().count() > MAX_FORMULA_CHARS {
            return Err(EngineError::OutOfRange);
        }
        let node = Compiler {
            doc: self,
            functions,
            text,
            at: 0,
            origin: (0, 0),
            own: None,
            any_block: true,
            outside_table: false,
            saved,
            as_written: false,
            depth: 0,
            locals: Vec::new(),
        }
        .formula()?;
        Ok(self.trees.intern(node))
    }

    /// R41, R55: a formula's text, rebuilt for the slot at `at`. Names take
    /// their current spelling, so a rename shows here.
    pub fn formula_text(&self, formula: &Formula, at: &Address, functions: &Functions) -> Result<String, EngineError> {
        crate::new_ids::outside(at)?;
        let formula = self.current(at, formula);
        let mut text = String::from("=");
        self.printer(at, functions).node(formula.tree(), &mut text)?;
        Ok(text)
    }

    pub(crate) fn printer<'a>(&'a self, at: &Address, functions: &'a Functions) -> Printer<'a> {
        Printer {
            doc: self,
            functions,
            origin: origin(at),
            own: Some(at.root),
            spans: None,
            unnamed_broken: false,
        }
    }

    /// A formula's text with each reference's byte span in it, for cell info
    /// (R112).
    pub(crate) fn formula_spans(
        &self,
        formula: &Formula,
        at: &Address,
        functions: &Functions,
    ) -> Result<(String, Vec<crate::formula_printer::RefSpan>), EngineError> {
        crate::new_ids::outside(at)?;
        let spans = std::cell::RefCell::new(Vec::new());
        let printer = Printer {
            spans: Some(&spans),
            ..self.printer(at, functions)
        };
        let formula = self.current(at, formula);
        let mut text = String::from("=");
        printer.node(formula.tree(), &mut text)?;
        Ok((text, spans.into_inner()))
    }

    /// The compiled trees in use (R56).
    pub fn trees(&self) -> &Trees {
        &self.trees
    }

    pub(crate) fn intern(&mut self, node: Node) -> Formula {
        self.trees.intern(node)
    }

    /// The address of every slot holding a formula: block properties, all the
    /// way down, and named items. Gives each key on the way its id (R40).
    pub(crate) fn formula_slots(&mut self) -> Vec<Address> {
        let mut keys = self.keys.clone();
        let mut found = Vec::new();
        for (&id, block) in &self.blocks {
            for (key, slot) in block.object().entries() {
                let address = Address::block(id).then(Step::Key(keys.intern(key)));
                visit(slot, address, &mut keys, &mut found);
            }
        }
        for (&id, item) in &self.names {
            if let Named::Value(slot) = &item.content {
                visit(slot, Address::name(id), &mut keys, &mut found);
            }
        }
        self.keys = keys;
        found
    }

    /// The formula in the slot at `at`, if it holds one.
    pub(crate) fn formula_at(&self, at: &Address) -> Option<Formula> {
        match self.reach(at) {
            Ok(crate::reach::Reached::Slot(Slot {
                input: Input::Formula(formula),
                ..
            })) => Some(self.current(at, formula)),
            _ => None,
        }
    }

    /// The formula to rewrite at `at`: the one in the slot, or a calculated
    /// field's when `at` is one `rowless_fields` gave (R239).
    pub(crate) fn formula_to_rewrite(&self, at: &Address) -> Option<Formula> {
        self.formula_at(at).or_else(|| match self.field_formula_over(at)? {
            Input::Formula(formula) => Some(formula.clone()),
            _ => None,
        })
    }

    /// Puts a formula into the slot at `at`, which holds one already. For a
    /// calculated cell it rewrites the field (R239).
    pub(crate) fn replace_formula(&mut self, at: &Address, formula: Formula) -> Result<(), EngineError> {
        if self.field_formula_over(at).is_some() {
            return self.replace_field_formula(at, formula);
        }
        // A follow-on change: it goes into the change record (R101).
        self.tracked(at, |doc| doc.put_formula(at, formula))
    }

    fn put_formula(&mut self, at: &Address, formula: Formula) -> Result<(), EngineError> {
        self.update_at(at, |slot| slot.input = Input::Formula(formula))?;
        self.edited(at);
        Ok(())
    }

    /// Changes the Table at `at` where it is, and tells the calculation
    /// nothing.
    pub(crate) fn change_table_in_place<R>(
        &mut self,
        at: &Address,
        change: impl FnOnce(&mut Table) -> Result<R, EngineError>,
    ) -> Result<R, EngineError> {
        let mut done = Err(EngineError::InvalidReference);
        self.update_at(at, |slot| {
            if let Input::Value(Value::Table(table)) = &mut slot.input {
                done = change(Shared::make_mut(table));
            }
        })?;
        done
    }

    /// Changes the slot at `at`, which is there.
    fn update_at(&mut self, at: &Address, change: impl FnOnce(&mut Slot)) -> Result<(), EngineError> {
        let keys = self.keys.clone();
        match at.root {
            Root::Block(id) => {
                let (Some(Step::Key(first)), rest) = (at.path.first(), at.path.get(1..).unwrap_or_default()) else {
                    return Err(EngineError::InvalidReference);
                };
                let key = keys.key(*first).ok_or(EngineError::InvalidReference)?.to_string();
                self.block_object_mut(id)?
                    .update(&key, |slot| update_slot(slot, rest, &keys, change))
                    .ok_or(EngineError::MissingProperty)?
            }
            Root::Name(id) => match self.names.get_mut(&id).map(|item| &mut item.content) {
                Some(Named::Value(slot)) => update_slot(slot, &at.path, &keys, change),
                _ => Err(EngineError::MissingBlock),
            },
        }
    }

    /// A name was just taken. Every unresolved reference to it binds to
    /// its owner's id, and its steps are read again against the value now
    /// there. A step that doesn't fit stays as it was written and gives
    /// `#REF!` at evaluation; binding never refuses.
    pub(crate) fn bind_name(&mut self, name: &str) {
        let folded = fold(name);
        if !self.forget_unresolved(&folded) {
            return;
        }
        let Some(owner) = self.namespace.owner(name) else {
            return;
        };
        // R80: the graph files the formulas waiting for a name under it.
        let rowless = self.rowless_fields();
        let mut waiting: Vec<Address> = if self.calc.built {
            let waiting = self.calc.graph.waiting_for(&folded);
            waiting
                .into_iter()
                .filter_map(|id| match self.calc.graph.who(id) {
                    Some(crate::graph::Dependent::Formula(at)) => Some(at.clone()),
                    _ => None,
                })
                .collect()
        } else {
            self.formula_slots()
        };
        waiting.extend(rowless);
        for at in waiting {
            let Some(formula) = self.formula_to_rewrite(&at) else {
                continue;
            };
            let mut bind = |reference: &FormulaRef| -> Result<Option<FormulaRef>, EngineError> {
                match &reference.target {
                    Target::Unresolved(text) if fold(text) == folded => Ok(Some(self.bind(reference, owner, &at))),
                    _ => Ok(None),
                }
            };
            if let Ok(Some(node)) = formula.tree().map_references(&mut bind) {
                let formula = self.intern(node);
                let _ = self.replace_formula(&at, formula);
            }
        }
        self.bind_checks(&folded, owner);
    }

    /// R80: validation formulas waiting for a name bind the same way, read
    /// from a slot the validation is on, and those slots check again (gate 6).
    fn bind_checks(&mut self, folded: &str, owner: Owner) {
        let checks: Vec<Address> = if self.calc.built {
            self.calc
                .graph
                .waiting_for(folded)
                .into_iter()
                .filter_map(|id| match self.calc.graph.who(id) {
                    Some(crate::graph::Dependent::Check(at)) => Some(at.clone()),
                    _ => None,
                })
                .collect()
        } else {
            self.readers_inside(None).1
        };
        let mut done = std::collections::BTreeSet::new();
        for at in &checks {
            let Some(id) = self.validation_at(at) else { continue };
            if !done.insert(id.0) {
                continue;
            }
            let Some(object) = self.validations.get(id).cloned() else {
                continue;
            };
            if let Some(bound) = self.bind_object(&object, folded, owner, at) {
                self.journal_push(crate::record::Entry::Validation {
                    id,
                    before: Some(object),
                    after: Some(bound.clone()),
                });
                self.validations.replace(id, bound);
            }
        }
        if self.calc.built {
            for at in checks {
                self.refile_check(at);
            }
        }
    }

    /// The Object with its formulas' references to the name bound, or `None`
    /// when none of them waits for it.
    fn bind_object(&mut self, object: &Object, folded: &str, owner: Owner, at: &Address) -> Option<Object> {
        let mut changed = object.clone();
        let mut any = false;
        let entries: Vec<(String, Slot)> = object
            .entries()
            .map(|(key, slot)| (key.to_string(), slot.clone()))
            .collect();
        for (key, slot) in entries {
            if let Some(slot) = self.bind_slot(&slot, folded, owner, at) {
                let _ = changed.set(&key, slot);
                any = true;
            }
        }
        any.then_some(changed)
    }

    fn bind_slot(&mut self, slot: &Slot, folded: &str, owner: Owner, at: &Address) -> Option<Slot> {
        let input = match &slot.input {
            Input::Formula(formula) => {
                let formula = formula.clone();
                let mut bind = |reference: &FormulaRef| -> Result<Option<FormulaRef>, EngineError> {
                    match &reference.target {
                        Target::Unresolved(text) if fold(text) == folded => Ok(Some(self.bind(reference, owner, at))),
                        _ => Ok(None),
                    }
                };
                let node = formula.tree().map_references(&mut bind).ok()??;
                Input::Formula(self.intern(node))
            }
            Input::Value(Value::Object(object)) => {
                Input::Value(Value::Object(Shared::new(self.bind_object(object, folded, owner, at)?)))
            }
            Input::Value(Value::List(list)) => {
                let mut list = (**list).clone();
                let mut any = false;
                for index in 0..list.len() {
                    let Some(item) = list.get(index).cloned() else { continue };
                    if let Some(item) = self.bind_slot(&item, folded, owner, at) {
                        let _ = list.set(index, item);
                        any = true;
                    }
                }
                if !any {
                    return None;
                }
                Input::Value(Value::List(Shared::new(list)))
            }
            Input::Value(_) | Input::Text(_) => return None,
        };
        Some(Slot {
            input,
            style: slot.style,
            validation: slot.validation,
        })
    }

    /// A reference's text read again as R41 text against the document now,
    /// for the formula at `at`, or `None` when it doesn't read.
    pub(crate) fn read_again(&mut self, reference: &FormulaRef, at: &Address) -> Option<FormulaRef> {
        let functions = Functions::new();
        let text = self.printer(at, &functions).reference(reference).ok()?;
        let own = match at.root {
            Root::Block(id) => Some(id),
            Root::Name(_) => None,
        };
        let read = Compiler {
            doc: self,
            functions: &functions,
            text: &text,
            at: 0,
            origin: origin(at),
            own,
            any_block: false,
            outside_table: false,
            saved: false,
            as_written: false,
            depth: 0,
            locals: Vec::new(),
        }
        .reference_only();
        match read {
            Ok(Node::Reference(bound)) => Some(bound),
            _ => None,
        }
    }

    /// One unresolved reference, bound to `owner`: its text read
    /// again as R41 text now that the name exists, or, if that fails, the same
    /// steps under the owner's id.
    fn bind(&mut self, reference: &FormulaRef, owner: Owner, at: &Address) -> FormulaRef {
        if let Some(bound) = self.read_again(reference, at) {
            return bound;
        }
        // The steps don't fit what the name holds. They are kept under its id,
        // and the text shows `#REF!` until a value they fit comes (gate 5). A
        // bare block before a bracket or cell stands for its `data` (R41).
        let mut bound = reference.clone();
        bound.target = match owner {
            Owner::Block(id) => {
                let bare = match bound.path.first() {
                    Some(step) => !matches!(step, RefStep::Key(_)),
                    None => bound.range.is_some(),
                };
                if bare {
                    bound.path.insert(0, RefStep::Key(self.keys.intern(DATA)));
                }
                Target::Block(id)
            }
            Owner::Name(id) => Target::Name(id),
        };
        bound
    }
}

/// Finds the formula slots inside one slot.
fn visit(slot: &Slot, address: Address, keys: &mut Keys, found: &mut Vec<Address>) {
    let value = match &slot.input {
        Input::Formula(_) => {
            found.push(address);
            return;
        }
        Input::Value(value) => value,
        Input::Text(_) => return,
    };
    match value {
        Value::Object(object) => {
            for (key, slot) in object.entries() {
                visit(slot, address.clone().then(Step::Key(keys.intern(key))), keys, found);
            }
        }
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                visit(slot, address.clone().then(Step::Item(index as u32)), keys, found);
            }
        }
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                visit(
                    slot,
                    address.clone().then(Step::Element(row as u32, column as u32)),
                    keys,
                    found,
                );
            }
        }
        Value::Table(table) => {
            for row in 0..table.row_count() {
                for field in table.fields() {
                    if let Some(slot) = table.get(row, field.id) {
                        visit(
                            slot,
                            address.clone().then(Step::Field(field.id, row as u32)),
                            keys,
                            found,
                        );
                    }
                }
            }
        }
        Value::Grid(grid) => {
            for ((row, column), slot) in grid.cells() {
                visit(slot, address.clone().then(Step::Cell(row, column)), keys, found);
            }
        }
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
    }
}

/// Changes the slot at the end of `path`, inside `slot`.
fn update_slot(slot: &mut Slot, path: &[Step], keys: &Keys, change: impl FnOnce(&mut Slot)) -> Result<(), EngineError> {
    let Some((&step, rest)) = path.split_first() else {
        change(slot);
        return Ok(());
    };
    let Input::Value(value) = &mut slot.input else {
        return Err(EngineError::InvalidReference);
    };
    match (step, value) {
        (Step::Key(id), Value::Object(object)) => {
            let key = keys.key(id).ok_or(EngineError::InvalidReference)?.to_string();
            Shared::make_mut(object)
                .update(&key, |inner| update_slot(inner, rest, keys, change))
                .ok_or(EngineError::MissingProperty)?
        }
        (Step::Item(index), Value::List(list)) => {
            let list = Shared::make_mut(list);
            let mut inner = list.get(index as usize).ok_or(EngineError::OutOfRange)?.clone();
            update_slot(&mut inner, rest, keys, change)?;
            list.set(index as usize, inner).map(|_| ())
        }
        (Step::Element(row, column), Value::Array(array)) => {
            let array = Shared::make_mut(array);
            let mut inner = array
                .get(row as usize, column as usize)
                .ok_or(EngineError::OutOfRange)?
                .clone();
            update_slot(&mut inner, rest, keys, change)?;
            array.set(row as usize, column as usize, inner).map(|_| ())
        }
        (Step::Field(field, row), Value::Table(table)) => {
            let table = Shared::make_mut(table);
            let mut inner = table.get(row as usize, field).ok_or(EngineError::OutOfRange)?.clone();
            update_slot(&mut inner, rest, keys, change)?;
            table.set(row as usize, field, inner).map(|_| ())
        }
        (Step::Cell(row, column), Value::Grid(grid)) => {
            let grid = Shared::make_mut(grid);
            let mut inner = grid
                .get_current(row, column)
                .ok_or(EngineError::OutOfRange)?
                .into_owned();
            update_slot(&mut inner, rest, keys, change)?;
            grid.set(row, column, inner).map(|_| ())
        }
        _ => Err(EngineError::InvalidReference),
    }
}
