//! R180, R181, R182: local names and function values, as evaluation sees
//! them. A LET name or a LAMBDA parameter is read from the frames the
//! evaluation holds; a function value is a LAMBDA with the frames around it,
//! or a built-in function. A function never leaves the formula that made it:
//! a result that is one, or holds one, reads `#CALC!` (R182).

use crate::document::BlockId;
use crate::error::EngineError;
use crate::eval::Evaluator;
use crate::eval_reference::EvalAnswer;
use crate::formula::{FormulaRef, Lambda, Node};
use crate::functions::FunctionId;
use crate::kinds::ErrorKind;
use crate::read::{Context, Place};
use crate::shared::Shared;
use crate::slot::Slot;
use crate::value::{Reason, Value};

/// Reason codes of this file (R141).
pub(crate) mod reasons {
    /// A formula's result is a function nobody called (R182).
    pub(crate) const UNCALLED_FUNCTION: &str = "uncalled_function";
    /// A call of something that isn't a function, with what it got (R181).
    pub(crate) const NOT_A_FUNCTION: &str = "not_a_function";
    /// A function called with too few or too many values: the count it
    /// takes at least, at most, and the count it got (R181).
    pub(crate) const WRONG_ARGUMENT_COUNT: &str = "wrong_argument_count";
    /// Functions calling each other deeper than the limit (R185), with how
    /// many calls deep they got.
    pub(crate) const TOO_DEEP: &str = "calls_too_deep";
}

/// The local names in scope at run time: a chain of frames, the innermost
/// first. Shared, so a function value keeps the ones it was made in.
pub(crate) type Env = Option<Shared<Frame>>;

/// One local name's value (R180).
#[derive(Debug)]
pub(crate) struct Frame {
    /// Its place among the names around it, as compiled.
    level: u32,
    value: EvalAnswer,
    /// A LAMBDA parameter the caller left out, or a LET value left empty:
    /// it reads as Empty, and ISOMITTED says TRUE.
    omitted: bool,
    up: Env,
}

/// A long chain of frames goes one by one, not by recursion, so a LAMBDA
/// that called itself deep on the machine's own stack doesn't run out of
/// the host's when its names go.
impl Drop for Frame {
    fn drop(&mut self) {
        let mut up = self.up.take();
        while let Some(frame) = up {
            match Shared::try_unwrap(frame) {
                Ok(mut frame) => up = frame.up.take(),
                Err(_) => break,
            }
        }
    }
}

/// R181: a function value. It lives only while its formula is worked out.
#[derive(Debug)]
pub struct Function {
    pub(crate) callable: Callable,
}

#[derive(Debug)]
pub(crate) enum Callable {
    /// A LAMBDA, with the local names around it (closures) and where its
    /// text was written: relative parts count from there (R55).
    Lambda {
        lambda: Shared<Lambda>,
        env: Env,
        origin: (u32, u32),
        own: Option<BlockId>,
    },
    /// A built-in function by its name (`BYROW(data, SUM)`).
    Builtin(FunctionId),
}

/// The values a call of a function value is given, each as `bind` reads it.
pub(crate) type Given = Vec<(Value, bool)>;
pub(crate) type Bound = Vec<(EvalAnswer, bool)>;

fn push(up: &Env, value: EvalAnswer, omitted: bool) -> Env {
    let level = up.as_ref().map_or(0, |frame| frame.level + 1);
    Some(Shared::new(Frame {
        level,
        value,
        omitted,
        up: up.clone(),
    }))
}

