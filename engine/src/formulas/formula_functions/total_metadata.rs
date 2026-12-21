//! R210: syntactic total calls, including compiled LET aliases, never bare names.
use crate::formula::{Formula, Node};
use crate::functions::{FunctionId, Functions};
use std::collections::HashMap;

/// The built-in each LET name or LAMBDA parameter in scope names, if known.
/// One stack for a whole walk: a scope pushes its names and pops them after.
type Locals = Vec<Option<FunctionId>>;

fn total(functions: &Functions, id: FunctionId) -> bool {
    functions
        .entry(id)
        .is_some_and(|entry| matches!(&*entry.name, "SUBTOTAL" | "AGGREGATE"))
}

enum TotalStep<'a> {
    Node(&'a Node),
    /// A LET value was walked: its built-in identity joins the scope.
    Bind(&'a Node),
    /// The scope opened at this depth ends.
    Close(usize),
}

enum TargetStep<'a> {
    Value(&'a Node),
    /// Takes the last resolved value as the next local.
    Bind,
    Close(usize),
}

/// Resolve only a syntactically known built-in identity. No values are read,
/// branches chosen, LAMBDAs run, or stored results inspected.
fn target(node: &Node, locals: &mut Locals) -> Option<FunctionId> {
    let mut tasks = vec![TargetStep::Value(node)];
    let mut values = Vec::new();
    while let Some(task) = tasks.pop() {
        match task {
            TargetStep::Value(node) => match node {
                Node::Function(id) => values.push(Some(*id)),
                Node::Local(level, _) => values.push(locals.get(*level as usize).copied().flatten()),
                Node::Group(inner) => tasks.push(TargetStep::Value(inner)),
                Node::Let(bindings, result) if !bindings.is_empty() => {
                    tasks.push(TargetStep::Close(locals.len()));
                    tasks.push(TargetStep::Value(result));
                    for (_, value) in bindings.iter().rev() {
                        tasks.push(TargetStep::Bind);
                        tasks.push(TargetStep::Value(value));
                    }
                }
                _ => values.push(None),
            },
            TargetStep::Bind => locals.push(values.pop().unwrap_or(None)),
            TargetStep::Close(depth) => locals.truncate(depth),
        }
    }
    values.pop().flatten()
}

pub(super) fn contains_total(node: &Node, functions: &Functions) -> bool {
    let mut locals = Locals::new();
    let mut steps = vec![TotalStep::Node(node)];
    while let Some(step) = steps.pop() {
        let node = match step {
            TotalStep::Node(node) => node,
            TotalStep::Bind(value) => {
                let id = target(value, &mut locals);
                locals.push(id);
                continue;
            }
            TotalStep::Close(depth) => {
                locals.truncate(depth);
                continue;
            }
        };
        match node {
            Node::Call(id, args) => {
                if total(functions, *id) {
                    return true;
                }
                steps.extend(args.iter().map(TotalStep::Node));
            }
            Node::UnknownCall(_, args) => steps.extend(args.iter().map(TotalStep::Node)),
            Node::Group(inner) | Node::Prefix(_, inner) | Node::Percent(inner) => steps.push(TotalStep::Node(inner)),
            Node::Chain(first, rest) => {
                steps.extend(rest.iter().map(|(_, node)| TotalStep::Node(node)));
                steps.push(TotalStep::Node(first));
            }
            Node::Let(bindings, result) => {
                // Each value sees the names before it; the result sees all.
                steps.push(TotalStep::Close(locals.len()));
                steps.push(TotalStep::Node(result));
                for (_, value) in bindings.iter().rev() {
                    steps.push(TotalStep::Bind(value));
                    steps.push(TotalStep::Node(value));
                }
            }
            Node::Lambda(lambda) => {
                steps.push(TotalStep::Close(locals.len()));
                locals.resize(locals.len() + lambda.params.len(), None);
                steps.push(TotalStep::Node(&lambda.body));
            }
            Node::Invoke(callee, args) => {
                if target(callee, &mut locals).is_some_and(|id| total(functions, id)) {
                    return true;
                }
                steps.extend(args.iter().map(TotalStep::Node));
                steps.push(TotalStep::Node(callee));
            }
            _ => {}
        }
    }
    false
}

/// Each tree classified once per call: a filled formula shares one tree
/// (R56). An entry keeps its tree alive, so its address is never reused.
#[derive(Default)]
pub(super) struct TotalTrees(HashMap<usize, (Formula, bool)>);

impl TotalTrees {
    pub(super) fn contains_total(&mut self, formula: &Formula, functions: &Functions) -> bool {
        self.0
            .entry(formula.tree() as *const Node as usize)
            .or_insert_with(|| (formula.clone(), contains_total(formula.tree(), functions)))
            .1
    }
}
