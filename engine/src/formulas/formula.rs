//! R55, R56: a compiled formula. A small tree whose references are numeric
//! addresses (R40); its text is never stored, only rebuilt (`formula_text.rs`).
//!
//! Trees are shared by pointer (R24), and a document keeps each tree once by
//! content, so a formula filled across many slots is stored once (R56). A
//! relative grid reference is an offset from the formula's slot, which is what
//! makes a filled formula the same in every slot.

use crate::address::KeyId;
use crate::document::BlockId;
use crate::functions::FunctionId;
use crate::kinds::ErrorKind;
use crate::names::NameId;
use crate::shared::{Shared, Text};
use crate::table::FieldId;

/// The stamp of a formula in no Grid: one just compiled, or read out of a
/// Grid as it reads now (`Formula::detached`).
pub(crate) const DETACHED: u32 = u32::MAX;

/// A compiled formula (R55): a pointer to a shared tree (R56). Cloning it
/// copies the pointer, never the tree.
///
/// In a Grid cell, `stamp` says how many of the Grid's line shifts the tree
/// already has (R42, `grid_lag.rs`): one written after a shift has it, one
/// that moved with its cell may not yet. Read a stored formula's tree
/// through `Document::current` or `Grid::current`, never straight from the
/// slot.
#[derive(Clone, Debug)]
pub struct Formula {
    tree: Shared<Node>,
    stamp: u32,
}

impl Formula {
    pub(crate) fn new(tree: Shared<Node>) -> Formula {
        Formula { tree, stamp: DETACHED }
    }

    /// The formula taken out of its Grid, as it reads now: written into a
    /// cell, it has every shift that cell's Grid has had.
    pub(crate) fn detached(self) -> Formula {
        self.stamped(DETACHED)
    }

    /// The Grid line shifts the tree has, counted from the Grid's first.
    pub(crate) fn stamp(&self) -> u32 {
        self.stamp
    }

    pub(crate) fn stamped(mut self, stamp: u32) -> Formula {
        self.stamp = stamp;
        self
    }

    /// The tree.
    pub fn tree(&self) -> &Node {
        &self.tree
    }

    /// True when two formulas point at the same stored tree (R56).
    pub fn same_tree(&self, other: &Formula) -> bool {
        Shared::ptr_eq(&self.tree, &other.tree)
    }
}

/// One node of a compiled formula (R55).
#[derive(Clone, Debug)]
pub enum Node {
    Number(f64),
    Text(Text),
    Boolean(bool),
    /// An error literal (R89).
    Error(ErrorKind),
    /// An array literal of constants, by rows (R55).
    Array(Vec<Vec<Node>>),
    /// A list literal of constants, `["Base", "Upside"]` (R151).
    List(Vec<Node>),
    Reference(FormulaRef),
    Prefix(Prefix, Box<Node>),
    /// Binary operators of one level, applied left to right: the first
    /// operand, then each operator with the operand after it. A long
    /// `1+1+…` is one flat chain, so no walk of the tree goes deep (gate 5).
    Chain(Box<Node>, Vec<(Infix, Node)>),
    /// The postfix `%`.
    Percent(Box<Node>),
    /// Parentheses, kept as typed.
    Group(Box<Node>),
    /// A call to a function in the table the compiler was given.
    Call(FunctionId, Vec<Node>),
    /// A call to a name the function table doesn't have. It gives `#NAME?`
    /// (step 6). The name is kept uppercase.
    UnknownCall(Text, Vec<Node>),
    /// An argument left empty (`TESTFN(1,,2)`).
    Omitted,
    /// R180: `LET(name, value, …, result)`. Each name with its value, in
    /// order, then the result. The names are kept as typed, for the text.
    Let(Vec<(Text, Node)>, Box<Node>),
    /// R180: `LAMBDA(x, [y], body)`, a function made in the formula. Shared,
    /// so a function value holds it without copying the tree.
    Lambda(Shared<Lambda>),
    /// R180: a LET name or a LAMBDA parameter, by its place among the local
    /// names around it (0 is the outermost), and as typed.
    Local(u32, Text),
    /// R181: a call of a function value: a LAMBDA written in place, a local
    /// name, a Name holding a LAMBDA, or anything that gives a function.
    Invoke(Box<Node>, Vec<Node>),
    /// R181: a built-in function's name without brackets, passed as a
    /// function (`BYROW(data, SUM)`).
    Function(FunctionId),
}

