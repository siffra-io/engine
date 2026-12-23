//! R80, R82, R58, R135: filing readers in the dependency graph and marking
//! the readers of what an edit changed.

use crate::address::{Address, Root, Step};
use crate::calc_marks::Marks;
use crate::document::Document;
use crate::formula::Node;
use crate::functions::Functions;
use crate::graph::{Dependent, Filing, Graph, Id, Near, Neighbours, Source};
use crate::kinds::ErrorKind;
use crate::read::{Context, Place};
use std::collections::BTreeSet;

impl Document {
    /// Files every formula and check in the document and marks them all
    /// dirty. Results stay until recalculated, so they read stale meanwhile.
    pub(crate) fn rebuild(&mut self) {
        self.calc.volatile.clear();
        self.calc.inspecting.clear();
        self.calc.dynamic.clear();
        self.calc.dynamic_reads.clear();
        self.calc.dynamic_metadata.clear();
        let formulas = self.file_all();
        let marks = &mut self.calc.marks;
        for id in 0..self.calc.graph.capacity() as Id {
            if self.calc.graph.who(id).is_some() {
                marks.mark(id);
            }
        }
        self.calc.unflagged = formulas;
        self.order_all();
        self.calc.built = true;
    }

    /// Files every formula and check afresh, with nothing marked, and drops
    /// what is kept of readers no longer there. Answers the formula slots.
    pub(crate) fn file_all(&mut self) -> Vec<Address> {
        let calc = &mut self.calc;
        calc.graph = Graph::default();
        calc.marks = Marks::default();
        calc.unflagged.clear();
        let (formulas, checks) = self.readers_inside(None);
        let kept: BTreeSet<&Address> = formulas.iter().collect();
        self.calc.results.retain(|at, _| kept.contains(at));
        self.calc.volatile.retain(|at| kept.contains(at));
        self.calc.inspecting.retain(|at| kept.contains(at));
        self.calc.dynamic.retain(|at| kept.contains(at));
        // Spills stay drawn, stale, until their formulas recalculate.
        self.calc.spills.retain(|grid, spills| {
            spills.retain(|&(row, column), _| kept.contains(&grid.clone().then(Step::Cell(row, column))));
            !spills.is_empty()
        });
        let kept: BTreeSet<&Address> = checks.iter().collect();
        self.calc.checks.retain(|at, _| kept.contains(at));
        let mut readers = Vec::with_capacity(formulas.len() + checks.len());
        for at in &formulas {
            let Some(formula) = self.formula_at(at) else { continue };
            let filings = self.filings(formula.tree(), Context::of(at));
            if crate::inspect::inspects(formula.tree(), &self.calc.inspects) {
                self.calc.inspecting.insert(at.clone());
            }
            if self.dynamic_reference_tree(formula.tree(), Context::of(at)) {
                self.calc.dynamic.insert(at.clone());
                self.calc.inspecting.insert(at.clone());
            }
            readers.push((Dependent::Formula(at.clone()), Source::Formula(formula), filings));
        }
        for at in &checks {
            self.intern_openings_checked(at);
            let filings = self.check_filings(at);
            readers.push((Dependent::Check(at.clone()), Source::Check(filings.clone()), filings));
        }
        self.calc.graph.build(readers);
        self.rebuild_value_graph();
        self.calc.marks.grow(self.calc.graph.capacity());
        formulas
    }

    /// The graph no longer matches the document: the next `recalc` files and
    /// calculates everything (a line insert or delete moves slots, R42).
    pub(crate) fn invalidate(&mut self) {
        self.calc.built = false;
    }

