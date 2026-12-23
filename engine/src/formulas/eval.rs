//! R55, R58, R84, R86: evaluating a compiled formula. Evaluation reads the
//! document and the results kept in memory, and changes nothing: the result is
//! written back afterwards (R131).

use crate::conditions::Conditions;
use crate::document::Document;
use crate::error::EngineError;
use crate::formula::{FormulaRef, Node, RangePart, RefStep, Target};
use crate::functions::{FunctionEntry, Functions, Takes};
use crate::kinds::ErrorKind;
use crate::ops;
use crate::read::{Context, Here, Place};
use crate::slot::Slot;
use crate::value::{Literal, Reason, Value, reasons};

/// Evaluates formulas for one slot.
pub(crate) struct Evaluator<'a> {
    pub(crate) doc: &'a Document,
    pub(crate) functions: &'a Functions,
    pub(crate) ctx: Context<'a>,
    /// R171: the indexes lookups ask a recalculation run for, collected
    /// here so evaluation changes nothing. None outside a run.
    pub(crate) wants: Option<&'a std::cell::RefCell<Vec<crate::lookup_index::IndexKey>>>,
    /// R180: the local names in scope; `None` outside any LET or LAMBDA.
    pub(crate) env: crate::eval_local::Env,
    /// R185: how many calls of function values deep this evaluation is.
    pub(crate) calls: u32,
    /// The stacks a recalculation run's formulas share (`eval_machine`);
    /// None makes new ones.
    pub(crate) spare: Option<&'a std::cell::RefCell<crate::eval_machine::Spare>>,
    /// R211: compiled regular expressions the run's formulas share; None
    /// outside a run.
    pub(crate) regex: Option<&'a std::cell::RefCell<crate::formula_functions::RegexCache>>,
    pub(crate) reads: Option<&'a crate::reference_reads::Reads>,
    /// Recalculation already classified the tree while filing it. Questions
    /// and validation formulas classify their own tree when starting it.
    pub(crate) reference_mode: Option<bool>,
}

/// A formula's answer, and whether its outermost call spills (R84).
pub(crate) struct Evaluated {
    pub(crate) value: Result<Value, EngineError>,
    pub(crate) spills: bool,
}

impl<'a> Evaluator<'a> {
    /// A whole formula. Only a spilling call that is the whole formula spills
    /// (step 6 brief); one anywhere else gives its value unchanged.
    pub(crate) fn formula(&self, tree: &Node) -> Evaluated {
        Evaluated {
            value: self.finished(tree, self.eval(tree)),
            spills: self.spills_whole(tree),
        }
    }

    /// Whether a formula's value spills: only a spilling call that is the
    /// whole formula does (step 6 brief).
    pub(crate) fn spills_whole(&self, tree: &Node) -> bool {
        let mut top = tree;
        while let Node::Group(inner) = top {
            top = inner;
        }
        matches!(top, Node::Call(id, _)
            if self.functions.entry(*id).is_some_and(|entry| entry.definition.spills))
    }

    /// A formula's value as it leaves the formula. R182: a function value
    /// never leaves its formula.
    pub(crate) fn finished(&self, tree: &Node, value: Result<Value, EngineError>) -> Result<Value, EngineError> {
        if crate::eval_local::makes_functions(tree) {
            value.map(|value| crate::eval_local::uncalled(value, self.ctx.at))
        } else {
            value
        }
    }

    fn error(&self, kind: ErrorKind) -> Value {
        Value::error_at(kind, self.ctx.at)
    }

    /// A node's value, worked out on the engine's own stack
    /// (`eval_machine`): every formula takes this one path.
    pub(crate) fn eval(&self, node: &Node) -> Result<Value, EngineError> {
        crate::eval_machine::run(self, node)
    }