/// R180: a LAMBDA's parameters and body.
#[derive(Clone, Debug)]
pub struct Lambda {
    pub params: Vec<LambdaParam>,
    pub body: Node,
}

/// R180: one LAMBDA parameter, as typed; `[x]` is optional.
#[derive(Clone, Debug)]
pub struct LambdaParam {
    pub name: Text,
    pub optional: bool,
}

/// Unary operators (R55).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prefix {
    Minus,
    Plus,
}

/// Binary operators (R55).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Infix {
    Range,
    Power,
    Times,
    Divide,
    Add,
    Subtract,
    Join,
    Equal,
    NotEqual,
    Less,
    Greater,
    LessOrEqual,
    GreaterOrEqual,
}

impl Infix {
    pub const fn symbol(self) -> &'static str {
        match self {
            Infix::Range => ":",
            Infix::Power => "^",
            Infix::Times => "*",
            Infix::Divide => "/",
            Infix::Add => "+",
            Infix::Subtract => "-",
            Infix::Join => "&",
            Infix::Equal => "=",
            Infix::NotEqual => "<>",
            Infix::Less => "<",
            Infix::Greater => ">",
            Infix::LessOrEqual => "<=",
            Infix::GreaterOrEqual => ">=",
        }
    }

    /// Binding power, higher binds tighter (R55).
    pub(crate) const fn level(self) -> u8 {
        match self {
            Infix::Range => 7,
            Infix::Equal
            | Infix::NotEqual
            | Infix::Less
            | Infix::Greater
            | Infix::LessOrEqual
            | Infix::GreaterOrEqual => 1,
            Infix::Join => 2,
            Infix::Add | Infix::Subtract => 3,
            Infix::Times | Infix::Divide => 4,
            Infix::Power => 5,
        }
    }
}

/// A reference inside a formula (R55): where it starts, the steps into the
/// value, and for a range its last part. `deleted` marks a reference whose
/// Grid lines were all deleted (R42); it is kept as it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FormulaRef {
    pub target: Target,
    pub path: Vec<RefStep>,
    pub range: Option<RangePart>,
    pub deleted: bool,
}

/// Where a formula reference starts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A block, by stable id. Its Grid is its `data` (R41).
    Block(BlockId),
    /// A named item, by stable id (R50).
    Name(NameId),
    /// The Grid of the block that holds the formula: a plain `B3` (R55).
    Own,
    /// The whole block that holds the formula: `this` (R137). Resolved when it
    /// is read, so a copied formula reads the block it was copied into.
    This,
    /// A name nothing held when the formula was compiled, as typed. The only
    /// reference held as text (R55).
    Unresolved(Text),
}

/// One step of a formula reference (R40, R55). `Position` and `FieldName` only
/// follow an unresolved name, whose value isn't known yet.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RefStep {
    Key(KeyId),
    /// An item of a List, from 0.
    Item(u32),
    /// An element of an Array, from 0: row, then column.
    Element(u32, u32),
    /// A cell of a Table: field id, then row from 0.
    Field(FieldId, u32),
    /// A cell of a Grid, with relative or absolute parts.
    Cell(CellRef),
    /// `[n]` or `[a:b]` after an unresolved name.
    Position(Bracket),
    /// `[Field]` after an unresolved name, until it binds.
    FieldName(Text),
    /// `[@Field]`: the field's cell on the row of the Table cell the formula
    /// sits in, or checks (R153).
    Here(FieldId),
    /// `[@Field]` in a rule or a look, or after an unresolved name: the
    /// Table isn't known until a cell is checked, so the field is kept by
    /// name (R153).
    HereName(Text),
    /// `PREVIOUS([@Field], n)` or `NEXT([@Field], n)`: the field's cell that
    /// many rows from the formula's own (R241).
    Neighbour(FieldId, Away),
    /// The same in a rule or a look, the field kept by name (R241).
    NeighbourName(Text, Away),
}

