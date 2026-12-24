//! R41, R55: a formula's text, rebuilt from its tree. Tidy: no spaces but one
//! after each `,` between function arguments; names take their current
//! spelling; cell references, function names, TRUE, FALSE and errors are
//! uppercase. A broken reference is written `#REF!`.

use crate::address::{Address, Root, Step, column_letters};
use crate::document::{DATA, Document};
use crate::error::EngineError;
use crate::formula::{Bracket, CellRef, Coord, Extent, FormulaRef, Node, Prefix, RangePart, RefStep, Target};
use crate::functions::Functions;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::reach::{At, Reached};
use crate::value::Value;

/// The text of a reference that points at nothing any more.
pub(crate) const BROKEN: &str = "#REF!";

/// One reference's byte span in formula text: start, end, the reference.
pub(crate) type RefSpan = (usize, usize, FormulaRef);

/// Rebuilds one formula's text for the slot it sits in.
pub(crate) struct Printer<'a> {
    pub(crate) doc: &'a Document,
    pub(crate) functions: &'a Functions,
    /// Where relative grid parts are measured from.
    pub(crate) origin: (u32, u32),
    /// The block holding the formula, for a plain `B3`.
    pub(crate) own: Option<Root>,
    /// When set, each reference's byte span in the text, as it is written,
    /// for cell info (R112).
    pub(crate) spans: Option<&'a std::cell::RefCell<Vec<RefSpan>>>,
    /// R199: a reference to a block with no `_name` is written `#REF!`
    /// instead of answering `unnamed_block`, for the file.
    pub(crate) unnamed_broken: bool,
}

