//! R186: a formula paused between two steps of the machine, and
//! the meter that says when to stop.
//!
//! While the machine runs, its tasks borrow the formula's tree. A paused
//! formula can't keep those borrows: the document must stay free for the
//! questions answered between slices. So it keeps its tasks with each node
//! named by a `NodeSpot` (which tree, which node in that tree's order), its
//! scopes as plain data, and its values, all owned. It resumes over the same
//! tree, since anything that changes the document cancels a paused run.

use std::collections::{HashMap, HashSet};

use crate::document::BlockId;
use crate::error::EngineError;
use crate::eval::Evaluator;
use crate::eval_local::Env;
use crate::eval_machine::{Machine, Spare, Task};
use crate::formula::{Lambda, Node};
use crate::shared::Shared;

/// Machine steps between two looks at the clock: reading it costs about
/// 150 ns in a browser worker, a step tens of ns (measured).
const EVERY: u32 = 4096;

/// What one formula counts as, in steps, between two looks at the clock.
const PER_FORMULA: u32 = 256;

/// Why the meter said stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    No,
    /// The slice is used up (R186).
    Slice,
    /// The formula being worked out passed the time guard (R187).
    Guard,
}

/// Counts the work of one slice and says when to stop (R186, R187).
#[derive(Debug)]
pub(crate) struct Meter {
    countdown: u32,
    /// Steps between two looks: `EVERY`, or 1 when tests count steps.
    every: u32,
    clock: Option<fn() -> f64>,
    /// The clock when last read; 0 without one.
    pub(crate) now: f64,
    slice_end: f64,
    /// When the formula being worked out passes the guard; infinite
    /// between formulas and for a formula told to keep going.
    pub(crate) guard_end: f64,
    /// Tests: how many more steps the slice may take, so a cut repeats.
    steps: Option<u64>,
    pub(crate) stop: Stop,
}

impl Meter {
    /// A meter that never says stop.
    pub(crate) fn endless() -> Meter {
        Meter {
            countdown: u32::MAX,
            every: u32::MAX,
            clock: None,
            now: 0.0,
            slice_end: f64::INFINITY,
            guard_end: f64::INFINITY,
            steps: None,
            stop: Stop::No,
        }
    }

    /// A slice of `slice` milliseconds (none: as long as the work takes),
    /// or of `steps` steps. Every slice takes at least one step.
    pub(crate) fn new(clock: Option<fn() -> f64>, slice: Option<f64>, steps: Option<u64>) -> Meter {
        let now = clock.map_or(0.0, |clock| clock());
        let every = if steps.is_some() { 1 } else { EVERY };
        Meter {
            countdown: every,
            every,
            clock,
            now,
            slice_end: match (clock, slice) {
                (Some(_), Some(millis)) => now + millis,
                _ => f64::INFINITY,
            },
            guard_end: f64::INFINITY,
            steps: steps.map(|steps| steps.max(1)),
            stop: Stop::No,
        }
    }

    /// Whether the clock is read at all (the guard needs it).
    pub(crate) fn timed(&self) -> bool {
        self.clock.is_some()
    }

    /// One machine step: true when the work stops before it.
    #[inline]
    pub(crate) fn tick(&mut self) -> bool {
        self.spend(PER_STEP)
    }

    /// One formula done: true when the slice ends here.
    pub(crate) fn formula_done(&mut self) -> bool {
        self.spend(PER_FORMULA)
    }

    #[inline]
    fn spend(&mut self, weight: u32) -> bool {
        if self.countdown > weight {
            self.countdown -= weight;
            return false;
        }
        self.countdown = self.every;
        self.read()
    }

    #[cold]
    fn read(&mut self) -> bool {
        if let Some(left) = &mut self.steps {
            if *left == 0 {
                self.stop = Stop::Slice;
                return true;
            }
            *left -= 1;
        }
        let Some(clock) = self.clock else { return false };
        self.now = clock();
        if self.now >= self.guard_end {
            self.stop = Stop::Guard;
            return true;
        }
        if self.now >= self.slice_end {
            self.stop = Stop::Slice;
            return true;
        }
        false
    }
}