impl<'a> Evaluator<'a> {
    /// The same evaluation with other local names, one call deeper or not,
    /// measuring relative parts from `origin` in `own`.
    pub(crate) fn scoped(&self, env: Env, calls: u32, origin: (u32, u32), own: Option<BlockId>) -> Evaluator<'a> {
        Evaluator {
            doc: self.doc,
            functions: self.functions,
            ctx: Context {
                at: self.ctx.at,
                origin,
                own,
            },
            wants: self.wants,
            env,
            calls,
            spare: self.spare,
            regex: self.regex,
            reads: self.reads,
            reference_mode: self.reference_mode,
        }
    }

    fn frame(&self, level: u32) -> Option<&Frame> {
        let mut frame = self.env.as_deref();
        while let Some(here) = frame {
            if here.level == level {
                return Some(here);
            }
            frame = here.up.as_deref();
        }
        None
    }

    /// A local name's value.
    pub(crate) fn local(&self, level: u32) -> Result<Value, EngineError> {
        // A tree always names a frame it is inside; one that doesn't is a
        // bug, read as `#REF!`, like a call to an id the table lacks.
        self.dereference(self.local_answer(level))
    }

    pub(crate) fn local_answer(&self, level: u32) -> EvalAnswer {
        self.frame(level).map_or_else(
            || Value::error_at(ErrorKind::Ref, self.ctx.at).into(),
            |f| f.value.clone(),
        )
    }

    /// Whether a node is a local name its caller left out (R180): written
    /// straight in, in parentheses or not.
    pub(crate) fn omitted_local(&self, node: &Node) -> bool {
        let mut node = node;
        while let Node::Group(inner) = node {
            node = inner;
        }
        matches!(node, Node::Local(level, _) if self.frame(*level).is_some_and(|frame| frame.omitted))
    }

    /// R181: a LAMBDA written here, with the local names around it.
    pub(crate) fn lambda_value(&self, lambda: &Shared<Lambda>) -> Value {
        Value::Function(Shared::new(Function {
            callable: Callable::Lambda {
                lambda: lambda.clone(),
                env: self.env.clone(),
                origin: self.ctx.origin,
                own: self.ctx.own,
            },
        }))
    }

    pub(crate) fn builtin_value(id: FunctionId) -> Value {
        Value::Function(Shared::new(Function {
            callable: Callable::Builtin(id),
        }))
    }

    /// The callee's value. A reference to a slot holding a LAMBDA formula
    /// (a Name, R181) is that LAMBDA, measured from that slot: its stored
    /// result is only `#CALC!` (R182).
    pub(crate) fn callee_direct(&self, callee: &Node) -> Option<Value> {
        match callee {
            Node::Reference(reference) => self.stored_lambda(reference),
            _ => None,
        }
    }

    /// The function a reference's slot holds as its formula, if it is a LAMBDA.
    pub(crate) fn stored_lambda(&self, reference: &FormulaRef) -> Option<Value> {
        let Place::Slot(address) = self.doc.place(reference, self.ctx) else {
            return None;
        };
        let formula = self.doc.formula_at(&address)?;
        let lambda = lambda_of(formula.tree())?;
        let ctx = Context::of(&address);
        Some(Value::Function(Shared::new(Function {
            callable: Callable::Lambda {
                lambda: lambda.clone(),
                env: None,
                origin: ctx.origin,
                own: ctx.own,
            },
        })))
    }

    pub(crate) fn not_a_function(&self, got: &Value) -> Value {
        let reason = Reason::new(reasons::NOT_A_FUNCTION).received(got);
        let reason = match got {
            Value::Literal(_) => reason.with(got.clone()),
            _ => reason,
        };
        Value::error_because(ErrorKind::Value, self.ctx.at, reason)
    }

    fn wrong_count(&self, least: usize, most: Option<usize>, got: usize) -> Value {
        let count = |n: usize| Value::number(n as f64);
        let mut reason = Reason::new(reasons::WRONG_ARGUMENT_COUNT).with(count(least));
        if let Some(most) = most {
            reason = reason.with(count(most));
        }
        Value::error_because(ErrorKind::Value, self.ctx.at, reason.with(count(got)))
    }

    pub(crate) fn too_deep(&self) -> Value {
        let reason = Reason::new(reasons::TOO_DEEP).with(Value::number(f64::from(self.calls)));
        Value::error_because(ErrorKind::Num, self.ctx.at, reason)
    }

    /// R181, R185: a LAMBDA's call made ready: the scope its body is worked
    /// out in, its parameters bound, or the answer already (a wrong count,
    /// or calls too deep).
    pub(crate) fn prepare(
        &self,
        lambda: &Lambda,
        env: &Env,
        origin: (u32, u32),
        own: Option<BlockId>,
        given: Bound,
    ) -> Result<Evaluator<'a>, Value> {
        let params = &lambda.params;
        let least = params
            .iter()
            .rposition(|param| !param.optional)
            .map_or(0, |last| last + 1);
        if given.len() < least || given.len() > params.len() {
            return Err(self.wrong_count(least, Some(params.len()), given.len()));
        }
        // R185: too deep is `#NUM!`, saying how deep it got.
        if self.calls >= crate::eval_machine::MACHINE_CALLS {
            return Err(self.too_deep());
        }
        let mut frames = env.clone();
        let missing = params.len() - given.len();
        for (value, omitted) in given {
            frames = push(&frames, value, omitted);
        }
        for _ in 0..missing {
            frames = push(&frames, Value::Empty.into(), true);
        }
        Ok(self.scoped(frames, self.calls + 1, origin, own))
    }

    /// A built-in's argument counts, checked when it is called as a value:
    /// `#VALUE!` for a wrong count.
    pub(crate) fn builtin_count(&self, id: FunctionId, count: usize) -> Option<Value> {
        let entry = self.functions.entry(id)?;
        (count < entry.min || entry.max.is_some_and(|max| count > max))
            .then(|| self.wrong_count(entry.min, entry.max, count))
    }

    /// The same evaluation, for a machine's first scope.
    pub(crate) fn same(&self) -> Evaluator<'a> {
        self.scoped(self.env.clone(), self.calls, self.ctx.origin, self.ctx.own)
    }

    /// A LET name bound in this scope, for the machine.
    pub(crate) fn bind_local(&mut self, value: EvalAnswer, omitted: bool) {
        self.env = push(&self.env, value, omitted);
    }

    /// What `bind` gives without working anything out: left out, or None.
    pub(crate) fn bound_without_work(&self, node: &Node) -> Option<(EvalAnswer, bool)> {
        (matches!(node, Node::Omitted) || self.omitted_local(node)).then_some((Value::Empty.into(), true))
    }
}