    /// R80: after a slot at `at` changed, whatever it held, inside it too.
    /// Its old readers leave the graph, its new ones are filed, and the
    /// readers of what changed are marked. Their readers are marked only
    /// once their values change (`calc_run.rs`).
    pub(crate) fn edited(&mut self, at: &Address) {
        if !self.calc.built {
            return;
        }
        if self.return_moved(at) || self.lambda_moved(at) {
            self.invalidate();
            return;
        }
        for id in self.calc.graph.filed_within(at) {
            self.drop_reader(id);
        }
        let (formulas, checks) = self.readers_inside(Some(at));
        for formula in formulas {
            self.file_formula(formula);
        }
        for check in checks {
            self.file_check(check);
        }
        // R85: a spill blocked by this cell, or drawn over it, looks again.
        if let Some((Step::Cell(row, column), grid)) = at.path.split_last() {
            let grid = Address {
                root: at.root,
                path: grid.to_vec(),
            };
            let anchors: Vec<(u32, u32)> = self
                .calc
                .spills
                .get(&grid)
                .into_iter()
                .flat_map(|spills| spills.iter())
                .filter(|(anchor, spill)| **anchor != (*row, *column) && spill.area.contains(*row, *column))
                .map(|(anchor, _)| *anchor)
                .collect();
            for anchor in anchors {
                let anchor = grid.clone().then(Step::Cell(anchor.0, anchor.1));
                self.mark(Dependent::Formula(anchor));
            }
        }
        if matches!(at.path.last(), Some(Step::Cell(..))) && self.calc.value_graph.is_some() {
            let mut readers = Vec::new();
            self.value_readers(at, &mut readers);
            self.metadata_readers(at, &mut readers);
            self.mark_ids(&readers);
        } else {
            self.mark_readers(at);
        }
        // R209: FORMULATEXT prints names appearing inside the referenced
        // formula, not only the address passed to it. A block rename can
        // change that text without changing any formula tree or value.
        if let [Step::Key(key)] = at.path.as_slice()
            && self
                .keys
                .key(*key)
                .is_some_and(|name| crate::case::same(name, crate::document::NAME))
        {
            let readers: Vec<Id> = self
                .calc
                .inspecting
                .iter()
                .filter_map(|at| self.calc.graph.id(&Dependent::Formula(at.clone())))
                .collect();
            self.mark_ids(&readers);
        }
        self.touch_volatile();
    }

    /// R58: every volatile formula is dirty.
    pub(crate) fn touch_volatile(&mut self) {
        for at in self.calc.volatile.clone() {
            self.mark(Dependent::Formula(at));
        }
    }

    /// R156: a bare reference to a block is filed by what the block's
    /// `_return` reads now. True when this change moves that for a filed
    /// reader: the `_return` changed, or the property it names came or
    /// went. The graph is then filed again on the next recalculation, as
    /// for a Name.
    fn return_moved(&self, at: &Address) -> bool {
        let (Root::Block(block), [Step::Key(key)]) = (at.root, at.path.as_slice()) else {
            return false;
        };
        let Some(name) = self.keys.key(*key) else {
            return false;
        };
        let mut found = Vec::new();
        if crate::case::same(name, crate::document::RETURN) {
            self.calc.graph.dependents(at, &mut found);
            return !found.is_empty();
        }
        if !self.names_return(block, name) {
            return false;
        }
        // Filed whole while the property was missing, by it once there.
        let mut whole = Vec::new();
        self.calc.graph.readers_of_whole(&Address::block(block), &mut whole);
        if self.peek(at).is_some() {
            return !whole.is_empty();
        }
        self.calc.graph.dependents(at, &mut found);
        found.iter().any(|id| !whole.contains(id))
    }

    /// R182: the readers of a Name holding a LAMBDA were filed with what its
    /// body reads. When such a Name changes, or a Name starts holding one,
    /// and anything reads it, the graph is filed again on the next
    /// recalculation, as for a Name.
    fn lambda_moved(&self, at: &Address) -> bool {
        if !matches!(at.root, Root::Name(_)) || !at.path.is_empty() {
            return false;
        }
        let is_lambda = |formula: &crate::formula::Formula| crate::eval_local::lambda_of(formula.tree()).is_some();
        let was = self
            .calc
            .graph
            .id(&Dependent::Formula(at.clone()))
            .and_then(|id| match self.calc.graph.source(id) {
                Some(Source::Formula(formula)) => Some(is_lambda(formula)),
                _ => None,
            })
            .unwrap_or(false);
        let is = self.formula_at(at).is_some_and(|formula| is_lambda(&formula));
        if !was && !is {
            return false;
        }
        let mut found = Vec::new();
        self.calc.graph.dependents(at, &mut found);
        !found.is_empty()
    }

    fn drop_reader(&mut self, id: Id) {
        let filings = if self.calc.graph.grouped(id) {
            Vec::new()
        } else {
            self.filings_of(id)
        };
        let Some(who) = self.calc.graph.who(id).cloned() else {
            return;
        };
        self.unfile_value_reader(&who);
        // A cycle it was in is undone: what is left is ordered again.
        for member in self.calc.marks.forget(id) {
            self.calc.marks.fresh.push(member);
            self.calc.marks.mark(member);
        }
        self.calc.graph.unfile(id, &filings);
        match &who {
            Dependent::Formula(at) => {
                self.calc.results.remove(at);
                self.calc.volatile.remove(at);
                self.calc.inspecting.remove(at);
                self.calc.dynamic.remove(at);
                self.calc.dynamic_reads.remove(at);
                self.calc.dynamic_metadata.remove(at);
                self.unplace(at);
            }
            Dependent::Check(at) => {
                self.calc.checks.remove(at);
            }
        }
    }