const PER_STEP: u32 = 1;

/// Where a paused task's node is: which tree (0 is the formula's own, then
/// the LAMBDA bodies in the order `PausedTrees` meets them) and its place in that
/// tree's order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NodeSpot {
    tree: u32,
    node: u32,
}

/// A scope of a paused formula, without the borrows an `Evaluator` has.
pub(crate) struct KeptScope {
    env: Env,
    calls: u32,
    origin: (u32, u32),
    own: Option<BlockId>,
}

impl KeptScope {
    fn of(scope: Evaluator<'_>) -> KeptScope {
        KeptScope {
            env: scope.env,
            calls: scope.calls,
            origin: scope.ctx.origin,
            own: scope.ctx.own,
        }
    }
}

/// The machine's scopes, by index: a resumed formula's oldest ones kept as
/// plain data (`kept`, indexes from 0), the rest live. A task's scope is
/// made live before the task runs, so the live ones are all it reads.
pub(crate) struct Scopes<'a> {
    pub(crate) kept: Vec<KeptScope>,
    pub(crate) live: Vec<Evaluator<'a>>,
}

impl<'a> std::ops::Index<usize> for Scopes<'a> {
    type Output = Evaluator<'a>;
    #[inline]
    fn index(&self, at: usize) -> &Evaluator<'a> {
        &self.live[at - self.kept.len()]
    }
}

impl<'a> std::ops::IndexMut<usize> for Scopes<'a> {
    #[inline]
    fn index_mut(&mut self, at: usize) -> &mut Evaluator<'a> {
        let kept = self.kept.len();
        &mut self.live[at - kept]
    }
}

impl<'a> Scopes<'a> {
    #[inline]
    pub(crate) fn push(&mut self, scope: Evaluator<'a>) {
        self.live.push(scope);
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.kept.len() + self.live.len()
    }

    /// Drops scope `at` and every later one.
    pub(crate) fn truncate(&mut self, at: usize) {
        let kept = self.kept.len();
        if at >= kept {
            self.live.truncate(at - kept);
        } else {
            self.kept.truncate(at);
            self.live.clear();
        }
    }

    /// Makes scope `at` live, with some kept ones before it, at least as
    /// many as are live, so making scopes live costs no more than twice.
    fn wake(&mut self, at: usize, pattern: &Evaluator<'a>) {
        let kept = self.kept.len();
        if at >= kept {
            return;
        }
        let from = at.min(kept.saturating_sub(self.live.len().max(16)));
        let woken: Vec<Evaluator<'a>> = self
            .kept
            .drain(from..)
            .map(|scope| pattern.scoped(scope.env, scope.calls, scope.origin, scope.own))
            .collect();
        let live = std::mem::take(&mut self.live);
        self.live = woken;
        self.live.extend(live);
    }
}

/// A formula paused halfway, owning everything it needs (R186).
pub(crate) struct Halfway {
    random: u64,
    tasks: Vec<Task<NodeSpot>>,
    values: Vec<crate::eval_reference::EvalAnswer>,
    scopes: Vec<KeptScope>,
    /// The Names' LAMBDAs the run holds (`eval_machine::run`).
    pub(crate) held: Vec<Shared<Lambda>>,
}

impl std::fmt::Debug for Halfway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Halfway")
            .field("tasks", &self.tasks.len())
            .field("values", &self.values.len())
            .field("scopes", &self.scopes.len())
            .finish()
    }
}

/// Every tree a formula's tasks can name: its own, then each LAMBDA body
/// met in it or in the held Names' LAMBDAs, each with its nodes in order.
/// The same tree and held list give the same numbering every time.
struct PausedTrees<'t> {
    nodes: Vec<Vec<&'t Node>>,
    lambdas: Vec<&'t Shared<Lambda>>,
}

