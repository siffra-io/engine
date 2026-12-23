//! R209: value reads of reference-returning formulas, distinct from edit filing.
use crate::address::Address;
use crate::document::Document;
use crate::eval::Evaluator;
use crate::formula::{Infix, Node, RangePart};
use crate::functions::Functions;
use crate::graph::{Filing, Lane};
use crate::read::{Context, Place};
use std::cell::RefCell;

#[derive(Default)]
pub(crate) struct ReferenceReads {
    pub(crate) filings: Vec<Filing>,
    pub(crate) metadata: Vec<Filing>,
    metadata_seen: std::collections::HashSet<Filing>,
    seen: std::collections::HashSet<Filing>,
    pub(crate) blocked: bool,
}

impl ReferenceReads {
    pub(crate) fn add(&mut self, filing: Filing) {
        if self.seen.insert(filing.clone()) {
            self.filings.push(filing);
        }
    }
}

pub(crate) type Reads = RefCell<ReferenceReads>;

pub(crate) fn filing(place: &Place) -> Vec<Filing> {
    match place {
        Place::Slot(at) | Place::Spilled(at) | Place::Untyped(at, ..) => vec![Filing::point(at.clone())],
        Place::Range(at, part, area) => match part {
            RangePart::Cells { .. } | RangePart::Spill => vec![Filing::range(at.clone(), Lane::Cell, *area)],
            RangePart::Items(..) => vec![
                Filing::range(at.clone(), Lane::Item, *area),
                Filing::range(at.clone(), Lane::Element, *area),
            ],
            RangePart::Elements(..) => vec![Filing::range(at.clone(), Lane::Element, *area)],
            RangePart::Rows(..) | RangePart::Fields(..) | RangePart::List(..) => {
                vec![Filing::range(at.clone(), Lane::Field, *area)]
            }
        },
        Place::Vacant { at: Some(at), .. } => vec![Filing::point(at.clone())],
        Place::Gone(_) | Place::Vacant { at: None, .. } => vec![],
    }
}

pub(crate) fn dynamic(node: &Node, functions: &Functions) -> bool {
    match node {
        Node::Call(id, args) => {
            let entry = functions.entry(*id);
            entry.is_some_and(|e| {
                matches!(
                    &*e.name,
                    "INDEX"
                        | "TRIMRANGE"
                        | "ROW"
                        | "COLUMN"
                        | "ROWS"
                        | "COLUMNS"
                        | "FORMULATEXT"
                        | "AREAS"
                        | "SUBTOTAL"
                        | "AGGREGATE"
                )
            }) || args.iter().enumerate().any(|(i, n)| {
                entry.is_some_and(|e| e.param(i).takes == crate::functions::Takes::Inspect)
                    && crate::eval::written_reference(n).is_none()
                    && matches!(
                        n,
                        Node::Call(..)
                            | Node::Group(..)
                            | Node::Chain(..)
                            | Node::Local(..)
                            | Node::Let(..)
                            | Node::Invoke(..)
                    )
                    || dynamic(n, functions)
            }) || args.is_empty() && entry.is_some_and(|e| matches!(&*e.name, "ROW" | "COLUMN"))
        }
        Node::Chain(first, rest) => {
            rest.iter().any(|(op, _)| *op == Infix::Range)
                || dynamic(first, functions)
                || rest.iter().any(|(_, n)| dynamic(n, functions))
        }
        Node::Group(n) | Node::Prefix(_, n) | Node::Percent(n) => dynamic(n, functions),
        Node::Let(bindings, result) => {
            bindings.iter().any(|(_, node)| dynamic(node, functions)) || dynamic(result, functions)
        }
        Node::Lambda(l) => dynamic(&l.body, functions),
        Node::Function(id) => functions.entry(*id).is_some_and(|e| {
            matches!(
                &*e.name,
                "INDEX"
                    | "TRIMRANGE"
                    | "ROW"
                    | "COLUMN"
                    | "ROWS"
                    | "COLUMNS"
                    | "AREAS"
                    | "FORMULATEXT"
                    | "ISREF"
                    | "ISFORMULA"
                    | "SUBTOTAL"
                    | "AGGREGATE"
            )
        }),
        Node::Invoke(callee, arguments) => {
            dynamic(callee, functions) || arguments.iter().any(|node| dynamic(node, functions))
        }
        _ => false,
    }
}

impl Evaluator<'_> {
    pub(crate) fn track_metadata(&self, place: &Place) {
        if let Some(reads) = self.reads {
            let mut reads = reads.borrow_mut();
            for filing in filing(place) {
                if reads.metadata_seen.insert(filing.clone()) {
                    reads.metadata.push(filing);
                }
            }
        }
    }
    pub(crate) fn track(&self, place: &Place) {
        if let Some(reads) = self.reads {
            for filing in filing(place) {
                reads.borrow_mut().add(filing);
            }
        }
    }

    pub(crate) fn blocked(&self, place: &Place) -> bool {
        if let Some(reads) = self.reads
            && pending(self.doc, place)
        {
            reads.borrow_mut().blocked = true;
            true
        } else {
            false
        }
    }
}