    /// Takes every reader filed at or under `at` out of the graph, before
    /// what is there goes. A reader is unfiled by what its formula reads in
    /// the document as it is, so one that reads the thing going away has to
    /// leave while that is still there: afterwards its reference reads
    /// nothing, its filing stays behind under a freed id, and a later mark
    /// through it counts a reader that isn't there.
    pub(crate) fn drop_readers_within(&mut self, at: &Address) {
        if !self.calc.built {
            return;
        }
        for id in self.calc.graph.filed_within(at) {
            self.drop_reader(id);
        }
    }

    /// What a filed reader reads, from what it was filed with.
    pub(crate) fn filings_of(&self, id: Id) -> Vec<Filing> {
        match (self.calc.graph.source(id), self.calc.graph.who(id)) {
            (Some(Source::Formula(formula)), Some(who)) => {
                let formula = self.current(who.address(), formula);
                self.filings(formula.tree(), Context::of(who.address()))
            }
            (Some(Source::Check(filings)), _) => filings.clone(),
            _ => Vec::new(),
        }
    }

    /// Marks a reader dirty. Its readers are marked once its value changes.
    pub(crate) fn mark(&mut self, who: Dependent) {
        if let Some(id) = self.calc.graph.id(&who) {
            self.calc.marks.mark(id);
        }
    }

    /// Marks the readers of what changed at `at` (R45, R81).
    pub(crate) fn mark_readers(&mut self, at: &Address) {
        let mut found = Vec::new();
        self.calc.graph.dependents(at, &mut found);
        self.mark_ids(&found);
    }

    /// Marks these readers stale. R148: a calculated result changes values,
    /// not stored formula metadata, so a run marks its value readers only
    /// (`calc_run::settle_value`).
    pub(crate) fn mark_ids(&mut self, found: &[Id]) {
        let mut any = false;
        let mut broken = false;
        for &id in found {
            any |= self.calc.marks.mark(id);
            let Some(members) = self.calc.marks.cycle_of(id).map(<[Id]>::to_vec) else {
                continue;
            };
            if !members.iter().any(|member| {
                matches!(self.calc.graph.who(*member), Some(Dependent::Formula(at)) if self.calc.dynamic.contains(at))
            }) {
                continue;
            }
            let cycle = self.calc.marks.cycle[id as usize];
            self.calc.marks.undo_cycle(cycle);
            for member in members {
                if let Some(Dependent::Formula(at)) = self.calc.graph.who(member).cloned()
                    && self.calc.dynamic_reads.remove(&at).is_some()
                {
                    self.refile_value_reader(Dependent::Formula(at));
                }
                self.calc.marks.mark(member);
                self.calc.marks.fresh.push(member);
            }
            broken = true;
        }
        if any {
            self.calc.marks.partial = true;
        }
        if broken {
            self.order();
        }
    }
    /// Files a formula slot: under what each of its references reads (R80,
    /// R81), and its name when it waits for one (R55). It joins a group of
    /// formulas next to it that read in the same shape.
    fn file_formula(&mut self, at: Address) {
        let Some(formula) = self.formula_at(&at) else { return };
        let filings = self.filings(formula.tree(), Context::of(&at));
        if crate::inspect::inspects(formula.tree(), &self.calc.inspects) {
            self.calc.inspecting.insert(at.clone());
        }
        if self.dynamic_reference_tree(formula.tree(), Context::of(&at)) {
            self.calc.dynamic.insert(at.clone());
            self.calc.inspecting.insert(at.clone());
        }
        let who = Dependent::Formula(at.clone());
        let mut near: Neighbours = [None, None, None, None];
        if let Some(found) = self.calc.graph.near(&who) {
            for (slot, found) in near.iter_mut().zip(found) {
                if let Some((id, distance)) = found {
                    let filings = (!self.calc.graph.grouped(id)).then(|| self.filings_of(id));
                    *slot = Some(Near { id, distance, filings });
                }
            }
        }
        let id = self
            .calc
            .graph
            .file(who.clone(), Source::Formula(formula), filings, near);
        self.refile_value_reader(who);
        self.calc.marks.grow(self.calc.graph.capacity());
        self.calc.marks.mark(id);
        self.calc.marks.fresh.push(id);
        self.calc.unflagged.push(at);
    }

    /// The filings of a slot with a validation (R66): the slot, and what the
    /// validation's formulas read, measured from the slot.
    fn check_filings(&self, at: &Address) -> Vec<Filing> {
        let mut filings = vec![Filing::point(at.clone())];
        for formula in self.validation_formulas(at) {
            filings.extend(self.filings(formula.tree(), Context::of(at)));
        }
        filings
    }