fn trees<'t>(tree: &'t Node, held: &'t [Shared<Lambda>]) -> PausedTrees<'t> {
    let mut roots: Vec<&'t Node> = vec![tree];
    let mut seen: HashSet<usize> = HashSet::new();
    for lambda in held {
        if seen.insert(Shared::as_ptr(lambda) as usize) {
            roots.push(&lambda.body);
        }
    }
    let mut found = PausedTrees {
        nodes: Vec::new(),
        lambdas: Vec::new(),
    };
    let mut next = 0;
    while next < roots.len() {
        let mut order = Vec::new();
        let mut stack = vec![roots[next]];
        while let Some(node) = stack.pop() {
            order.push(node);
            if let Node::Lambda(lambda) = node
                && seen.insert(Shared::as_ptr(lambda) as usize)
            {
                found.lambdas.push(lambda);
                roots.push(&lambda.body);
            }
            children(node, &mut stack);
        }
        found.nodes.push(order);
        next += 1;
    }
    found
}

/// A node's parts, in any fixed order. A LAMBDA's body is a tree of its own.
fn children<'t>(node: &'t Node, out: &mut Vec<&'t Node>) {
    match node {
        Node::Array(rows) => out.extend(rows.iter().flatten()),
        Node::List(items) | Node::Call(_, items) | Node::UnknownCall(_, items) => out.extend(items),
        Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => out.push(inner),
        Node::Chain(first, rest) => {
            out.push(first);
            out.extend(rest.iter().map(|(_, operand)| operand));
        }
        Node::Let(bindings, result) => {
            out.extend(bindings.iter().map(|(_, value)| value));
            out.push(result);
        }
        Node::Invoke(callee, args) => {
            out.push(callee);
            out.extend(args);
        }
        Node::Number(_)
        | Node::Text(_)
        | Node::Boolean(_)
        | Node::Error(_)
        | Node::Reference(_)
        | Node::Omitted
        | Node::Lambda(_)
        | Node::Local(..)
        | Node::Function(_) => {}
    }
}

fn address_of(node: &Node) -> usize {
    std::ptr::from_ref(node) as usize
}

impl<N> Task<N> {
    /// The node a task names, if it names one.
    fn node(&self) -> Option<&N> {
        match self {
            Task::Eval(node, _)
            | Task::Chain { node, .. }
            | Task::Call { node, .. }
            | Task::If { node, .. }
            | Task::Let { node, .. }
            | Task::Invoke { node, .. } => Some(node),
            Task::Negate(_)
            | Task::Read(_)
            | Task::Percent(_)
            | Task::List(_)
            | Task::Array(..)
            | Task::IfWhole
            | Task::Drive { .. }
            | Task::Leave(_) => None,
        }
    }

    /// The same task, naming its node another way.
    fn map<M>(self, to: impl FnOnce(N) -> M) -> Task<M> {
        match self {
            Task::Eval(node, scope) => Task::Eval(to(node), scope),
            Task::Negate(scope) => Task::Negate(scope),
            Task::Read(scope) => Task::Read(scope),
            Task::Percent(scope) => Task::Percent(scope),
            Task::List(count) => Task::List(count),
            Task::Array(rows, columns) => Task::Array(rows, columns),
            Task::Chain { node, i, scope } => Task::Chain {
                node: to(node),
                i,
                scope,
            },
            Task::Call {
                id,
                node,
                values,
                pending,
                scope,
            } => Task::Call {
                id,
                node: to(node),
                values,
                pending,
                scope,
            },
            Task::If { id, node, scope } => Task::If {
                id,
                node: to(node),
                scope,
            },
            Task::IfWhole => Task::IfWhole,
            Task::Let {
                node,
                done,
                pending,
                scope,
            } => Task::Let {
                node: to(node),
                done,
                pending,
                scope,
            },
            Task::Invoke {
                node,
                function,
                given,
                pending,
                scope,
            } => Task::Invoke {
                node: to(node),
                function,
                given,
                pending,
                scope,
            },
            Task::Drive { drive, scope, waiting } => Task::Drive { drive, scope, waiting },
            Task::Leave(scope) => Task::Leave(scope),
        }
    }
}