impl Document {
    pub(crate) fn dynamic_reference_tree(&self, node: &Node, ctx: Context<'_>) -> bool {
        let Some(functions) = &self.calc.reference_functions else {
            return false;
        };
        if dynamic(node, functions) {
            return true;
        }
        let mut seen = std::collections::HashSet::new();
        let mut pending = Vec::new();
        let mut names = |node: &Node, ctx: Context<'_>| {
            for reference in node.references() {
                if !matches!(reference.target, crate::formula::Target::Name(_)) {
                    continue;
                }
                if let Place::Slot(at) = self.place(reference, ctx)
                    && seen.insert(at.clone())
                    && let Some(formula) = self.formula_at(&at)
                    && crate::eval_local::lambda_of(formula.tree()).is_some()
                {
                    pending.push((formula, at));
                }
            }
        };
        names(node, ctx);
        while let Some((formula, at)) = pending.pop() {
            if dynamic(formula.tree(), functions) {
                return true;
            }
            for reference in formula.tree().references() {
                if !matches!(reference.target, crate::formula::Target::Name(_)) {
                    continue;
                }
                if let Place::Slot(next) = self.place(reference, Context::of(&at))
                    && seen.insert(next.clone())
                    && let Some(formula) = self.formula_at(&next)
                    && crate::eval_local::lambda_of(formula.tree()).is_some()
                {
                    pending.push((formula, next));
                }
            }
        }
        false
    }

    /// A new read set changes ordering before this evaluation is published.
    pub(crate) fn record_reference_reads(&mut self, at: &Address, reads: Vec<Filing>, metadata: Vec<Filing>) {
        if self.calc.dynamic_reads.get(at) == Some(&reads) && self.calc.dynamic_metadata.get(at) == Some(&metadata) {
            return;
        }
        self.calc.dynamic_reads.insert(at.clone(), reads);
        self.calc.dynamic_metadata.insert(at.clone(), metadata);
        let who = crate::graph::Dependent::Formula(at.clone());
        self.refile_value_reader(who.clone());
        if let Some(id) = self.calc.graph.id(&who) {
            self.calc.marks.fresh.push(id);
            self.order();
            self.calc.marks.queue.push(id);
        }
    }

    /// Colons can cover cells between their endpoint sources. Keep that
    /// enclosing area filed for edits; actual value reads stay exact.
    pub(crate) fn reference_envelopes(&self, node: &Node, ctx: Context<'_>, out: &mut Vec<Filing>) {
        match node {
            Node::Chain(first, rest) => {
                if rest.iter().any(|(op, _)| *op == Infix::Range) {
                    let mut envelope: Option<(Address, crate::graph::Rect)> = None;
                    for reference in node.references() {
                        if let Some((at, area)) = crate::eval_reference::grid_area(&self.place(reference, ctx)) {
                            match &mut envelope {
                                Some((same, rect)) if *same == at => {
                                    rect.rows = (rect.rows.0.min(area.rows.0), rect.rows.1.max(area.rows.1));
                                    rect.columns =
                                        (rect.columns.0.min(area.columns.0), rect.columns.1.max(area.columns.1));
                                }
                                None => envelope = Some((at, area)),
                                _ => {}
                            }
                        }
                    }
                    if let Some((at, area)) = envelope {
                        out.push(Filing::range(at, Lane::Cell, area));
                    }
                }
                self.reference_envelopes(first, ctx, out);
                for (_, n) in rest {
                    self.reference_envelopes(n, ctx, out);
                }
            }
            Node::Call(_, args) | Node::UnknownCall(_, args) => {
                for n in args {
                    self.reference_envelopes(n, ctx, out);
                }
            }
            Node::Group(n) | Node::Prefix(_, n) | Node::Percent(n) => self.reference_envelopes(n, ctx, out),
            Node::Let(bindings, result) => {
                for (_, n) in bindings {
                    self.reference_envelopes(n, ctx, out);
                }
                self.reference_envelopes(result, ctx, out);
            }
            Node::Lambda(l) => self.reference_envelopes(&l.body, ctx, out),
            Node::Invoke(f, args) => {
                self.reference_envelopes(f, ctx, out);
                for n in args {
                    self.reference_envelopes(n, ctx, out);
                }
            }
            _ => {}
        }
    }
}

/// While discovering dependencies, a value that still waits must not choose
/// a reference using its previous result. Its edge is recorded first, and
/// evaluation resumes after the graph has put the source before the reader.
pub(crate) fn pending(doc: &Document, place: &Place) -> bool {
    if let Place::Slot(at) | Place::Spilled(at) = place {
        if let Some(id) = doc.calc.graph.id(&crate::graph::Dependent::Formula(at.clone())) {
            return doc.calc.marks.is_dirty(id);
        }
        // Only a formula inside the slot can change what it reads: a
        // validation check waiting there (R66) settles after every formula
        // and changes no value, so waiting for it would never end.
        return doc.calc.graph.filed_within(at).iter().any(|id| {
            doc.calc.marks.is_dirty(*id) && matches!(doc.calc.graph.who(*id), Some(crate::graph::Dependent::Formula(_)))
        });
    }
    if let Place::Range(container, RangePart::Cells { .. }, area) = place
        && let Ok(crate::read::Here::Value(crate::value::Value::Grid(grid))) = doc.walk(container)
    {
        for ((r, c), slot) in grid.range(area.rows.0..area.rows.1 + 1, area.columns.0..area.columns.1 + 1) {
            if matches!(slot.input, crate::slot::Input::Formula(_))
                && let Some(id) = doc.calc.graph.id(&crate::graph::Dependent::Formula(
                    container.clone().then(crate::address::Step::Cell(r, c)),
                ))
                && doc.calc.marks.is_dirty(id)
            {
                return true;
            }
        }
        return false;
    }
    let reads = filing(place);
    let container = match place {
        Place::Range(at, ..) | Place::Untyped(at, ..) => at,
        _ => return false,
    };
    doc.calc.graph.filed_within(container).iter().any(|id| {
        if !doc.calc.marks.is_dirty(*id) {return false;}
        matches!(doc.calc.graph.who(*id),Some(crate::graph::Dependent::Formula(at)) if reads.iter().any(|r|r.meets(&Filing::point(at.clone()))))
    })
}
