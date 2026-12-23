//! R102: a sealed record's formulas: references, ranges and compiled trees.

use crate::formula::{Away, Bracket, Coord, Extent, FormulaRef, Node, Prefix, RangePart, RefStep, Target};
use crate::wire::seal::{INFIXES, Sealer};

impl Sealer {
    fn coord(&mut self, coord: Coord) {
        match coord {
            Coord::Absolute(a) => {
                self.u8(0);
                self.u32(a);
            }
            Coord::Relative(o) => {
                self.u8(1);
                self.i64(o);
            }
        }
    }

    fn extent(&mut self, extent: Extent) {
        match extent {
            Extent::Whole => self.u8(0),
            Extent::Lines(a, b) => {
                self.u8(1);
                self.coord(a);
                self.coord(b);
            }
        }
    }

    /// How far a neighbour is (R241): 0 up or 1 down, then the rows.
    fn away(&mut self, away: Away) {
        let (down, by) = match away {
            Away::Up(by) => (false, by),
            Away::Down(by) => (true, by),
        };
        self.bool(down);
        self.u32(by);
    }

    fn bracket(&mut self, bracket: Bracket) {
        match bracket {
            Bracket::One(a) => {
                self.u8(0);
                self.u32(a);
            }
            Bracket::Span(a, b) => {
                self.u8(1);
                self.u32(a);
                self.u32(b);
            }
        }
    }

    pub(super) fn range(&mut self, part: &RangePart) {
        if let RangePart::List(pieces, span) = part {
            self.u8(6);
            self.u32(pieces.len() as u32);
            for (first, last) in pieces.iter() {
                self.u32(first.0);
                self.u32(last.0);
            }
            match *span {
                None => self.u8(0),
                Some((a, b)) => {
                    self.u8(1);
                    self.u32(a);
                    self.u32(b);
                }
            }
            return;
        }
        match *part {
            RangePart::Cells { rows, columns } => {
                self.u8(0);
                self.extent(rows);
                self.extent(columns);
            }
            RangePart::Items(a, b) => {
                self.u8(1);
                self.u32(a);
                self.u32(b);
            }
            RangePart::Elements(rows, columns) => {
                self.u8(2);
                self.bracket(rows);
                self.bracket(columns);
            }
            RangePart::Rows(field, span) => {
                self.u8(3);
                self.u32(field.0);
                match span {
                    None => self.u8(0),
                    Some((a, b)) => {
                        self.u8(1);
                        self.u32(a);
                        self.u32(b);
                    }
                }
            }
            RangePart::Spill => self.u8(4),
            RangePart::List(..) => {}
            RangePart::Fields(first, last, span) => {
                self.u8(5);
                self.u32(first.0);
                self.u32(last.0);
                match span {
                    None => self.u8(0),
                    Some((a, b)) => {
                        self.u8(1);
                        self.u32(a);
                        self.u32(b);
                    }
                }
            }
        }
    }

    fn formula_ref(&mut self, reference: &FormulaRef) {
        match &reference.target {
            Target::Block(id) => {
                self.u8(0);
                self.u64(id.0);
            }
            Target::Name(id) => {
                self.u8(1);
                self.u32(id.0);
            }
            Target::Own => self.u8(2),
            Target::This => self.u8(4),
            Target::Unresolved(name) => {
                self.u8(3);
                self.text(name);
            }
        }
        self.count(reference.path.len());
        for step in &reference.path {
            match step {
                RefStep::Key(id) => {
                    self.u8(0);
                    self.u32(id.0);
                }
                RefStep::Item(i) => {
                    self.u8(1);
                    self.u32(*i);
                }
                RefStep::Element(r, c) => {
                    self.u8(2);
                    self.u32(*r);
                    self.u32(*c);
                }
                RefStep::Field(f, r) => {
                    self.u8(3);
                    self.u32(f.0);
                    self.u32(*r);
                }
                RefStep::Cell(cell) => {
                    self.u8(4);
                    self.coord(cell.row);
                    self.coord(cell.column);
                }
                RefStep::Position(bracket) => {
                    self.u8(5);
                    self.bracket(*bracket);
                }
                RefStep::Here(f) => {
                    self.u8(7);
                    self.u32(f.0);
                }
                RefStep::HereName(name) => {
                    self.u8(8);
                    self.text(name);
                }
                RefStep::Neighbour(field, away) => {
                    self.u8(9);
                    self.u32(field.0);
                    self.away(*away);
                }
                RefStep::NeighbourName(name, away) => {
                    self.u8(10);
                    self.text(name);
                    self.away(*away);
                }
                RefStep::FieldName(name) => {
                    self.u8(6);
                    self.text(name);
                }
            }
        }
        self.option(reference.range.as_ref(), |w, part| w.range(part));
        self.bool(reference.deleted);
    }

    pub(super) fn node(&mut self, node: &Node) {
        match node {
            Node::Number(n) => {
                self.u8(0);
                self.f64(*n);
            }
            Node::Text(text) => {
                self.u8(1);
                self.text(text);
            }
            Node::Boolean(b) => {
                self.u8(2);
                self.bool(*b);
            }
            Node::Error(kind) => {
                self.u8(3);
                self.error_kind(*kind);
            }
            Node::Array(rows) => {
                self.u8(4);
                self.count(rows.len());
                for row in rows {
                    self.count(row.len());
                    for node in row {
                        self.node(node);
                    }
                }
            }
            Node::List(items) => {
                self.u8(13);
                self.count(items.len());
                for node in items {
                    self.node(node);
                }
            }
            Node::Reference(reference) => {
                self.u8(5);
                self.formula_ref(reference);
            }
            Node::Prefix(op, inner) => {
                self.u8(6);
                self.u8(match op {
                    Prefix::Minus => 0,
                    Prefix::Plus => 1,
                });
                self.node(inner);
            }
            Node::Chain(first, rest) => {
                self.u8(7);
                self.node(first);
                self.count(rest.len());
                for (op, operand) in rest {
                    self.u8(INFIXES.iter().position(|i| i == op).unwrap_or(0) as u8);
                    self.node(operand);
                }
            }
            Node::Percent(inner) => {
                self.u8(8);
                self.node(inner);
            }
            Node::Group(inner) => {
                self.u8(9);
                self.node(inner);
            }
            Node::Call(id, arguments) => {
                self.u8(10);
                self.u32(id.0);
                self.count(arguments.len());
                for argument in arguments {
                    self.node(argument);
                }
            }
            Node::UnknownCall(name, arguments) => {
                self.u8(11);
                self.text(name);
                self.count(arguments.len());
                for argument in arguments {
                    self.node(argument);
                }
            }
            Node::Omitted => self.u8(12),
            Node::Let(bindings, result) => {
                self.u8(14);
                self.count(bindings.len());
                for (name, value) in bindings {
                    self.text(name);
                    self.node(value);
                }
                self.node(result);
            }
            Node::Lambda(lambda) => {
                self.u8(15);
                self.count(lambda.params.len());
                for param in &lambda.params {
                    self.text(&param.name);
                    self.bool(param.optional);
                }
                self.node(&lambda.body);
            }
            Node::Local(level, name) => {
                self.u8(16);
                self.u32(*level);
                self.text(name);
            }
            Node::Invoke(callee, arguments) => {
                self.u8(17);
                self.node(callee);
                self.count(arguments.len());
                for argument in arguments {
                    self.node(argument);
                }
            }
            Node::Function(id) => {
                self.u8(18);
                self.u32(id.0);
            }
        }
    }
}