    pub(crate) fn file_check(&mut self, at: Address) {
        self.intern_openings_checked(&at);
        let filings = self.check_filings(&at);
        let who = Dependent::Check(at);
        let id = self.calc.graph.file(
            who.clone(),
            Source::Check(filings.clone()),
            filings,
            [None, None, None, None],
        );
        self.refile_value_reader(who);
        self.calc.marks.grow(self.calc.graph.capacity());
        self.calc.marks.mark(id);
    }

    /// R146: the validation a slot is checked against may have changed
    /// (its line's did): its check is filed again, or dropped when none
    /// applies any more.
    pub(crate) fn recheck(&mut self, at: Address) {
        if !self.calc.built {
            return;
        }
        if let Some(id) = self.calc.graph.id(&Dependent::Check(at.clone())) {
            self.drop_reader(id);
        }
        if self.validation_at(&at).is_some() {
            self.file_check(at);
        }
    }

    /// Files a slot's validation check again, after its validation's
    /// formulas changed (gate 6).
    pub(crate) fn refile_check(&mut self, at: Address) {
        if let Some(id) = self.calc.graph.id(&Dependent::Check(at.clone())) {
            let filings = self.filings_of(id);
            self.calc.marks.forget(id);
            self.calc.graph.unfile(id, &filings);
        }
        self.file_check(at);
    }

    /// Where the references of a tree are filed.
    pub(crate) fn filings(&self, tree: &Node, ctx: Context<'_>) -> Vec<Filing> {
        self.filed(tree, ctx, true)
    }

    /// Where the references of a tree are filed, the references it only
    /// inspects (R148) among them or not.
    pub(crate) fn filed(&self, tree: &Node, ctx: Context<'_>, inspected: bool) -> Vec<Filing> {
        let mut seen = Vec::new();
        let filings = self.filed_seen(tree, ctx, inspected, &mut seen);
        // R182: a formula that is a LAMBDA reads nothing: its result is a
        // function, `#CALC!` in its slot, whatever its body reads. Its
        // callers file that instead. It still waits for the names its body
        // uses, so they bind when they come.
        if crate::eval_local::lambda_of(tree).is_some() {
            return filings
                .into_iter()
                .filter(|filing| matches!(filing, Filing::Name(_)))
                .collect();
        }
        filings
    }

    fn filed_seen(&self, tree: &Node, ctx: Context<'_>, inspected: bool, seen: &mut Vec<Address>) -> Vec<Filing> {
        let mut filings = Vec::new();
        self.reference_envelopes(tree, ctx, &mut filings);
        let references = crate::inspect::references(tree, &self.calc.inspects);
        for (reference, _) in references.into_iter().filter(|(_, only)| inspected || !only) {
            // Every named reference on the way: changing or removing one
            // changes the answer. A name holding a value of its own is filed
            // through the place read in it, below, so a formula inside that
            // value can read the rest of it.
            if let crate::formula::Target::Name(id) = reference.target {
                let mut id = id;
                for _ in 0..=self.names.len() {
                    match self.names.get(&id).map(|item| &item.content) {
                        Some(crate::names::Named::Reference(next)) => {
                            filings.push(Filing::point(Address::name(id)));
                            match next.target.root {
                                Root::Name(next) => id = next,
                                Root::Block(_) => break,
                            }
                        }
                        Some(crate::names::Named::Value(_)) => break,
                        None => {
                            filings.push(Filing::point(Address::name(id)));
                            break;
                        }
                    }
                }
            }
            // R156: a bare block is filed whole, as before `_return`: a
            // change to its `_return`, or to what that names, reaches it.
            if let Some(block) = self.bare_reference(reference, ctx.own) {
                let whole = Address::block(block);
                match (self.returned(block), self.keys.id(crate::document::RETURN)) {
                    (Some(key), Some(own)) => {
                        filings.push(Filing::point(whole.clone().then(Step::Key(own))));
                        filings.push(Filing::point(whole.then(Step::Key(key))));
                    }
                    _ => filings.push(Filing::point(whole)),
                }
                continue;
            }
            match self.place(reference, ctx) {
                Place::Slot(address) => {
                    // R182: a Name holding a LAMBDA is called with what its
                    // body reads, so the caller files that too, measured
                    // from the Name; once each, so one that calls itself
                    // ends.
                    if let crate::formula::Target::Name(_) = reference.target
                        && !seen.contains(&address)
                        && let Some(formula) = self.formula_at(&address)
                        && let Some(lambda) = crate::eval_local::lambda_of(formula.tree())
                    {
                        seen.push(address.clone());
                        let body = self.filed_seen(&lambda.body, Context::of(&address), inspected, seen);
                        filings.extend(body);
                    }
                    filings.push(Filing::point(address))
                }
                Place::Untyped(address, ..) | Place::Spilled(address) => filings.push(Filing::point(address)),
                Place::Range(container, part, area) => {
                    use crate::formula::RangePart;
                    use crate::graph::Lane;
                    match part {
                        RangePart::Cells { .. } | RangePart::Spill => {
                            filings.push(Filing::range(container, Lane::Cell, area))
                        }
                        RangePart::Elements(..) => filings.push(Filing::range(container, Lane::Element, area)),
                        RangePart::Rows(..) | RangePart::Fields(..) | RangePart::List(..) => {
                            filings.push(Filing::range(container, Lane::Field, area))
                        }
                        // `X[2:5]` is items of a List or rows of an Array:
                        // filed as both, so it hears either.
                        RangePart::Items(..) => {
                            filings.push(Filing::range(container.clone(), Lane::Item, area));
                            filings.push(Filing::range(container, Lane::Element, area));
                        }
                    }
                }
                Place::Gone(ErrorKind::Name) => {
                    if let crate::formula::Target::Unresolved(name) = &reference.target {
                        filings.push(Filing::Name(crate::case::fold(name)));
                    }
                }
                Place::Vacant { at, .. } => filings.extend(at.map(Filing::point)),
                Place::Gone(_) => {}
            }
        }
        filings
    }