impl Printer<'_> {
    pub(crate) fn node(&self, node: &Node, out: &mut String) -> Result<(), EngineError> {
        match node {
            Node::Number(number) => out.push_str(&number_text(*number)),
            Node::Text(text) => {
                out.push('"');
                out.push_str(&text.replace('"', "\"\""));
                out.push('"');
            }
            Node::Boolean(true) => out.push_str("TRUE"),
            Node::Boolean(false) => out.push_str("FALSE"),
            Node::Error(kind) => out.push_str(kind.model_name()),
            Node::Array(rows) => {
                out.push('{');
                for (r, row) in rows.iter().enumerate() {
                    if r > 0 {
                        out.push(';');
                    }
                    for (e, element) in row.iter().enumerate() {
                        if e > 0 {
                            out.push(',');
                        }
                        self.node(element, out)?;
                    }
                }
                out.push('}');
            }
            Node::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    self.node(item, out)?;
                }
                out.push(']');
            }
            Node::Reference(reference) => {
                let start = out.len();
                out.push_str(&self.reference(reference)?);
                if let Some(spans) = self.spans {
                    spans.borrow_mut().push((start, out.len(), reference.clone()));
                }
            }
            Node::Prefix(op, inner) => {
                out.push(if *op == Prefix::Minus { '-' } else { '+' });
                self.node(inner, out)?;
            }
            Node::Chain(first, rest) => {
                self.node(first, out)?;
                for (op, operand) in rest {
                    out.push_str(op.symbol());
                    self.node(operand, out)?;
                }
            }
            Node::Percent(inner) => {
                self.node(inner, out)?;
                out.push('%');
            }
            Node::Group(inner) => {
                out.push('(');
                self.node(inner, out)?;
                out.push(')');
            }
            Node::Call(id, arguments) => {
                // A tree read with another table has ids this one lacks.
                // Its place is written `#REF!`, as a broken reference is (gate 5).
                let Some(entry) = self.functions.entry(*id) else {
                    out.push_str(BROKEN);
                    return Ok(());
                };
                out.push_str(&entry.name);
                self.arguments(arguments, out)?;
            }
            Node::UnknownCall(name, arguments) => {
                out.push_str(name);
                self.arguments(arguments, out)?;
            }
            Node::Omitted => {}
            Node::Let(bindings, result) => {
                out.push_str("LET(");
                for (name, value) in bindings {
                    out.push_str(name);
                    out.push_str(", ");
                    self.node(value, out)?;
                    out.push_str(", ");
                }
                self.node(result, out)?;
                out.push(')');
            }
            Node::Lambda(lambda) => {
                out.push_str("LAMBDA(");
                for param in &lambda.params {
                    if param.optional {
                        out.push('[');
                        out.push_str(&param.name);
                        out.push(']');
                    } else {
                        out.push_str(&param.name);
                    }
                    out.push_str(", ");
                }
                self.node(&lambda.body, out)?;
                out.push(')');
            }
            Node::Local(_, name) => out.push_str(name),
            Node::Invoke(callee, arguments) => {
                self.node(callee, out)?;
                self.arguments(arguments, out)?;
            }
            Node::Function(id) => match self.functions.entry(*id) {
                Some(entry) => out.push_str(&entry.name),
                None => out.push_str(BROKEN),
            },
        }
        Ok(())
    }

    fn arguments(&self, arguments: &[Node], out: &mut String) -> Result<(), EngineError> {
        out.push('(');
        for (index, argument) in arguments.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            self.node(argument, out)?;
        }
        out.push(')');
        Ok(())
    }

    /// R141: the A1 part of a reference (`A1`, `B2:C5`), as written, for an
    /// error's reason. `None` when it has none or it falls off the grid.
    pub(crate) fn grid_text(&self, reference: &FormulaRef) -> Option<String> {
        let cell = reference.path.iter().find_map(|step| match step {
            RefStep::Cell(cell) => Some(cell),
            _ => None,
        });
        match (cell, &reference.range) {
            (Some(cell), _) => self.cell(cell).map(|(text, _, _)| text),
            (None, Some(RangePart::Cells { rows, columns })) => self.area(*rows, *columns),
            _ => None,
        }
    }

    /// One reference's text (R41). Broken references are `#REF!`; a
    /// block with no `_name` answers `unnamed_block`.
    pub(crate) fn reference(&self, reference: &FormulaRef) -> Result<String, EngineError> {
        if reference.deleted {
            return Ok(BROKEN.to_string());
        }
        let mut text = String::new();
        // The address walked so far, to find keys' and fields' spellings.
        let mut address = match &reference.target {
            Target::Block(id) => {
                if self.doc.block(*id).is_none() {
                    return Ok(BROKEN.to_string());
                }
                match self.doc.block_name(*id) {
                    Some(name) => text.push_str(&quote_name(name)),
                    None if self.unnamed_broken => return Ok(BROKEN.to_string()),
                    None => return Err(EngineError::UnnamedBlock),
                }
                Some(Address::block(*id))
            }
            Target::Name(id) => {
                let Some(item) = self.doc.named_item(*id) else {
                    return Ok(BROKEN.to_string());
                };
                text.push_str(&quote_name(&item.name));
                Some(Address::name(*id))
            }
            // With no block, a validation's or a look's formula: the checked
            // cell's own block, whichever it is.
            Target::Own => match self.own {
                Some(Root::Block(own)) => {
                    let data = self.doc.keys().id(DATA);
                    data.map(|data| Address::block(own).then(Step::Key(data)))
                }
                _ => None,
            },
            // R137: always written `this`, whatever was typed.
            Target::This => {
                text.push_str("this");
                match self.own {
                    Some(Root::Block(own)) => Some(Address::block(own)),
                    _ => None,
                }
            }
            Target::Unresolved(name) => {
                text.push_str(&quote_name(name));
                None
            }
        };
        let own = matches!(reference.target, Target::Own);
        let path = &reference.path;
        for (index, step) in path.iter().enumerate() {
            // A step that no longer fits the value it steps into is written
            // `#REF!`; the stored steps stay, so undo restores it (gate 5).
            if self.misfit(address.as_ref(), step) {
                return Ok(BROKEN.to_string());
            }
            match step {
                RefStep::Key(id) => {
                    let short = matches!(reference.target, Target::Block(_) | Target::This)
                        && index == 0
                        && self.doc.keys().key(*id) == Some(DATA)
                        && match path.get(1) {
                            Some(next) => !matches!(next, RefStep::Key(_)),
                            None => reference.range.is_some(),
                        };
                    if !short {
                        text.push('.');
                        text.push_str(&self.spelling(address.as_ref(), *id));
                    }
                    address = address.map(|a| a.then(Step::Key(*id)));
                }
                RefStep::Item(item) => {
                    text.push_str(&format!("[{}]", u64::from(*item) + 1));
                    address = address.map(|a| a.then(Step::Item(*item)));
                }
                RefStep::Element(row, column) => {
                    text.push_str(&format!("[{}][{}]", u64::from(*row) + 1, u64::from(*column) + 1));
                    address = address.map(|a| a.then(Step::Element(*row, *column)));
                }
                RefStep::Field(field, row) => {
                    let Some(name) = self.field_name(address.as_ref(), *field) else {
                        return Ok(BROKEN.to_string());
                    };
                    text.push_str(&format!("[{}][{}]", quote_field(&name), u64::from(*row) + 1));
                    address = address.map(|a| a.then(Step::Field(*field, *row)));
                }
                RefStep::Cell(cell) => {
                    if !(own && index == 0) {
                        text.push('!');
                    }
                    let Some((cell_text, row, column)) = self.cell(cell) else {
                        return Ok(BROKEN.to_string());
                    };
                    text.push_str(&cell_text);
                    address = address.map(|a| a.then(Step::Cell(row, column)));
                }
                RefStep::Position(bracket) => {
                    text.push_str(&bracket_text(*bracket));
                    address = None;
                }
                RefStep::FieldName(name) => {
                    text.push('[');
                    text.push_str(&quote_field(name));
                    text.push(']');
                    address = None;
                }
                // R153: the same row's cell, `[@Start]`.
                RefStep::Here(field) => {
                    let Some(name) = self.field_name(address.as_ref(), *field) else {
                        return Ok(BROKEN.to_string());
                    };
                    text.push_str(&format!("[@{}]", here_field(&name)));
                    address = None;
                }
                RefStep::HereName(name) => {
                    text.push_str(&format!("[@{}]", here_field(name)));
                    address = None;
                }
                RefStep::Neighbour(field, away) => {
                    let Some(name) = self.field_name(address.as_ref(), *field) else {
                        return Ok(BROKEN.to_string());
                    };
                    text.push_str(&away.text(&format!("[@{}]", here_field(&name))));
                    address = None;
                }
                RefStep::NeighbourName(name, away) => {
                    text.push_str(&away.text(&format!("[@{}]", here_field(name))));
                    address = None;
                }
            }
        }
        if let (Some(RangePart::Cells { .. }), Some(address)) = (&reference.range, &address)
            && self.misfit(
                Some(address),
                &RefStep::Cell(CellRef {
                    row: Coord::Absolute(0),
                    column: Coord::Absolute(0),
                }),
            )
        {
            return Ok(BROKEN.to_string());
        }
        match &reference.range {
            None => {}
            Some(RangePart::Cells { rows, columns }) => {
                if !(own && path.is_empty()) {
                    text.push('!');
                }
                let Some(area) = self.area(*rows, *columns) else {
                    return Ok(BROKEN.to_string());
                };
                text.push_str(&area);
            }
            Some(RangePart::Spill) => text.push('#'),
            Some(RangePart::Items(a, b)) => text.push_str(&bracket_text(Bracket::Span(*a, *b))),
            Some(RangePart::Elements(rows, columns)) => {
                text.push_str(&bracket_text(*rows));
                text.push_str(&bracket_text(*columns));
            }
            Some(RangePart::Rows(field, rows)) => {
                let Some(name) = self.field_name(address.as_ref(), *field) else {
                    return Ok(BROKEN.to_string());
                };
                text.push('[');
                text.push_str(&quote_field(&name));
                text.push(']');
                if let Some((a, b)) = rows {
                    text.push_str(&bracket_text(Bracket::Span(*a, *b)));
                }
            }
            // R235: leftmost field first, as the Table has them now. R236:
            // the pieces of a list in the written order.
            Some(part @ (RangePart::Fields(_, _, rows) | RangePart::List(_, rows))) => {
                let fields = match part {
                    RangePart::Fields(a, b, _) => self.fields_text(address.as_ref(), *a, *b),
                    RangePart::List(pieces, _) => self.list_text(address.as_ref(), pieces),
                    _ => None,
                };
                let Some(fields) = fields else {
                    return Ok(BROKEN.to_string());
                };
                text.push_str(&fields);
                match rows {
                    Some((a, b)) if a == b => text.push_str(&bracket_text(Bracket::One(*a))),
                    Some((a, b)) => text.push_str(&bracket_text(Bracket::Span(*a, *b))),
                    None => {}
                }
            }
        }
        Ok(text)
    }

    /// Whether `step` can't follow what `address` holds, so its text would
    /// not read back (R55 round trip, gate 5). Unknown values, blank cells,
    /// missing keys and formula results fit anything that can fill them.
    fn misfit(&self, address: Option<&Address>, step: &RefStep) -> bool {
        let Some(address) = address else { return false };
        let value = match self.doc.reach(address) {
            Ok(Reached::Block(_)) => return !matches!(step, RefStep::Key(_)),
            Ok(Reached::Slot(slot)) => match slot.value() {
                Some(value) => value,
                None => return false,
            },
            _ => return false,
        };
        match step {
            RefStep::Key(_) => !matches!(value, Value::Object(_)),
            RefStep::Cell(_) => !matches!(value, Value::Grid(_)),
            RefStep::Position(_) => !matches!(value, Value::List(_) | Value::Array(_) | Value::Table(_)),
            RefStep::FieldName(_) | RefStep::HereName(_) | RefStep::NeighbourName(..) => {
                !matches!(value, Value::Table(_))
            }
            RefStep::Item(_)
            | RefStep::Element(..)
            | RefStep::Field(..)
            | RefStep::Here(_)
            | RefStep::Neighbour(..) => false,
        }
    }

    /// A key as the Object spells it (R27), else as it was interned.
    fn spelling(&self, address: Option<&Address>, id: crate::address::KeyId) -> String {
        let key = self.doc.keys().key(id).unwrap_or_default();
        let object = address.and_then(|address| match self.doc.reach(address) {
            Ok(Reached::Block(block)) => Some(block.object()),
            Ok(Reached::Slot(slot)) => match slot.value() {
                Some(Value::Object(object)) => Some(&**object),
                _ => None,
            },
            _ => None,
        });
        object
            .and_then(|object| object.spelling(key))
            .unwrap_or(key)
            .to_string()
    }

    /// R235: `[Price:Qty]`, the ends as the Table names and orders them
    /// now. The ends are quoted when one of them holds a colon or needs
    /// quotes by itself (R143), or when the Table has a field named like
    /// the whole text, which would be read first.
    fn fields_text(
        &self,
        address: Option<&Address>,
        a: crate::table::FieldId,
        b: crate::table::FieldId,
    ) -> Option<String> {
        let reached = self.doc.reach(address?).ok()?;
        let At::Value(Value::Table(table)) = reached.at().ok()? else {
            return None;
        };
        let fields = table.between(a, b)?;
        let (first, last) = (&*fields.first()?.name, &*fields.last()?.name);
        let plain = |name: &str| !name.contains(':') && !name.starts_with(['@', '[']) && quote_field(name) == name;
        let whole = format!("{first}:{last}");
        Some(if plain(first) && plain(last) && table.field_id(&whole).is_none() {
            format!("[{whole}]")
        } else {
            format!("[{}:{}]", quote(first), quote(last))
        })
    }

    /// R236: `[Price,Qty]` or `[Jan:Mar,Total]`, the pieces in the written
    /// order, each named as the Table names it now. Every name is quoted
    /// when one holds a comma or a colon or needs quotes by itself, or when
    /// the plain text would read as something else: the whole of it, or a
    /// range piece, as one field.
    fn list_text(
        &self,
        address: Option<&Address>,
        pieces: &[(crate::table::FieldId, crate::table::FieldId)],
    ) -> Option<String> {
        let reached = self.doc.reach(address?).ok()?;
        let At::Value(Value::Table(table)) = reached.at().ok()? else {
            return None;
        };
        let mut names = Vec::with_capacity(pieces.len());
        for (a, b) in pieces {
            let fields = table.between(*a, *b)?;
            let (first, last) = (&*fields.first()?.name, &*fields.last()?.name);
            names.push((first, (a != b).then_some(last)));
        }
        let join = |name: &dyn Fn(&str) -> String, plain: bool| {
            let pieces: Vec<String> = names
                .iter()
                .map(|(first, last)| match last {
                    Some(last) => format!("{}:{}", name(first), name(last)),
                    None => name(first),
                })
                .collect();
            (pieces.join(","), plain)
        };
        let simple = |name: &str| {
            !name.contains([':', ','])
                && !name.starts_with(['@', '['])
                && name.trim() == name
                && quote_field(name) == name
        };
        let (plain, _) = join(&|name| name.to_string(), true);
        let clear = names.iter().all(|(first, last)| {
            simple(first)
                && last.is_none_or(|last| simple(last) && table.field_id(&format!("{first}:{last}")).is_none())
        }) && table.field_id(&plain).is_none();
        Some(if clear {
            format!("[{plain}]")
        } else {
            format!("[{}]", join(&|name| quote(name), false).0)
        })
    }

    /// A field's current name, if the Table at `address` still has it.
    fn field_name(&self, address: Option<&Address>, field: crate::table::FieldId) -> Option<String> {
        let reached = self.doc.reach(address?).ok()?;
        let At::Value(Value::Table(table)) = reached.at().ok()? else {
            return None;
        };
        table
            .fields()
            .iter()
            .find(|f| f.id == field)
            .map(|f| f.name.to_string())
    }

    /// A cell's text and position, or `None` when a relative part lands off
    /// the grid.
    fn cell(&self, cell: &CellRef) -> Option<(String, u32, u32)> {
        let row = cell.row.resolve(self.origin.0, GRID_ROWS)?;
        let column = cell.column.resolve(self.origin.1, GRID_COLUMNS)?;
        let text = format!(
            "{}{}",
            part_text(cell.column, column, true),
            part_text(cell.row, row, false)
        );
        Some((text, row, column))
    }

    fn area(&self, rows: Extent, columns: Extent) -> Option<String> {
        let line = |coord: Coord, origin: u32, limit: u32, letters: bool| {
            coord
                .resolve(origin, limit)
                .map(|position| part_text(coord, position, letters))
        };
        let rows_text = |a, b| {
            Some((
                line(a, self.origin.0, GRID_ROWS, false)?,
                line(b, self.origin.0, GRID_ROWS, false)?,
            ))
        };
        let columns_text = |a, b| {
            Some((
                line(a, self.origin.1, GRID_COLUMNS, true)?,
                line(b, self.origin.1, GRID_COLUMNS, true)?,
            ))
        };
        match (rows, columns) {
            (Extent::Whole, Extent::Lines(a, b)) => {
                let (a, b) = columns_text(a, b)?;
                Some(format!("{a}:{b}"))
            }
            (Extent::Lines(a, b), Extent::Whole) => {
                let (a, b) = rows_text(a, b)?;
                Some(format!("{a}:{b}"))
            }
            (Extent::Lines(r1, r2), Extent::Lines(c1, c2)) => {
                let (r1, r2) = rows_text(r1, r2)?;
                let (c1, c2) = columns_text(c1, c2)?;
                Some(format!("{c1}{r1}:{c2}{r2}"))
            }
            (Extent::Whole, Extent::Whole) => None,
        }
    }
}