impl<N> Task<N> {
    /// The scope a task works in, if it has one.
    fn scope(&self) -> Option<usize> {
        match self {
            Task::Eval(_, scope)
            | Task::Negate(scope)
            | Task::Read(scope)
            | Task::Percent(scope)
            | Task::Chain { scope, .. }
            | Task::Call { scope, .. }
            | Task::If { scope, .. }
            | Task::Let { scope, .. }
            | Task::Invoke { scope, .. }
            | Task::Drive { scope, .. } => Some(*scope),
            Task::List(_) | Task::Array(..) | Task::IfWhole | Task::Leave(_) => None,
        }
    }
}

impl<'a, 't> Machine<'a, 't>
where
    'a: 't,
{
    /// The machine, stopped between two steps, as a formula that owns what
    /// it needs; the machine's stacks are left empty. Only what is live is
    /// turned into owned form: what stayed kept since the last pause stays
    /// as it is, so a pause costs what the slice did, not how deep the
    /// formula is. None, with the machine as it was, when a task names a
    /// node outside the trees (never expected): the caller then goes on to
    /// the end instead.
    pub(crate) fn pause(&mut self, tree: &'t Node, held: &'t [Shared<Lambda>]) -> Option<Halfway> {
        let trees = trees(tree, held);
        let mut spots: HashMap<usize, NodeSpot> = HashMap::new();
        for (t, order) in trees.nodes.iter().enumerate() {
            for (n, node) in order.iter().enumerate() {
                spots.insert(
                    address_of(node),
                    NodeSpot {
                        tree: t as u32,
                        node: n as u32,
                    },
                );
            }
        }
        let spot = |node: &&Node| spots.get(&address_of(node)).copied();
        if self
            .tasks
            .iter()
            .any(|task| task.node().is_some_and(|node| spot(node).is_none()))
        {
            return None;
        }
        let mut tasks = std::mem::take(&mut self.frozen);
        tasks.extend(
            self.tasks
                .drain(..)
                .map(|task| task.map(|node| spot(&node).unwrap_or(NodeSpot { tree: 0, node: 0 }))),
        );
        let mut scopes = std::mem::take(&mut self.scopes.kept);
        scopes.extend(self.scopes.live.drain(..).map(KeptScope::of));
        Some(Halfway {
            random: self.random.get(),
            tasks,
            values: std::mem::take(&mut self.values),
            scopes,
            held: Vec::new(),
        })
    }

    /// A paused formula back on the machine, over the same tree. Its tasks
    /// and scopes stay in owned form until the machine gets to them.
    pub(crate) fn resume(
        base: &Evaluator<'a>,
        tree: &'t Node,
        held: &'t [Shared<Lambda>],
        paused: Halfway,
        spare: Spare,
    ) -> Machine<'a, 't> {
        let trees = trees(tree, held);
        let mut machine = Machine::empty(held, spare);
        machine.random.set(paused.random);
        machine.keeps_references = base.preserves_references(tree);
        for lambda in &trees.lambdas {
            machine.know(lambda);
        }
        machine.scopes.kept = paused.scopes;
        machine.values = paused.values;
        machine.frozen = paused.tasks;
        machine.nodes = trees.nodes;
        machine.pattern = Some(base.same());
        machine
    }

    /// The next kept task, made live with its scope, on the task stack.
    /// False when none is left. A spot outside the trees (never expected:
    /// the tree is the one it was paused over) is an invalid formula.
    pub(crate) fn thaw(&mut self) -> Result<bool, EngineError> {
        let Some(task) = self.frozen.pop() else {
            return Ok(false);
        };
        let nodes = &self.nodes;
        if let Some(spot) = task.node()
            && nodes
                .get(spot.tree as usize)
                .and_then(|order| order.get(spot.node as usize))
                .is_none()
        {
            return Err(EngineError::InvalidFormula);
        }
        let task = task.map(|spot| nodes[spot.tree as usize][spot.node as usize]);
        if let (Some(scope), Some(pattern)) = (task.scope(), &self.pattern) {
            self.scopes.wake(scope, pattern);
        }
        self.tasks.push(task);
        Ok(true)
    }
}