    /// A node that is worked out without working out any other: a value
    /// written as it is, a reference, a local name or a function's name.
    /// None for anything with parts, and for a LAMBDA (the machine makes
    /// those, to find their bodies again).
    pub(crate) fn leaf(&self, node: &Node) -> Option<Result<Value, EngineError>> {
        let mut node = node;
        while let Node::Group(inner) = node {
            node = inner;
        }
        Some(Ok(match node {
            Node::Number(number) => Value::number(*number),
            Node::Text(text) => Value::Literal(crate::value::Literal::Text(text.clone())),
            Node::Boolean(boolean) => Value::boolean(*boolean),
            Node::Error(kind) => self.error(*kind),
            Node::Reference(reference) => return Some(self.reference(reference)),
            // R141: the name nobody has, as written.
            Node::UnknownCall(name, _) => Value::error_because(
                ErrorKind::Name,
                self.ctx.at,
                Reason::new(reasons::UNKNOWN_NAME).with(Value::Literal(Literal::Text(name.clone()))),
            ),
            Node::Omitted => Value::Empty,
            Node::Local(level, _) => return Some(self.local(*level)),
            Node::Function(id) => Evaluator::builtin_value(*id),
            _ => return None,
        }))
    }

    /// A reference's value (R45, R57): one slot, a whole value with its
    /// formulas' results, or a range's values.
    pub(crate) fn reference(&self, reference: &FormulaRef) -> Result<Value, EngineError> {
        let place = self.doc.place(reference, self.ctx);
        let value = self.place_value(place)?;
        Ok(self.explained(value, reference))
    }

    /// R141: a reference that made its error here says why, when the engine
    /// knows: an unknown name, or an A1 reference in a Table (R43).
    pub(crate) fn explained(&self, value: Value, reference: &FormulaRef) -> Value {
        let Value::Error(error) = &value else {
            return value;
        };
        if error.reason.is_some() || error.origin.as_ref() != Some(self.ctx.at) {
            return value;
        }
        let reason = match (&reference.target, error.kind) {
            (Target::Unresolved(name), ErrorKind::Name) => {
                Reason::new(reasons::UNKNOWN_NAME).with(Value::Literal(Literal::Text(name.clone())))
            }
            (_, ErrorKind::Ref) => {
                if let Some(text) = self.a1_in_table(reference) {
                    Reason::new(reasons::A1_IN_TABLE).with(Value::text(&text))
                } else if let Some(name) = self.missing_property(reference) {
                    Reason::new(reasons::MISSING_PROPERTY).with(Value::text(&name))
                } else if let Some(text) = self.not_a_spill(reference) {
                    Reason::new(reasons::NOT_A_SPILL).with(Value::text(&text))
                } else {
                    return value;
                }
            }
            _ => return value,
        };
        Value::error_because(error.kind, self.ctx.at, reason)
    }

    /// The A1 text of a reference whose cells land on a Table (R43).
    fn a1_in_table(&self, reference: &FormulaRef) -> Option<String> {
        let cell = reference.path.iter().position(|step| matches!(step, RefStep::Cell(_)));
        let cells = matches!(reference.range, Some(RangePart::Cells { .. }));
        if cell.is_none() && !cells {
            return None;
        }
        // The value the cells are taken from: the reference up to them.
        let before = FormulaRef {
            path: reference.path[..cell.unwrap_or(reference.path.len())].to_vec(),
            range: None,
            ..reference.clone()
        };
        let Place::Slot(address) = self.doc.place(&before, self.ctx) else {
            return None;
        };
        match self.doc.walk(&address) {
            Ok(Here::Value(Value::Table(_))) => self.doc.printer(self.ctx.at, self.functions).grid_text(reference),
            _ => None,
        }
    }

    /// True when the reference, cut after its first `steps` steps and
    /// without its range, lands on something that is there.
    fn lands(&self, reference: &FormulaRef, steps: usize) -> bool {
        let cut = FormulaRef {
            path: reference.path[..steps].to_vec(),
            range: None,
            ..reference.clone()
        };
        match self.doc.place(&cut, self.ctx) {
            Place::Slot(address) => self.doc.walk(&address).is_ok(),
            Place::Gone(_) | Place::Vacant { .. } | Place::Untyped(..) => false,
            Place::Spilled(_) | Place::Range(..) => true,
        }
    }

