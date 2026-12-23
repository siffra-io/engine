//! R148: arguments a function only inspects. A reference written
//! as one is handed over as where it points, never as its value. It is filed
//! like any reference, so inserted lines, renames, Names and edits reach the
//! formula, but the calculation order doesn't count it as a read: `=ISREF(A1)`
//! in A1 is no loop.

use crate::address::{Address, Step};
use crate::document::Document;
use crate::eval::{Inspected, written_reference};
use crate::formula::{FormulaRef, Node, RangePart};
use crate::functions::Inspecting;
use crate::graph::{Dependent, Filing, Id, Lane, Rect};
use crate::reach::At;
use crate::read::{Context, Place};
use crate::value::Value;

/// Every reference in the tree, in reading order, each with whether it is
/// only inspected: written as an argument a function inspects.
pub(crate) fn references<'a>(node: &'a Node, inspecting: &Inspecting) -> Vec<(&'a FormulaRef, bool)> {
    let mut found = Vec::new();
    collect(node, inspecting, &mut found);
    found
}

fn collect<'a>(node: &'a Node, inspecting: &Inspecting, found: &mut Vec<(&'a FormulaRef, bool)>) {
    match node {
        Node::Reference(reference) => found.push((reference, false)),
        Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => collect(inner, inspecting, found),
        Node::Chain(first, rest) => {
            collect(first, inspecting, found);
            rest.iter().for_each(|(_, operand)| collect(operand, inspecting, found));
        }
        Node::Call(id, arguments) => {
            for (index, argument) in arguments.iter().enumerate() {
                match written_reference(argument) {
                    Some(reference) if inspecting.inspects(*id, index) => found.push((reference, true)),
                    _ => collect(argument, inspecting, found),
                }
            }
        }
        Node::UnknownCall(_, arguments) => arguments
            .iter()
            .for_each(|argument| collect(argument, inspecting, found)),
        Node::Let(bindings, result) => {
            bindings.iter().for_each(|(_, value)| collect(value, inspecting, found));
            collect(result, inspecting, found);
        }
        Node::Lambda(lambda) => collect(&lambda.body, inspecting, found),
        Node::Invoke(callee, arguments) => {
            collect(callee, inspecting, found);
            arguments
                .iter()
                .for_each(|argument| collect(argument, inspecting, found));
        }
        _ => {}
    }
}

/// Whether the tree inspects a reference anywhere.
pub(crate) fn inspects(node: &Node, inspecting: &Inspecting) -> bool {
    !inspecting.is_empty() && references(node, inspecting).iter().any(|(_, inspected)| *inspected)
}

impl Document {
    /// Readers affected by a calculated value, excluding address-only inspection.
    /// Stored edits still use the full graph, since they can change the metadata.
    pub(crate) fn value_readers(&self, at: &Address, out: &mut Vec<Id>) {
        out.clear();
        if let Some(graph) = &self.calc.value_graph {
            graph.dependents(at, out);
            self.value_ids(out);
            return;
        }
        self.calc.graph.dependents(at, out);
        if !self.calc.inspecting.is_empty() {
            self.retain_value_readers(&Filing::point(at.clone()), out);
        }
    }

    /// Append readers of calculated spill values, excluding address inspection.
    pub(crate) fn value_readers_in_area(&self, grid: &Address, area: &Rect, out: &mut Vec<Id>) {
        let mut found = Vec::new();
        if let Some(graph) = &self.calc.value_graph {
            graph.dependents_in_area(grid, area, &mut found);
            self.value_ids(&mut found);
            out.extend(found);
            return;
        }
        self.calc.graph.dependents_in_area(grid, area, &mut found);
        if !self.calc.inspecting.is_empty() {
            self.retain_value_readers(&Filing::range(grid.clone(), Lane::Cell, *area), &mut found);
        }
        out.extend(found);
    }

    pub(crate) fn retain_value_readers(&self, source: &Filing, out: &mut Vec<Id>) {
        out.retain(|id| match self.calc.graph.who(*id) {
            Some(Dependent::Formula(reader)) if self.calc.inspecting.contains(reader) => {
                self.reads_value(reader, source)
            }
            _ => true,
        });
    }

    /// R148: where a reference points, read without its value.
    pub(crate) fn inspect(&self, reference: &FormulaRef, ctx: Context<'_>) -> Inspected {
        let mut place = self.place(reference, ctx);
        if let Place::Untyped(address, steps, range) = place {
            place = self.retype(address, &steps, range);
        }
        self.inspect_place(place)
    }

    pub(crate) fn inspect_place(&self, place: Place) -> Inspected {
        match place {
            Place::Slot(address) => match self.reach(&address) {
                Ok(_) => Inspected::Slot {
                    formula: self.formula_at(&address).is_some(),
                },
                Err(_) => Inspected::NotReference,
            },
            Place::Range(container, part, area) => match self.reach(&container).and_then(|reached| reached.at()) {
                Ok(At::Value(value)) if crate::read_ranges::range_fits(value, &part, area) => Inspected::Range {
                    formula: self
                        .first_slot(container, part, area)
                        .is_some_and(|first| self.formula_at(&first).is_some()),
                },
                _ => Inspected::NotReference,
            },
            // `B3#` is a reference when B3 holds a formula, whatever it
            // answers (as Excel's ISREF does).
            Place::Spilled(address) if self.formula_at(&address).is_some() => Inspected::Range { formula: true },
            Place::Spilled(_) | Place::Gone(_) | Place::Vacant { .. } | Place::Untyped(..) => Inspected::NotReference,
        }
    }

    /// The first slot of a range: its top left.
    pub(crate) fn first_slot(&self, container: Address, part: RangePart, area: Rect) -> Option<Address> {
        let (row, column) = (area.rows.0, area.columns.0);
        let step = match part {
            RangePart::Cells { .. } => Step::Cell(row, column),
            RangePart::Elements(..) => Step::Element(row, column),
            RangePart::Rows(field, _) => Step::Field(field, row),
            RangePart::Fields(..) | RangePart::List(..) => {
                Step::Field(*self.fields_covered(&container, &part)?.first()?, row)
            }
            RangePart::Items(..) => match self.reach(&container).and_then(|reached| reached.at()) {
                Ok(At::Value(Value::Array(_))) => Step::Element(row, 0),
                _ => Step::Item(row),
            },
            RangePart::Spill => return None,
        };
        Some(container.then(step))
    }

    /// R148: whether the formula reads values covered by `source`.
    /// Erring towards yes keeps a real cycle.
    fn reads_value(&self, reader: &Address, source: &Filing) -> bool {
        if self.calc.dynamic.contains(reader) {
            return self
                .calc
                .dynamic_reads
                .get(reader)
                .is_some_and(|reads| reads.iter().any(|filing| filing.meets(source)));
        }
        let Some(formula) = self.formula_at(reader) else {
            return true;
        };
        self.filed(formula.tree(), Context::of(reader), false)
            .iter()
            .any(|filing| filing.meets(source))
    }
}
