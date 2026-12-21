//! R185: every formula is worked out here, with the engine's own stacks of
//! tasks and values in memory, never by recursion on the host's stack. A
//! LAMBDA calling itself, directly or through MAP and its kind, stops at
//! `MACHINE_CALLS`, not where the browser's stack runs out.
//!
//! A built-in's code still runs as plain Rust. When it asks for an argument
//! with parts that isn't worked out yet (a lazy one: IFERROR's fallback, a
//! CHOOSE choice), `Call::value` says so instead of recursing, the machine
//! works the argument out, and the code runs again with it kept. The LAMBDA
//! helpers hand the machine their calls one at a time (`Call::drive`).

use crate::error::EngineError;
use crate::eval::{Call, Drive, Evaluator, Next};
use crate::eval_local::{Bound, Callable, Function};
pub(crate) use crate::eval_pause::{Halfway, Meter};
use crate::eval_pause::{NodeSpot, Scopes};
use crate::eval_reference::EvalAnswer;
use crate::formula::{Infix, Lambda, Node, Prefix};
use crate::functions::{FunctionEntry, FunctionId, Takes, Timing};
use crate::kinds::ErrorKind;
use crate::ops;
use crate::shared::Shared;
use crate::value::Value;

/// R185: how many function calls deep a formula goes. Memory, not the
/// host's stack, is what each costs (R90 still bounds every value).
pub(crate) const MACHINE_CALLS: u32 = 100_000;

/// One thing left to do. `N` names a node of the formula: a borrow while
/// the machine runs, a `NodeSpot` while a paused formula waits. A
/// task with parts names the node they are in (the chain, the call, the
/// LET), so a paused task needs nothing but nodes.
pub(crate) enum Task<N> {
    Eval(N, usize),
    Negate(usize),
    Read(usize),
    Percent(usize),
    List(usize),
    Array(usize, usize),
    /// A chain's operands from `i` on, the running value on the value stack.
    Chain {
        node: N,
        i: usize,
        scope: usize,
    },
    /// A built-in call: its eager values one by one, then the code, again
    /// after each argument it asked for.
    Call {
        id: FunctionId,
        node: N,
        values: Vec<Option<EvalAnswer>>,
        pending: Option<usize>,
        scope: usize,
    },
    /// IF with its test on the value stack.
    If {
        id: FunctionId,
        node: N,
        scope: usize,
    },
    IfWhole,
    Let {
        node: N,
        done: usize,
        pending: bool,
        scope: usize,
    },
    /// A call of a function value: the callee, then each value.
    Invoke {
        node: N,
        function: Option<Shared<Function>>,
        given: Bound,
        pending: bool,
        scope: usize,
    },
    /// A built-in's calls of function values (`Call::drive`); `waiting`:
    /// the last call's answer is on the value stack.
    Drive {
        drive: Box<dyn Drive>,
        scope: usize,
        waiting: bool,
    },
    /// The end of a LAMBDA's body or a LET: its scope goes.
    Leave(usize),
}

/// What a built-in's code gave.
enum Ran {
    Value(EvalAnswer),
    /// It asked for argument `.0`, which the machine works out first.
    Need(usize, Vec<Option<EvalAnswer>>),
    Drive(Box<dyn Drive>),
}

/// The stacks one run kept, for the next run to reuse (`run`).
#[derive(Default)]
pub(crate) struct Spare {
    tasks: Vec<Task<&'static Node>>,
    values: Vec<EvalAnswer>,
    scopes: Vec<Evaluator<'static>>,
    /// The Names' LAMBDAs earlier formulas of the run met (`run`).
    held: Vec<Shared<Lambda>>,
}

/// An empty Vec of another lifetime in the same memory: collecting a
/// Vec's own iterator into one of the same layout reuses its buffer.
fn recycle<A, B>(mut from: Vec<A>) -> Vec<B> {
    from.clear();
    from.into_iter().map(|_| unreachable!()).collect()
}