    /// The name of the first property a reference asks for that its holder
    /// doesn't have (`Calc.nothere`), when everything before it is there.
    /// Nothing was deleted: the name never was a property.
    fn missing_property(&self, reference: &FormulaRef) -> Option<String> {
        if reference.deleted {
            return None;
        }
        let holder = match &reference.target {
            Target::Block(id) => self.doc.block(*id).is_some(),
            Target::This => true,
            Target::Name(_) => self.lands(reference, 0),
            Target::Own | Target::Unresolved(_) => false,
        };
        if !holder {
            return None;
        }
        for (at, step) in reference.path.iter().enumerate() {
            if self.lands(reference, at + 1) {
                continue;
            }
            return match step {
                RefStep::Key(key) => self.doc.keys().key(*key).map(str::to_string),
                _ => None,
            };
        }
        None
    }

    /// The cell a `B3#` reference names, as written, when the cell is there
    /// and doesn't spill.
    fn not_a_spill(&self, reference: &FormulaRef) -> Option<String> {
        if reference.deleted || !matches!(reference.range, Some(RangePart::Spill)) {
            return None;
        }
        if !self.lands(reference, reference.path.len()) {
            return None;
        }
        self.doc.printer(self.ctx.at, self.functions).grid_text(reference)
    }

    pub(crate) fn place_value(&self, place: Place) -> Result<Value, EngineError> {
        self.track(&place);
        if self.blocked(&place) {
            return Ok(Value::error_at(ErrorKind::Calc, self.ctx.at));
        }
        match place {
            Place::Gone(kind) => Ok(self.error(kind)),
            Place::Vacant { gone: true, .. } => Ok(self.error(ErrorKind::Ref)),
            Place::Vacant { .. } => Ok(Value::Empty),
            Place::Slot(address) => self.doc.read_value(&address, self.ctx),
            // `B3#` is the whole spill; `#REF!` when B3 doesn't spill.
            Place::Spilled(address) => Ok(self
                .doc
                .spilled_whole(&address)
                .unwrap_or_else(|| self.error(ErrorKind::Ref))),
            Place::Range(container, part, area) => self.doc.range_value(&container, &part, area, self.ctx),
            Place::Untyped(address, steps, range) => match self.doc.retype(address, &steps, range) {
                Place::Untyped(..) => Ok(self.error(ErrorKind::Ref)),
                place => self.place_value(place),
            },
        }
    }
}

/// One call of a function, as its code sees it (step 6 brief). Arguments are
/// read by position, from 0.
pub struct Call<'e, 'a> {
    random: &'e std::cell::Cell<u64>,
    pub(crate) eval: &'e Evaluator<'a>,
    entry: &'e FunctionEntry,
    pub(crate) arguments: &'e [Node],
    pub(crate) values: Vec<Option<crate::eval_reference::EvalAnswer>>,
    pub(crate) returned: Option<Place>,
    /// The argument the code asked for that the machine works out first;
    /// the code then runs again with it (`eval_machine`).
    pub(crate) need: Option<usize>,
    /// The calls of function values the code hands the machine to make
    /// (MAP and its kind).
    pub(crate) drive: Option<Box<dyn Drive>>,
}

impl<'e, 'a> Call<'e, 'a> {
    pub(crate) fn new(
        eval: &'e Evaluator<'a>,
        entry: &'e FunctionEntry,
        arguments: &'e [Node],
        values: Vec<Option<crate::eval_reference::EvalAnswer>>,
        random: &'e std::cell::Cell<u64>,
    ) -> Call<'e, 'a> {
        Call {
            random,
            eval,
            entry,
            arguments,
            values,
            returned: None,
            need: None,
            drive: None,
        }
    }