/// `$` for an absolute part, then column letters or a row number from 1.
fn part_text(coord: Coord, position: u32, letters: bool) -> String {
    let dollar = if matches!(coord, Coord::Absolute(_)) { "$" } else { "" };
    if letters {
        format!("{dollar}{}", column_letters(position))
    } else {
        format!("{dollar}{}", u64::from(position) + 1)
    }
}

/// A field name after `[@`: as it is, or in a second bracket when it holds
/// a bracket of its own (`[@[a]b]]` can't be read back, so `]` stays out).
pub(crate) fn here_field(name: &str) -> String {
    if name.contains('[') {
        format!("[{name}]")
    } else {
        name.to_string()
    }
}

fn bracket_text(bracket: Bracket) -> String {
    match bracket {
        Bracket::One(n) => format!("[{}]", u64::from(n) + 1),
        Bracket::Span(a, b) => format!("[{}:{}]", u64::from(a) + 1, u64::from(b) + 1),
    }
}

/// R41: a name with a space is quoted with single quotes.
pub(crate) fn quote_name(name: &str) -> String {
    if name.contains(' ') {
        quote(name)
    } else {
        name.to_string()
    }
}

/// R144: a field name is written as it is; only one holding `]` or starting
/// with `'` is quoted (R143).
pub(crate) fn quote_field(name: &str) -> String {
    if name.contains(']') || name.starts_with('\'') {
        quote(name)
    } else {
        name.to_string()
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The shortest text that reads back as exactly the same number. Plain
/// digits from 1e-7 up to 1e21, and the `1E+21` form outside that.
pub(crate) fn number_text(number: f64) -> String {
    let size = number.abs();
    if size == 0.0 || (1e-7..1e21).contains(&size) {
        return format!("{number}");
    }
    let text = format!("{number:E}");
    match text.split_once('E') {
        Some((mantissa, exponent)) if !exponent.starts_with('-') => format!("{mantissa}E+{exponent}"),
        _ => text,
    }
}