pub(crate) struct Machine<'a, 't> {
    pub(crate) random: std::cell::Cell<u64>,
    /// Value-only LET/LAMBDA keeps the existing materialized-value path.
    /// Reference-sensitive paths, including named LAMBDA bodies, retain places.
    pub(crate) keeps_references: bool,
    pub(crate) tasks: Vec<Task<&'t Node>>,
    pub(crate) values: Vec<EvalAnswer>,
    pub(crate) scopes: Scopes<'a>,
    /// A resumed formula's tasks not yet needed, under `tasks`; each is
    /// turned back into a borrowing task when the machine gets to it.
    pub(crate) frozen: Vec<Task<NodeSpot>>,
    /// The nodes of the trees `frozen` names, by tree (`eval_pause`).
    pub(crate) nodes: Vec<Vec<&'t Node>>,
    /// How a resumed formula's scopes are made again: the formula's own.
    pub(crate) pattern: Option<Evaluator<'a>>,
    /// The LAMBDA bodies met so far, by where their `Shared` points: a
    /// function value finds its body here, borrowed from a tree that
    /// outlives the run.
    bodies: Vec<(usize, &'t Lambda)>,
    /// Names' LAMBDAs held for this run (`run`).
    held: &'t [Shared<Lambda>],
    /// A Name's LAMBDA the run met that isn't held yet: it stops.
    missing: Option<Shared<Lambda>>,
}

/// How a formula's work on the machine ended.
pub(crate) enum Worked {
    Done(Result<Value, EngineError>),
    /// The meter said stop: the formula waits, owning what it needs.
    Paused(Halfway),
}

/// Works `tree` out on the machine, to the end.
///
/// A Name's LAMBDA is read from its formula as a value no tree of the run
/// holds, so its body can't be lent to the run's tasks. The first time a
/// run meets one, it stops, keeps the LAMBDA, and starts the formula again
/// with it held from the start: evaluation changes nothing, so the answer
/// is the same. A recalculation run keeps what it held for its later
/// formulas, so it starts again once per Name's LAMBDA, not per formula.
pub(crate) fn run(base: &Evaluator<'_>, tree: &Node) -> Result<Value, EngineError> {
    match work(base, tree, None, &mut Meter::endless()) {
        Worked::Done(result) => result,
        // An endless meter never says stop.
        Worked::Paused(_) => Err(EngineError::Unspecified(crate::error::Question::SpillEdges)),
    }
}

/// Works `tree` out until it is done or `meter` says stop.
/// `halfway` is the same formula paused before, over the same document.
pub(crate) fn work(base: &Evaluator<'_>, tree: &Node, halfway: Option<Halfway>, meter: &mut Meter) -> Worked {
    let mut spare = base
        .spare
        .map(|spare| std::mem::take(&mut *spare.borrow_mut()))
        .unwrap_or_default();
    let mut halfway = halfway;
    let mut held = match &mut halfway {
        Some(paused) => std::mem::take(&mut paused.held),
        None => std::mem::take(&mut spare.held),
    };
    let mut pausing = true;
    loop {
        let mut machine = match halfway.take() {
            Some(paused) => Machine::resume(base, tree, &held, paused, std::mem::take(&mut spare)),
            None => Machine::start(base, tree, &held, std::mem::take(&mut spare)),
        };
        let result = if pausing {
            machine.go(meter)
        } else {
            machine.go(&mut Meter::endless())
        };
        let missing = machine.missing.take();
        match (result, missing) {
            (_, Some(lambda)) => {
                spare = machine.put_away();
                held.push(lambda);
            }
            (Ok(None), None) => match machine.pause(tree, &held) {
                Some(mut paused) => {
                    let rest = machine.put_away();
                    paused.held = held;
                    if let Some(place) = base.spare {
                        *place.borrow_mut() = rest;
                    }
                    return Worked::Paused(paused);
                }
                // Nothing in the tasks it can't name: it goes on to the
                // end instead.
                None => {
                    spare = machine.put_away();
                    pausing = false;
                }
            },
            (result, None) => {
                spare = machine.put_away();
                // Later formulas of the run start with these held.
                if let Some(place) = base.spare {
                    spare.held = held;
                    *place.borrow_mut() = spare;
                }
                return Worked::Done(result.map(Option::unwrap_or_default));
            }
        }
    }
}

impl<'a, 't> Machine<'a, 't>
where
    'a: 't,
{
    fn start(base: &Evaluator<'a>, tree: &'t Node, held: &'t [Shared<Lambda>], spare: Spare) -> Machine<'a, 't> {
        let mut machine = Machine::empty(held, spare);
        machine.keeps_references = base.preserves_references(tree);
        machine.pattern = Some(base.same());
        machine.scopes.push(base.same());
        machine.tasks.push(Task::Eval(tree, 0));
        machine
    }

    /// A machine with nothing to do, on the stacks a run kept.
    pub(crate) fn empty(held: &'t [Shared<Lambda>], spare: Spare) -> Machine<'a, 't> {
        Machine {
            random: std::cell::Cell::new(0),
            keeps_references: false,
            tasks: recycle(spare.tasks),
            values: spare.values,
            scopes: Scopes {
                kept: Vec::new(),
                live: recycle(spare.scopes),
            },
            frozen: Vec::new(),
            nodes: Vec::new(),
            pattern: None,
            bodies: Vec::new(),
            held,
            missing: None,
        }
    }

    /// The stacks, empty, for the next run.
    pub(crate) fn put_away(self) -> Spare {
        let mut values = self.values;
        values.clear();
        Spare {
            tasks: recycle(self.tasks),
            values,
            scopes: recycle(self.scopes.live),
            held: Vec::new(),
        }
    }

    /// A LAMBDA body the machine may be asked for, borrowed from a tree.
    pub(crate) fn know(&mut self, lambda: &'t Shared<Lambda>) {
        self.found(lambda);
    }

    fn pop(&mut self) -> EvalAnswer {
        self.values.pop().unwrap_or_default()
    }

    fn pop_value(&mut self, scope: usize) -> Result<Value, EngineError> {
        let answer = self.pop();
        self.scopes[scope].dereference(answer)
    }

    /// Runs until the formula's value is worked out, or until `meter` says
    /// stop between two steps (None: the tasks left wait).
    fn go(&mut self, meter: &mut Meter) -> Result<Option<Value>, EngineError> {
        loop {
            if self.tasks.is_empty() && !self.thaw()? {
                let answer = self.pop();
                return self
                    .pattern
                    .as_ref()
                    .ok_or(EngineError::InvalidFormula)?
                    .dereference(answer)
                    .map(Some);
            }
            if meter.tick() {
                return Ok(None);
            }
            if let Some(task) = self.tasks.pop() {
                self.step(task)?;
            }
        }
    }

    // Its one caller is the machine's loop: inlined there, as before slices.
    #[inline(always)]
    fn step(&mut self, task: Task<&'t Node>) -> Result<(), EngineError> {
        match task {
            Task::Eval(node, scope) => self.eval(node, scope)?,
            Task::Read(scope) => {
                let value = self.pop_value(scope)?;
                self.values.push(value.into());
            }
            Task::Negate(scope) => {
                let value = self.pop_value(scope)?;
                self.values
                    .push((ops::negate(value, self.scopes[scope].ctx.at)?).into());
            }
            Task::Percent(scope) => {
                let value = self.pop_value(scope)?;
                self.values
                    .push((ops::percent(value, self.scopes[scope].ctx.at)?).into());
            }
            Task::List(count) => {
                let items = self.values.split_off(self.values.len() - count);
                let mut list = crate::list::List::new();
                for item in items {
                    list.push(crate::slot::Slot::new(
                        self.pattern
                            .as_ref()
                            .ok_or(EngineError::InvalidFormula)?
                            .dereference(item)?,
                    ))?;
                }
                self.values.push((Value::from(list)).into());
            }
            Task::Array(rows, columns) => {
                let elements = self.values.split_off(self.values.len() - rows * columns);
                let mut array = crate::array::Array::new(rows, columns)?;
                for (at, element) in elements.into_iter().enumerate() {
                    array.set(
                        at / columns.max(1),
                        at % columns.max(1),
                        crate::slot::Slot::new(
                            self.pattern
                                .as_ref()
                                .ok_or(EngineError::InvalidFormula)?
                                .dereference(element)?,
                        ),
                    )?;
                }
                self.values.push((Value::from(array)).into());
            }
            Task::Chain { node, i, scope } => {
                let rest = chain_rest(node);
                if i > 0 {
                    let right = self.pop();
                    let left = self.pop();
                    let at = self.scopes[scope].ctx.at;
                    let eval = &self.scopes[scope];
                    let answer = if rest[i - 1].0 == Infix::Range {
                        crate::eval_reference::between(left, right, at)
                    } else {
                        ops::binary(rest[i - 1].0, eval.dereference(left)?, eval.dereference(right)?, at)?.into()
                    };
                    self.values.push(answer);
                }
                if matches!(self.values.last(), Some(EvalAnswer::Reference(_)))
                    && rest.get(i).is_some_and(|(op, _)| *op != Infix::Range)
                {
                    let value = self.pop_value(scope)?;
                    self.values.push(value.into());
                }
                // Errors pass through: the leftmost one wins.
                let done = i == rest.len() || matches!(self.values.last(), Some(EvalAnswer::Value(Value::Error(_))));
                if !done {
                    self.tasks.push(Task::Chain { node, i: i + 1, scope });
                    self.tasks.push(Task::Eval(&rest[i].1, scope));
                }
            }
            Task::Call {
                id,
                node,
                values,
                pending,
                scope,
            } => self.call(id, node, values, pending, scope)?,
            Task::If { id, node, scope } => {
                let args = call_args(node);
                let raw = self.pop();
                let test = self.scopes[scope].dereference(raw)?;
                let eval = &self.scopes[scope];
                match crate::formula_functions::scalar_test(&test, eval.ctx.at)? {
                    Some(Err(error)) => self.values.push(error.into()),
                    Some(Ok(flag)) => {
                        let index = if flag { 1 } else { 2 };
                        if index < args.len() {
                            self.tasks.push(Task::IfWhole);
                            self.tasks.push(Task::Eval(&args[index], scope));
                        } else {
                            let value = crate::formula_functions::if_whole(Value::boolean(flag))?;
                            self.values.push((value).into());
                        }
                    }
                    // A List or Array test: IF itself goes item by item.
                    None => {
                        let mut values = vec![None; args.len()];
                        values[0] = Some(test.into());
                        self.call(id, node, values, None, scope)?;
                    }
                }
            }
            Task::IfWhole => {
                let answer = self.pop();
                self.values.push(match answer {
                    EvalAnswer::Value(value) => crate::formula_functions::if_whole(value)?.into(),
                    reference => reference,
                });
            }
            Task::Let {
                node,
                mut done,
                pending,
                scope,
            } => {
                let Node::Let(bindings, result) = node else {
                    return Err(EngineError::InvalidFormula);
                };
                if pending {
                    let value = self.pop();
                    self.scopes[scope].bind_local(value, false);
                    done += 1;
                }
                // Names bound so far are in the scope; go on with the next.
                while done < bindings.len() {
                    let named = &bindings[done].1;
                    let eval = &self.scopes[scope];
                    let (value, omitted) = match eval.bound_without_work(named) {
                        Some(pair) => pair,
                        None => match if self.keeps_references {
                            eval.answer(named)
                        } else {
                            eval.leaf(named).map(|value| value.map(EvalAnswer::Value))
                        } {
                            Some(value) => (value?, false),
                            None => {
                                self.tasks.push(Task::Let {
                                    node,
                                    done,
                                    pending: true,
                                    scope,
                                });
                                self.tasks.push(Task::Eval(named, scope));
                                return Ok(());
                            }
                        },
                    };
                    self.scopes[scope].bind_local(value, omitted);
                    done += 1;
                }
                self.tasks.push(Task::Eval(result, scope));
            }
            Task::Invoke {
                node,
                function,
                mut given,
                pending,
                scope,
            } => {
                let args = call_args(node);
                let function = match function {
                    Some(function) => function,
                    None => match self.pop_value(scope)? {
                        Value::Function(function) => function,
                        // An error in the callee's place passes through (R89).
                        error @ Value::Error(_) => {
                            self.values.push((error).into());
                            return Ok(());
                        }
                        other => {
                            let refused = self.scopes[scope].not_a_function(&other);
                            self.values.push((refused).into());
                            return Ok(());
                        }
                    },
                };
                if pending {
                    let value = self.pop();
                    given.push((value, false));
                }
                while given.len() < args.len() {
                    let arg = &args[given.len()];
                    let eval = &self.scopes[scope];
                    match eval.bound_without_work(arg) {
                        Some(pair) => given.push(pair),
                        None => match if self.keeps_references {
                            eval.answer(arg)
                        } else {
                            eval.leaf(arg).map(|value| value.map(EvalAnswer::Value))
                        } {
                            Some(value) => given.push((value?, false)),
                            None => {
                                self.tasks.push(Task::Invoke {
                                    node,
                                    function: Some(function),
                                    given,
                                    pending: true,
                                    scope,
                                });
                                self.tasks.push(Task::Eval(arg, scope));
                                return Ok(());
                            }
                        },
                    }
                }
                self.apply(&function, given, scope)?;
            }
            Task::Drive {
                mut drive,
                scope,
                waiting,
            } => {
                let answer = if waiting { Some(self.pop_value(scope)?) } else { None };
                match drive.step(answer)? {
                    Next::Done(value) => self.values.push(value.into()),
                    Next::Call(function, given) => {
                        self.tasks.push(Task::Drive {
                            drive,
                            scope,
                            waiting: true,
                        });
                        self.apply(
                            &function,
                            given.into_iter().map(|(v, omitted)| (v.into(), omitted)).collect(),
                            scope,
                        )?;
                    }
                }
            }
            Task::Leave(scope) => self.scopes.truncate(scope),
        }
        Ok(())
    }

    fn eval(&mut self, node: &'t Node, scope: usize) -> Result<(), EngineError> {
        let tasks = &mut self.tasks;
        match node {
            Node::Group(inner) => tasks.push(Task::Eval(inner, scope)),
            Node::Prefix(Prefix::Plus, inner) => {
                tasks.push(Task::Read(scope));
                tasks.push(Task::Eval(inner, scope));
            }
            Node::Prefix(Prefix::Minus, inner) => {
                tasks.push(Task::Negate(scope));
                tasks.push(Task::Eval(inner, scope));
            }
            Node::Percent(inner) => {
                tasks.push(Task::Percent(scope));
                tasks.push(Task::Eval(inner, scope));
            }
            Node::List(items) => {
                tasks.push(Task::List(items.len()));
                tasks.extend(items.iter().rev().map(|item| Task::Eval(item, scope)));
            }
            Node::Array(rows) => {
                let columns = rows.first().map_or(0, Vec::len);
                tasks.push(Task::Array(rows.len(), columns));
                for row in rows.iter().rev() {
                    tasks.extend(row.iter().rev().map(|element| Task::Eval(element, scope)));
                }
            }
            Node::Chain(first, _) => {
                tasks.push(Task::Chain { node, i: 0, scope });
                tasks.push(Task::Eval(first, scope));
            }
            Node::Call(id, args) => {
                let eval = &self.scopes[scope];
                // A call whose id the table lacks is `#REF!`, as its text
                // is (gate 5).
                let Some(entry) = eval.functions.entry(*id) else {
                    let error = Value::error_at(ErrorKind::Ref, eval.ctx.at);
                    self.values.push((error).into());
                    return Ok(());
                };
                if entry.definition.body.is_none() {
                    return Err(EngineError::NotBuilt("this function's code (R59)"));
                }
                if !args.is_empty() && &*entry.name == "IF" {
                    tasks.push(Task::If { id: *id, node, scope });
                    tasks.push(Task::Eval(&args[0], scope));
                } else {
                    tasks.push(Task::Call {
                        id: *id,
                        node,
                        values: vec![None; args.len()],
                        pending: None,
                        scope,
                    });
                }
            }
            Node::Let(..) => {
                // A LET's names live in a scope of their own.
                let inner = self.scopes[scope].same();
                self.scopes.push(inner);
                let inner = self.scopes.len() - 1;
                tasks.push(Task::Leave(inner));
                tasks.push(Task::Let {
                    node,
                    done: 0,
                    pending: false,
                    scope: inner,
                });
            }
            Node::Lambda(lambda) => {
                self.found(lambda);
                let value = self.scopes[scope].lambda_value(lambda);
                self.values.push((value).into());
            }
            Node::Invoke(callee, args) => match self.scopes[scope].callee_direct(callee) {
                Some(Value::Function(function)) => tasks.push(Task::Invoke {
                    node,
                    function: Some(function),
                    given: Vec::with_capacity(args.len()),
                    pending: false,
                    scope,
                }),
                Some(other) => self.values.push(other.into()),
                None => {
                    tasks.push(Task::Invoke {
                        node,
                        function: None,
                        given: Vec::with_capacity(args.len()),
                        pending: false,
                        scope,
                    });
                    tasks.push(Task::Eval(callee, scope));
                }
            },
            leaf => match if self.keeps_references {
                self.scopes[scope].answer(leaf)
            } else {
                self.scopes[scope].leaf(leaf).map(|value| value.map(EvalAnswer::Value))
            } {
                Some(value) => self.values.push(value?),
                None => return Err(EngineError::InvalidFormula),
            },
        }
        Ok(())
    }

    /// A built-in call: its eager arguments, then its code.
    fn call(
        &mut self,
        id: FunctionId,
        node: &'t Node,
        mut values: Vec<Option<EvalAnswer>>,
        pending: Option<usize>,
        scope: usize,
    ) -> Result<(), EngineError> {
        let args = call_args(node);
        if let Some(index) = pending {
            values[index] = Some(self.pop());
        }
        let eval = &self.scopes[scope];
        let entry = eval.functions.entry(id).ok_or(EngineError::InvalidFormula)?;
        for index in 0..args.len() {
            if values[index].is_some() || !eager(entry, index, &args[index]) {
                continue;
            }
            match eval.leaf(&args[index]) {
                Some(value) => values[index] = Some(value?.into()),
                None => {
                    self.tasks.push(Task::Call {
                        id,
                        node,
                        values,
                        pending: Some(index),
                        scope,
                    });
                    self.tasks.push(Task::Eval(&args[index], scope));
                    return Ok(());
                }
            }
        }
        match ran(eval, entry, args, values, &self.random)? {
            Ran::Value(value) => self.values.push(value),
            Ran::Need(index, values) => {
                self.tasks.push(Task::Call {
                    id,
                    node,
                    values,
                    pending: Some(index),
                    scope,
                });
                self.tasks.push(Task::Eval(&args[index], scope));
            }
            Ran::Drive(drive) => self.tasks.push(Task::Drive {
                drive,
                scope,
                waiting: false,
            }),
        }
        Ok(())
    }

    /// R181: a function value called with values: a LAMBDA's body goes on
    /// the stack; a built-in runs on them.
    fn apply(&mut self, function: &Function, given: Bound, scope: usize) -> Result<(), EngineError> {
        let eval = &self.scopes[scope];
        match &function.callable {
            Callable::Builtin(id) => {
                if let Some(wrong) = eval.builtin_count(*id, given.len()) {
                    self.values.push((wrong).into());
                    return Ok(());
                }
                let Some(entry) = eval.functions.entry(*id) else {
                    self.values.push((Value::error_at(ErrorKind::Ref, eval.ctx.at)).into());
                    return Ok(());
                };
                // What was written stands for each value: left out or not.
                let nodes: Vec<Node> = given
                    .iter()
                    .map(|(_, omitted)| if *omitted { Node::Omitted } else { Node::Boolean(false) })
                    .collect();
                let values = given.into_iter().map(|(value, _)| Some(value)).collect();
                match ran(eval, entry, &nodes, values, &self.random)? {
                    Ran::Value(value) => self.values.push(value),
                    Ran::Drive(drive) => self.tasks.push(Task::Drive {
                        drive,
                        scope,
                        waiting: false,
                    }),
                    // Every value is given, so its code needs none.
                    Ran::Need(..) => return Err(EngineError::InvalidFormula),
                }
            }
            Callable::Lambda {
                lambda,
                env,
                origin,
                own,
            } => {
                let body = self.body(lambda)?;
                match self.scopes[scope].prepare(body, env, *origin, *own, given) {
                    Err(answer) => self.values.push(answer.into()),
                    Ok(inner) => {
                        self.scopes.push(inner);
                        let at = self.scopes.len() - 1;
                        self.tasks.push(Task::Leave(at));
                        self.tasks.push(Task::Eval(&body.body, at));
                    }
                }
            }
        }
        Ok(())
    }

    /// A LAMBDA met in a tree the run borrows.
    fn found(&mut self, lambda: &'t Shared<Lambda>) {
        let key = Shared::as_ptr(lambda) as usize;
        if !self.bodies.iter().any(|(at, _)| *at == key) {
            self.bodies.push((key, &**lambda));
        }
    }

    /// The body of a function value's LAMBDA: borrowed from a tree this
    /// run met it in, or from the Names' LAMBDAs `run` holds.
    fn body(&mut self, lambda: &Shared<Lambda>) -> Result<&'t Lambda, EngineError> {
        let key = Shared::as_ptr(lambda) as usize;
        if let Some((_, body)) = self.bodies.iter().rev().find(|(at, _)| *at == key) {
            return Ok(body);
        }
        let held: &'t [Shared<Lambda>] = self.held;
        match held.iter().find(|kept| Shared::ptr_eq(kept, lambda)) {
            Some(kept) => {
                self.bodies.push((key, &**kept));
                Ok(&**kept)
            }
            // Stop: `run` holds it and starts again.
            None => {
                self.missing = Some(lambda.clone());
                Err(STARTS_AGAIN)
            }
        }
    }
}