    /// One draw from this formula's frozen context, at its stable position.
    /// The counter belongs to the machine, not the document or the host.
    pub(crate) fn random_bits(&self) -> Option<u64> {
        let context = self.eval.doc.calc.context?;
        let counter = self.random.get();
        self.random.set(counter.wrapping_add(1));
        Some(context.bits(self.eval.ctx.at, counter))
    }

    /// Hands the machine calls of function values to make: `drive` says
    /// which, one at a time, and gives the answer at the end. The value the
    /// code returns itself is not used.
    pub(crate) fn drive(&mut self, drive: Box<dyn Drive>) -> Result<Value, EngineError> {
        self.drive = Some(drive);
        Ok(Value::Empty)
    }

    /// Who makes this call's errors: its name and where it runs.
    pub(crate) fn teller(&self) -> Tell {
        Tell {
            name: self.entry.name.clone(),
            at: self.eval.ctx.at.clone(),
        }
    }
}

/// The next step of calls handed to the machine (`Call::drive`).
pub(crate) enum Next {
    /// Call this function with these values; its answer comes to the next
    /// step.
    Call(
        crate::shared::Shared<crate::eval_local::Function>,
        crate::eval_local::Given,
    ),
    Done(Value),
}

/// Calls of function values a built-in hands to the machine, so none of
/// them sits on the host's stack.
pub(crate) trait Drive {
    /// `answer` is the last call's, None at the start.
    fn step(&mut self, answer: Option<Value>) -> Result<Next, EngineError>;
}

/// Makes a call's errors after its code has returned (`Call::teller`).
pub(crate) struct Tell {
    name: crate::shared::Text,
    at: crate::address::Address,
}

impl Tell {
    /// As `Call::fail`.
    pub(crate) fn fail(&self, kind: ErrorKind, code: &str) -> Fail {
        let mut reason = Reason::new(code);
        reason.function = Some(self.name.clone());
        Fail {
            kind,
            at: self.at.clone(),
            reason,
        }
    }
}

/// What the machine sets an argument it must work out first to: never seen
/// by a function's caller.
pub(crate) const NEEDED: EngineError = EngineError::NotBuilt("an argument the machine works out first");

impl Call<'_, '_> {
    /// How many arguments were written, empty ones included.
    pub fn len(&self) -> usize {
        self.arguments.len()
    }

    /// Whether no arguments were written.
    pub fn is_empty(&self) -> bool {
        self.arguments.is_empty()
    }

    /// The function's name, as its table writes it.
    pub fn name(&self) -> &str {
        &self.entry.name
    }

    /// True when the argument was left empty (`TESTFN(1,,2)`).
    pub fn is_omitted(&self, index: usize) -> bool {
        matches!(self.arguments.get(index), Some(Node::Omitted))
    }

    /// The argument's value. A lazy argument is evaluated the first time it
    /// is asked for; an empty one is Empty. A range is its Array (or its
    /// List). Past the last argument answers `out_of_range`.
    pub fn value(&mut self, index: usize) -> Result<Value, EngineError> {
        if let Some(Some(value)) = self.values.get(index) {
            return self.eval.dereference(value.clone());
        }
        let node = self.arguments.get(index).ok_or(EngineError::OutOfRange)?;
        self.not_inspected(index)?;
        // Anything with parts is worked out by the machine, which runs the
        // code again once it has the value.
        let Some(value) = self.eval.leaf(node) else {
            self.need = Some(index);
            return Err(NEEDED);
        };
        let value = value?;
        self.values[index] = Some(value.clone().into());
        Ok(value)
    }

    /// R141: an error this call gives, with a reason the app can explain:
    /// `call.fail(ErrorKind::NotAvailable, "not_found").argument(1).with(value)`.
    /// The engine fills in where it started (this formula's slot) and the
    /// function's name. The kind alone decides how the error behaves.
    pub fn fail(&self, kind: ErrorKind, code: &str) -> Fail {
        let mut reason = Reason::new(code);
        reason.function = Some(self.entry.name.clone());
        Fail {
            kind,
            at: self.eval.ctx.at.clone(),
            reason,
        }
    }