    /// R58: formulas filed since the last look whose trees call a volatile
    /// function.
    pub(crate) fn flag_volatile(&mut self, functions: &Functions) {
        for at in std::mem::take(&mut self.calc.unflagged) {
            let Some(formula) = self.formula_at(&at) else { continue };
            let mut volatile = false;
            calls(formula.tree(), &mut |id| {
                volatile |= functions.entry(id).is_some_and(|entry| entry.definition.volatile);
            });
            volatile = volatile || shows_as_a_cell(formula.tree(), functions);
            if volatile {
                self.calc.volatile.insert(at);
            }
        }
    }
}

/// R238: whether the tree calls TEXT with no format. Such a call writes
/// its value in a cell's format, which is no input the graph files, so the
/// formula is worked out again on every recalculation, as a volatile one.
fn shows_as_a_cell(node: &Node, functions: &Functions) -> bool {
    let mut found = false;
    each_call(node, &mut |id, arguments| {
        found |= arguments.len() == 1 && functions.entry(id).is_some_and(|entry| &*entry.name == "TEXT");
    });
    found
}

/// Every call in a tree, with its arguments.
fn each_call(node: &Node, found: &mut dyn FnMut(crate::functions::FunctionId, &[Node])) {
    match node {
        Node::Call(id, arguments) => {
            found(*id, arguments);
            arguments.iter().for_each(|argument| each_call(argument, found));
        }
        Node::UnknownCall(_, arguments) => arguments.iter().for_each(|argument| each_call(argument, found)),
        Node::Let(bindings, result) => {
            bindings.iter().for_each(|(_, value)| each_call(value, found));
            each_call(result, found);
        }
        Node::Lambda(lambda) => each_call(&lambda.body, found),
        Node::Invoke(callee, arguments) => {
            each_call(callee, found);
            arguments.iter().for_each(|argument| each_call(argument, found));
        }
        Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => each_call(inner, found),
        Node::Chain(first, rest) => {
            each_call(first, found);
            rest.iter().for_each(|(_, operand)| each_call(operand, found));
        }
        _ => {}
    }
}

/// Every function a tree calls.
fn calls(node: &Node, found: &mut dyn FnMut(crate::functions::FunctionId)) {
    match node {
        Node::Call(id, arguments) => {
            found(*id);
            arguments.iter().for_each(|argument| calls(argument, found));
        }
        Node::UnknownCall(_, arguments) => arguments.iter().for_each(|argument| calls(argument, found)),
        // R181: a function's name passed as a value may be called.
        Node::Function(id) => found(*id),
        Node::Let(bindings, result) => {
            bindings.iter().for_each(|(_, value)| calls(value, found));
            calls(result, found);
        }
        Node::Lambda(lambda) => calls(&lambda.body, found),
        Node::Invoke(callee, arguments) => {
            calls(callee, found);
            arguments.iter().for_each(|argument| calls(argument, found));
        }
        Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => calls(inner, found),
        Node::Chain(first, rest) => {
            calls(first, found);
            rest.iter().for_each(|(_, operand)| calls(operand, found));
        }
        _ => {}
    }
}