/// The arguments of the call a task names.
fn call_args(node: &Node) -> &[Node] {
    match node {
        Node::Call(_, args) | Node::Invoke(_, args) | Node::UnknownCall(_, args) => args,
        _ => &[],
    }
}

/// The operands after the first of the chain a task names.
fn chain_rest(node: &Node) -> &[(Infix, Node)] {
    match node {
        Node::Chain(_, rest) => rest,
        _ => &[],
    }
}

/// How a run stops to start again (`Machine::body`); never seen outside.
const STARTS_AGAIN: EngineError = EngineError::NotBuilt("a run that starts again");

/// Whether the machine works an argument out before the code runs: an eager
/// value, or something other than a reference where a reference goes (the
/// code reads its value with `Call::each`).
fn eager(entry: &FunctionEntry, index: usize, node: &Node) -> bool {
    let param = entry.param(index);
    param.timing == Timing::Eager
        && (param.takes == Takes::Value || (param.takes == Takes::Reference && !is_reference(node)))
}

fn is_reference(node: &Node) -> bool {
    let mut node = node;
    while let Node::Group(inner) = node {
        node = inner;
    }
    matches!(node, Node::Reference(_) | Node::Local(..))
}

/// Runs a built-in's code once.
fn ran(
    eval: &Evaluator<'_>,
    entry: &FunctionEntry,
    args: &[Node],
    values: Vec<Option<EvalAnswer>>,
    random: &std::cell::Cell<u64>,
) -> Result<Ran, EngineError> {
    let Some(body) = entry.definition.body else {
        return Err(EngineError::NotBuilt("this function's code (R59)"));
    };
    let before = random.get();
    let mut call = Call::new(eval, entry, args, values, random);
    let result = body(&mut call);
    if let Some(index) = call.need {
        random.set(before);
        return Ok(Ran::Need(index, std::mem::take(&mut call.values)));
    }
    let value = result?;
    Ok(match call.drive.take() {
        Some(drive) => Ran::Drive(drive),
        None => Ran::Value(match call.returned {
            Some(place) => EvalAnswer::reference(place),
            None => value.into(),
        }),
    })
}