/// How far a neighbour stands from the formula's own row, 1 or more (R241).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Away {
    /// `PREVIOUS`.
    Up(u32),
    /// `NEXT`.
    Down(u32),
}

impl Away {
    /// The row this far from `row`: one below 0 is above the first row.
    pub(crate) fn from(self, row: u32) -> i64 {
        match self {
            Away::Up(by) => i64::from(row) - i64::from(by),
            Away::Down(by) => i64::from(row) + i64::from(by),
        }
    }

    /// As a formula writes it: `PREVIOUS([@Start])`, `NEXT([@Start], 12)`.
    pub(crate) fn text(self, here: &str) -> String {
        let (word, by) = match self {
            Away::Up(by) => ("PREVIOUS", by),
            Away::Down(by) => ("NEXT", by),
        };
        match by {
            1 => format!("{word}({here})"),
            by => format!("{word}({here}, {by})"),
        }
    }
}

/// `[n]` or `[a:b]`, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bracket {
    One(u32),
    Span(u32, u32),
}

/// A Grid cell in a formula: row, then column (R55).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellRef {
    pub row: Coord,
    pub column: Coord,
}

/// One part of a grid reference (R55). A relative part is an offset from the
/// formula's slot; an absolute one (`$`) a position from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Coord {
    Absolute(u32),
    Relative(i64),
}

impl Coord {
    /// The position this part points at from `origin`, if it is on the axis.
    pub fn resolve(self, origin: u32, limit: u32) -> Option<u32> {
        let position = match self {
            Coord::Absolute(position) => i64::from(position),
            Coord::Relative(offset) => i64::from(origin) + offset,
        };
        u32::try_from(position).ok().filter(|&position| position < limit)
    }

    /// The same kind of part, pointing at `position` from `origin`.
    pub fn at(self, position: u32, origin: u32) -> Coord {
        match self {
            Coord::Absolute(_) => Coord::Absolute(position),
            Coord::Relative(_) => Coord::Relative(i64::from(position) - i64::from(origin)),
        }
    }
}

/// The lines of a Grid range on one axis (R55).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extent {
    /// Every line: `B:B` covers every row.
    Whole,
    /// From one line to another, first one first.
    Lines(Coord, Coord),
}

/// The last part of a range reference (R55). Positions count from 0.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RangePart {
    /// Cells of a Grid: `B3:C5`, `B:B`, `3:3`.
    Cells { rows: Extent, columns: Extent },
    /// Items of a List, or rows of an Array: `Series[2:5]`.
    Items(u32, u32),
    /// A sub-rectangle of an Array: rows, then columns. One of the
    /// two is a span.
    Elements(Bracket, Bracket),
    /// Rows of a Table field: `Orders[Name][2:5]`, or every row,
    /// `Orders[Name]`.
    Rows(FieldId, Option<(u32, u32)>),
    /// Rows of several Table fields side by side, `Orders[Price:Qty]`,
    /// `Orders[Price:Qty][2:5]` or `Orders[Price:Qty][3]` (R235): the two
    /// end fields, by id, in either order. The range is the fields that
    /// stand between them in the Table now.
    Fields(FieldId, FieldId, Option<(u32, u32)>),
    /// Rows of the Table fields named, side by side in the written order,
    /// `Orders[Price,Qty]`, `Orders[Jan:Mar,Total][2:5]` (R236). Each piece
    /// is a field (the same id twice) or a range of fields by its two ends.
    List(crate::shared::Shared<Vec<(FieldId, FieldId)>>, Option<(u32, u32)>),
    /// A Grid cell's whole spill, `B3#`: the
    /// value the cell's spill holds, or `#REF!` when it doesn't spill.
    Spill,
}

impl Node {
    /// Every reference in the tree, in reading order.
    pub fn references(&self) -> Vec<&FormulaRef> {
        let mut found = Vec::new();
        self.collect(&mut found);
        found
    }