    /// The argument read as a condition (R136), for IF, AND, OR and NOT:
    /// TRUE or FALSE as it is, Empty (an omitted argument too) as FALSE. An
    /// error comes back as it is, and any other value as `#VALUE!`, for the
    /// function to give. A List or Array answers `unspecified` here: read it
    /// item by item with `conditions` (R145).
    pub fn condition(&mut self, index: usize) -> Result<Result<bool, Value>, EngineError> {
        let value = self.value(index)?;
        ops::condition(&value, self.eval.ctx.at)
    }

    /// R145: the argument read as a condition item by item, for IF and NOT
    /// (one answer per item) and for AND and OR (one answer for all). A List
    /// or Array gives one condition per item, each as `condition` reads one
    /// value; anything else gives one.
    pub fn conditions(&mut self, index: usize) -> Result<Conditions, EngineError> {
        let value = self.value(index)?;
        Conditions::read(&value, self.eval.ctx.at)
    }

    /// Visits every value of the argument that isn't Empty, row by row: each
    /// slot a reference covers, read where it is with nothing copied, or the
    /// items of an Array or List value, or the value itself.
    pub fn each(&mut self, index: usize, visit: &mut dyn FnMut(&Value)) -> Result<(), EngineError> {
        self.not_inspected(index)?;
        let Some(mut place) = self.reference(index)? else {
            let value = self.value(index)?;
            each_in(&value, visit);
            return Ok(());
        };
        let eval = self.eval;
        let original = self.arguments.get(index).and_then(written_reference);
        let explained = |value: Value| match original {
            Some(r) => eval.explained(value, r),
            None => value,
        };

        if let Place::Untyped(address, steps, range) = place {
            place = eval.doc.retype(address, &steps, range);
        }
        eval.track(&place);
        if eval.blocked(&place) {
            visit(&eval.error(ErrorKind::Calc));
            return Ok(());
        }
        match place {
            Place::Range(container, part, area) => {
                // A Grid range over more than one column, or with spills in
                // it, is read column by column: sort it into rows. Every
                // other range is read in row order already.
                let grid = matches!(part, RangePart::Cells { .. });
                let ordered = !grid
                    || (area.columns.0 == area.columns.1
                        && eval.doc.calc.spills_meeting(&container, &area).next().is_none());
                let mut cells: Vec<(u32, u32, Value)> = Vec::new();
                let size = eval
                    .doc
                    .range_cells(&container, &part, area, &mut |row, column, value| {
                        if !value.is_empty() {
                            if ordered {
                                visit(value);
                            } else {
                                cells.push((row, column, value.clone()));
                            }
                        }
                        Ok(())
                    })?;
                if let Err(kind) = size {
                    visit(&explained(eval.error(kind)));
                    return Ok(());
                }
                cells.sort_by_key(|(row, column, _)| (*row, *column));
                cells.iter().for_each(|(_, _, value)| visit(value));
            }
            Place::Gone(kind) => visit(&explained(eval.error(kind))),
            Place::Vacant { gone: true, .. } => visit(&explained(eval.error(ErrorKind::Ref))),
            Place::Vacant { .. } => each_in(&Value::Empty, visit),
            Place::Untyped(..) => visit(&explained(eval.error(ErrorKind::Ref))),
            Place::Slot(address) => each_in(&explained(eval.doc.read_value(&address, eval.ctx)?), visit),
            Place::Spilled(address) => match eval.doc.spilled_whole(&address) {
                Some(value) => each_in(&value, visit),
                None => visit(&explained(eval.error(ErrorKind::Ref))),
            },
        }
        Ok(())
    }
}

impl Call<'_, '_> {
    /// How argument `index` is handed over (R59a, R148).
    pub fn takes(&self, index: usize) -> Takes {
        self.entry.param(index).takes
    }