/// The LAMBDA a formula's tree is, through parentheses.
pub(crate) fn lambda_of(tree: &Node) -> Option<&Shared<Lambda>> {
    let mut node = tree;
    while let Node::Group(inner) = node {
        node = inner;
    }
    match node {
        Node::Lambda(lambda) => Some(lambda),
        _ => None,
    }
}

/// Whether evaluating the tree can give a function value at all: only a
/// LAMBDA, a function's name or a call of a function value make one.
pub(crate) fn makes_functions(node: &Node) -> bool {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        match node {
            Node::Lambda(_) | Node::Function(_) | Node::Invoke(..) => return true,
            Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => stack.push(inner),
            Node::Chain(first, rest) => {
                stack.push(first);
                stack.extend(rest.iter().map(|(_, operand)| operand));
            }
            Node::Call(_, arguments) | Node::UnknownCall(_, arguments) => stack.extend(arguments.iter()),
            Node::Let(bindings, result) => {
                stack.extend(bindings.iter().map(|(_, value)| value));
                stack.push(result);
            }
            _ => {}
        }
    }
    false
}

/// R182: a function value never leaves its formula. One that is the result,
/// or is inside it, reads `#CALC!`: "this is a function; give it values".
pub(crate) fn uncalled(value: Value, at: &crate::address::Address) -> Value {
    let error = || Value::error_because(ErrorKind::Calc, at, Reason::new(reasons::UNCALLED_FUNCTION));
    match value {
        Value::Function(_) => error(),
        Value::List(list) if list.iter().any(holds_function) => {
            let mut clean = crate::list::List::new();
            for slot in list.iter() {
                let value = slot.value().cloned().unwrap_or_default();
                // The List was this long already, so a push can't fail.
                let _ = clean.push(Slot::new(uncalled(value, at)));
            }
            Value::from(clean)
        }
        Value::Array(array) if array.filled_cells().any(|(_, slot)| holds_function(slot)) => {
            let mut clean = (*array).clone();
            let cells: Vec<((usize, usize), Value)> = array
                .filled_cells()
                .filter(|(_, slot)| holds_function(slot))
                .map(|(at, slot)| (at, slot.value().cloned().unwrap_or_default()))
                .collect();
            for ((row, column), value) in cells {
                let _ = clean.set(row, column, Slot::new(uncalled(value, at)));
            }
            Value::from(clean)
        }
        other => other,
    }
}

fn holds_function(slot: &Slot) -> bool {
    match slot.value() {
        Some(Value::Function(_)) => true,
        Some(Value::List(list)) => list.iter().any(holds_function),
        Some(Value::Array(array)) => array.filled_cells().any(|(_, slot)| holds_function(slot)),
        _ => false,
    }
}

impl crate::eval::Call<'_, '_> {
    /// R181: the argument as a function value, for MAP and its kind: a
    /// LAMBDA, a local name or Name holding one, or a function's name. Any
    /// other value comes back as `Err` for the function to answer with
    /// (`#VALUE!`; an error passes through).
    pub fn function(&mut self, index: usize) -> Result<Result<Shared<Function>, Value>, EngineError> {
        let node = self.arguments.get(index).ok_or(EngineError::OutOfRange)?;
        if let Node::Reference(reference) = node
            && let Some(Value::Function(function)) = self.eval.stored_lambda(reference)
        {
            return Ok(Ok(function));
        }
        Ok(match self.value(index)? {
            Value::Function(function) => Ok(function),
            other => Err(other),
        })
    }

    /// R180: whether the argument is a LAMBDA parameter its caller left
    /// out, or a LET name left empty, written straight in (ISOMITTED).
    pub fn omitted_local(&self, index: usize) -> bool {
        self.arguments
            .get(index)
            .is_some_and(|node| self.eval.omitted_local(node))
    }
}

impl crate::eval::Call<'_, '_> {
    /// R181: whether a function value can be called with `count` values.
    pub fn accepts(&self, function: &Function, count: usize) -> bool {
        match &function.callable {
            Callable::Builtin(id) => self
                .eval
                .functions
                .entry(*id)
                .is_some_and(|entry| count >= entry.min && entry.max.is_none_or(|max| count <= max)),
            Callable::Lambda { lambda, .. } => {
                let least = lambda
                    .params
                    .iter()
                    .rposition(|param| !param.optional)
                    .map_or(0, |last| last + 1);
                count >= least && count <= lambda.params.len()
            }
        }
    }
}