    fn collect<'a>(&'a self, found: &mut Vec<&'a FormulaRef>) {
        match self {
            Node::Reference(reference) => found.push(reference),
            Node::Prefix(_, inner) | Node::Percent(inner) | Node::Group(inner) => inner.collect(found),
            Node::Chain(first, rest) => {
                first.collect(found);
                rest.iter().for_each(|(_, operand)| operand.collect(found));
            }
            Node::Call(_, arguments) | Node::UnknownCall(_, arguments) => {
                arguments.iter().for_each(|argument| argument.collect(found));
            }
            Node::Let(bindings, result) => {
                bindings.iter().for_each(|(_, value)| value.collect(found));
                result.collect(found);
            }
            Node::Lambda(lambda) => lambda.body.collect(found),
            Node::Invoke(callee, arguments) => {
                callee.collect(found);
                arguments.iter().for_each(|argument| argument.collect(found));
            }
            _ => {}
        }
    }

    /// A copy of the tree with each reference changed by `change`. `None` from
    /// `change` keeps the reference. Answers `None` when nothing changed.
    pub(crate) fn map_references<E>(
        &self,
        change: &mut impl FnMut(&FormulaRef) -> Result<Option<FormulaRef>, E>,
    ) -> Result<Option<Node>, E> {
        let boxed = |node: Option<Node>| node.map(Box::new);
        Ok(match self {
            Node::Reference(reference) => change(reference)?.map(Node::Reference),
            Node::Prefix(op, inner) => boxed(inner.map_references(change)?).map(|inner| Node::Prefix(*op, inner)),
            Node::Percent(inner) => boxed(inner.map_references(change)?).map(Node::Percent),
            Node::Group(inner) => boxed(inner.map_references(change)?).map(Node::Group),
            Node::Chain(first, rest) => {
                let new_first = first.map_references(change)?;
                let operands: Vec<Node> = rest.iter().map(|(_, operand)| operand.clone()).collect();
                let new_rest = map_all(&operands, change)?;
                if new_first.is_none() && new_rest.is_none() {
                    None
                } else {
                    let first = new_first.map_or_else(|| first.clone(), Box::new);
                    let operands = new_rest.unwrap_or(operands);
                    let rest = rest.iter().map(|(op, _)| *op).zip(operands).collect();
                    Some(Node::Chain(first, rest))
                }
            }
            Node::Call(id, arguments) => map_all(arguments, change)?.map(|arguments| Node::Call(*id, arguments)),
            Node::UnknownCall(name, arguments) => {
                map_all(arguments, change)?.map(|arguments| Node::UnknownCall(name.clone(), arguments))
            }
            Node::Let(bindings, result) => {
                let values: Vec<Node> = bindings.iter().map(|(_, value)| value.clone()).collect();
                let new_values = map_all(&values, change)?;
                let new_result = result.map_references(change)?;
                if new_values.is_none() && new_result.is_none() {
                    None
                } else {
                    let names = bindings.iter().map(|(name, _)| name.clone());
                    let bindings = names.zip(new_values.unwrap_or(values)).collect();
                    let result = new_result.map_or_else(|| result.clone(), Box::new);
                    Some(Node::Let(bindings, result))
                }
            }
            Node::Lambda(lambda) => lambda.body.map_references(change)?.map(|body| {
                Node::Lambda(Shared::new(Lambda {
                    params: lambda.params.clone(),
                    body,
                }))
            }),
            Node::Invoke(callee, arguments) => {
                let new_callee = callee.map_references(change)?;
                let new_arguments = map_all(arguments, change)?;
                if new_callee.is_none() && new_arguments.is_none() {
                    None
                } else {
                    let callee = new_callee.map_or_else(|| callee.clone(), Box::new);
                    Some(Node::Invoke(callee, new_arguments.unwrap_or_else(|| arguments.clone())))
                }
            }
            _ => None,
        })
    }

    /// The tree's content as bytes: two trees are the same formula when their
    /// bytes are equal (R56). Numbers compare by their bits.
    pub(crate) fn key(&self, out: &mut Vec<u8>) {
        self.key_with(out, false);
    }

    /// R196: the content of the tree a file keeps: a deleted reference is
    /// saved as `#REF!` (R199), so it keys as one.
    pub(crate) fn saved_key(&self, out: &mut Vec<u8>) {
        self.key_with(out, true);
    }

    fn key_with(&self, out: &mut Vec<u8>, saved: bool) {
        match self {
            Node::Number(number) => {
                out.push(b'n');
                out.extend(number.to_bits().to_le_bytes());
            }
            Node::Text(text) => {
                out.push(b't');
                write_text(out, text);
            }
            Node::Boolean(boolean) => out.extend([b'b', u8::from(*boolean)]),
            Node::Error(kind) => {
                out.push(b'e');
                write_text(out, kind.model_name());
            }
            Node::Array(rows) => {
                out.push(b'a');
                write_count(out, rows.len());
                for row in rows {
                    write_count(out, row.len());
                    row.iter().for_each(|node| node.key_with(out, saved));
                }
            }
            Node::List(items) => {
                out.push(b'l');
                write_count(out, items.len());
                items.iter().for_each(|node| node.key_with(out, saved));
            }
            Node::Reference(reference) if saved && reference.deleted => {
                out.push(b'e');
                write_text(out, ErrorKind::Ref.model_name());
            }
            Node::Reference(reference) => {
                out.push(b'r');
                // Debug output of a reference holds only ids, positions and
                // unresolved text, each with its own delimiters.
                write_text(out, &format!("{reference:?}"));
            }
            Node::Prefix(op, inner) => {
                out.extend([b'p', *op as u8]);
                inner.key_with(out, saved);
            }
            Node::Chain(first, rest) => {
                out.push(b'i');
                write_count(out, rest.len());
                first.key_with(out, saved);
                for (op, operand) in rest {
                    out.push(*op as u8);
                    operand.key_with(out, saved);
                }
            }
            Node::Percent(inner) => {
                out.push(b'%');
                inner.key_with(out, saved);
            }
            Node::Group(inner) => {
                out.push(b'(');
                inner.key_with(out, saved);
            }
            Node::Call(id, arguments) => {
                out.push(b'c');
                out.extend(id.0.to_le_bytes());
                write_count(out, arguments.len());
                arguments.iter().for_each(|argument| argument.key_with(out, saved));
            }
            Node::UnknownCall(name, arguments) => {
                out.push(b'u');
                write_text(out, name);
                write_count(out, arguments.len());
                arguments.iter().for_each(|argument| argument.key_with(out, saved));
            }
            Node::Omitted => out.push(b'o'),
            Node::Let(bindings, result) => {
                out.push(b'L');
                write_count(out, bindings.len());
                for (name, value) in bindings {
                    write_text(out, name);
                    value.key_with(out, saved);
                }
                result.key_with(out, saved);
            }
            Node::Lambda(lambda) => {
                out.push(b'f');
                write_count(out, lambda.params.len());
                for param in &lambda.params {
                    out.push(u8::from(param.optional));
                    write_text(out, &param.name);
                }
                lambda.body.key_with(out, saved);
            }
            Node::Local(level, name) => {
                out.push(b'v');
                out.extend(level.to_le_bytes());
                write_text(out, name);
            }
            Node::Invoke(callee, arguments) => {
                out.push(b'k');
                callee.key_with(out, saved);
                write_count(out, arguments.len());
                arguments.iter().for_each(|argument| argument.key_with(out, saved));
            }
            Node::Function(id) => {
                out.push(b'F');
                out.extend(id.0.to_le_bytes());
            }
        }
    }
}

fn map_all<E>(
    nodes: &[Node],
    change: &mut impl FnMut(&FormulaRef) -> Result<Option<FormulaRef>, E>,
) -> Result<Option<Vec<Node>>, E> {
    let mut changed: Vec<Option<Node>> = Vec::with_capacity(nodes.len());
    for node in nodes {
        changed.push(node.map_references(change)?);
    }
    if changed.iter().all(Option::is_none) {
        return Ok(None);
    }
    Ok(Some(
        changed
            .into_iter()
            .zip(nodes)
            .map(|(new, old)| new.unwrap_or_else(|| old.clone()))
            .collect(),
    ))
}

fn write_count(out: &mut Vec<u8>, count: usize) {
    out.extend((count as u64).to_le_bytes());
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    write_count(out, text.len());
    out.extend(text.as_bytes());
}