    /// R148: where an inspected argument points, read without its value:
    /// Whether the argument resolves to a reference and whether its first
    /// slot holds a formula. Resolving a returned or local reference works
    /// out its selector without reading the referenced values (R209).
    pub fn inspect(&mut self, index: usize) -> Result<Inspected, EngineError> {
        if self.eval.reads.is_none()
            && let Some(reference) = self.arguments.get(index).and_then(written_reference)
        {
            self.eval.track_metadata(&self.eval.doc.place(reference, self.eval.ctx));
            return Ok(self.eval.doc.inspect(reference, self.eval.ctx));
        }
        Ok(match self.reference(index)? {
            Some(place) => {
                self.eval.track_metadata(&place);
                self.eval.doc.inspect_place(place)
            }
            None => Inspected::NotReference,
        })
    }

    /// Whether argument `index` is a reference written where the function
    /// only inspects (R148): it hands over no value.
    pub(crate) fn inspected_reference(&self, index: usize) -> bool {
        self.not_inspected(index).is_err()
    }

    /// An inspected argument that is a reference was never filed as read
    /// (R148), so its value can't be handed over: `invalid_reference`.
    fn not_inspected(&self, index: usize) -> Result<(), EngineError> {
        let inspected = self.takes(index) == Takes::Inspect;
        match self.arguments.get(index) {
            Some(node) if inspected && written_reference(node).is_some() => Err(EngineError::InvalidReference),
            _ => Ok(()),
        }
    }
}

/// The reference written as an argument, through parentheses.
pub(crate) fn written_reference(node: &Node) -> Option<&FormulaRef> {
    let mut node = node;
    while let Node::Group(inner) = node {
        node = inner;
    }
    match node {
        Node::Reference(reference) => Some(reference),
        _ => None,
    }
}

/// R148: what an inspected argument points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inspected {
    /// Not a reference: a value, a calculation or a call (until ), a
    /// deleted reference, a name nobody has, a property, item, field or row
    /// that isn't there, or `B3#` when B3 holds no formula.
    NotReference,
    /// One stored slot or a whole value: a cell, an item, an element, a
    /// Table cell, a property, a block or a Name. `formula`: it holds one.
    Slot { formula: bool },
    /// A range, or a spill (`B3#`). `formula`: its first slot holds one.
    Range { formula: bool },
}

impl Inspected {
    /// Whether the argument is a reference.
    pub fn is_reference(self) -> bool {
        self != Inspected::NotReference
    }
}

/// The values of one value that aren't Empty: an Array's elements row by row,
/// a List's items, or the value itself.
fn each_in(value: &Value, visit: &mut dyn FnMut(&Value)) {
    let mut one = |value: &Value| {
        if !value.is_empty() {
            visit(value);
        }
    };
    match value {
        Value::Array(array) => array
            .filled_cells()
            .filter_map(|(_, slot)| slot.value())
            .for_each(&mut one),
        Value::List(list) => list.iter().filter_map(Slot::value).for_each(&mut one),
        other => one(other),
    }
}

/// R141: an error a function is making (`Call::fail`). Turn it into the
/// value the function gives with `.into()`.
pub struct Fail {
    kind: ErrorKind,
    at: crate::address::Address,
    reason: Reason,
}

impl Fail {
    /// The argument the error is about, counting from 1.
    pub fn argument(mut self, argument: u32) -> Fail {
        self.reason.argument = argument;
        self
    }

    /// A plain value the app may show (a number, text, TRUE/FALSE, a date or
    /// time); a container or an error is left out, and past four are too.
    pub fn with(mut self, value: Value) -> Fail {
        self.reason = self.reason.with(value);
        self
    }

    /// The kind of value the function got (an Object, a List, an Array, a
    /// Table), for a value `with` can't show.
    pub fn received(mut self, value: &Value) -> Fail {
        self.reason = self.reason.received(value);
        self
    }
}

impl From<Fail> for Value {
    fn from(fail: Fail) -> Value {
        Value::error_because(fail.kind, &fail.at, fail.reason)
    }
}
