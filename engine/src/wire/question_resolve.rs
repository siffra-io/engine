//! R112: the resolve question: what reference text, or a stored reference,
//! points at now.

use std::borrow::Cow;

use crate::address::{Address, Root, Step};
use crate::document::Document;
use crate::formula::{FormulaRef, Node, RangePart, Target};
use crate::functions::Functions;
use crate::graph::Rect;
use crate::kinds::ErrorKind;
use crate::read::{Context, Here, Place};
use crate::value::Value;
use crate::wire::answer::{Located, Resolved};
use crate::wire::codes::resolve;
use crate::wire::questions::{MISSING, lines, size_of};

impl Document {
    /// Resolve (R112): reference text read for the slot it sits in.
    pub(crate) fn resolve_text(&mut self, text: &str, at: &Address, functions: &Functions) -> Resolved {
        let bad = Resolved {
            status: resolve::BAD_TEXT,
            ..MISSING
        };
        if crate::new_ids::outside(at).is_err() {
            return bad;
        }
        let Ok(formula) = self.compile_aside(&format!("={text}"), at, functions) else {
            return bad;
        };
        let mut tree = formula.tree();
        while let Node::Group(inner) = tree {
            tree = inner;
        }
        match tree {
            Node::Reference(reference) => self.resolve_ref(reference, Context::of(at)),
            _ => bad,
        }
    }

    /// What a formula reference points at now (R112).
    pub(crate) fn resolve_ref(&self, reference: &FormulaRef, ctx: Context<'_>) -> Resolved {
        if reference.deleted {
            return Resolved {
                status: resolve::DELETED,
                ..MISSING
            };
        }
        if matches!(reference.target, Target::Unresolved(_)) {
            return Resolved {
                status: resolve::NOT_BOUND,
                ..MISSING
            };
        }
        let mut place = self.place(reference, ctx);
        if let Place::Untyped(address, steps, range) = place {
            place = self.retype(address, &steps, range);
        }
        self.resolve_place(place)
    }

    fn resolve_place(&self, place: Place) -> Resolved {
        let ok = |points_at, shape: Located, (rows, columns): (u32, u32)| Resolved {
            status: resolve::OK,
            points_at,
            shape,
            pieces: Vec::new(),
            rows,
            columns,
        };
        match place {
            Place::Gone(ErrorKind::Name) => Resolved {
                status: resolve::NOT_BOUND,
                ..MISSING
            },
            Place::Gone(_) | Place::Vacant { .. } | Place::Untyped(..) => MISSING,
            Place::Spilled(cell) => {
                let Some((&Step::Cell(row, column), grid)) = cell.path.split_last() else {
                    return MISSING;
                };
                let grid = Address {
                    root: cell.root,
                    path: grid.to_vec(),
                };
                match self.calc.spills.get(&grid).and_then(|s| s.get(&(row, column))) {
                    Some(spill) if spill.placed => {
                        let area = spill.area;
                        let first = grid.clone().then(Step::Cell(area.rows.0, area.columns.0));
                        let last = Step::Cell(area.rows.1, area.columns.1);
                        ok(
                            resolve::GRID_REGION,
                            Some((first, Some(last))),
                            (lines(area.rows), lines(area.columns)),
                        )
                    }
                    _ => MISSING,
                }
            }
            Place::Range(container, part, rect) => self.resolve_range(container, part, rect).unwrap_or(MISSING),
            Place::Slot(address) => {
                let shape = Some((address.clone(), None));
                match (address.root, address.path.last()) {
                    (Root::Block(id), None) if self.block(id).is_some() => ok(resolve::BLOCK, shape, (1, 1)),
                    (Root::Block(_), None) => MISSING,
                    (Root::Name(_), None) => match self.result(&address) {
                        Ok(computed) => ok(resolve::NAMED_VALUE, shape, size_of(&computed.value)),
                        Err(_) => MISSING,
                    },
                    (_, Some(step)) => {
                        if self.reach(&address).is_err() {
                            return MISSING;
                        }
                        let value = self.glance(&address).unwrap_or(Cow::Owned(Value::Empty));
                        let points_at = match (step, &*value) {
                            (Step::Cell(..), _) => resolve::GRID_REGION,
                            (Step::Field(..), _) => resolve::TABLE_FIELD,
                            (Step::Item(_), _) => resolve::LIST_ITEMS,
                            (Step::Element(..), _) => resolve::ARRAY_REGION,
                            (Step::Key(_), Value::Table(_)) => resolve::WHOLE_TABLE,
                            (Step::Key(_), _) => resolve::PROPERTY,
                        };
                        let size = if matches!(step, Step::Key(_)) {
                            size_of(&value)
                        } else {
                            (1, 1)
                        };
                        ok(points_at, shape, size)
                    }
                }
            }
        }
    }

    /// The value at an address, read for its kind and size only. A container
    /// comes as it is stored, its formulas not swapped for their results:
    /// copying a whole Table to count its rows made every reference to a field
    /// as slow as the Table is long. A Grid is the exception, as a formula
    /// whose result is Empty doesn't count towards how far it reaches.
    fn glance(&self, at: &Address) -> Option<Cow<'_, Value>> {
        match self.walk(at) {
            Ok(Here::Value(value)) if !matches!(value, Value::Grid(_)) => Some(Cow::Borrowed(value)),
            _ => self.result(at).ok().map(|computed| Cow::Owned(computed.value)),
        }
    }

    fn resolve_range(&self, container: Address, part: RangePart, rect: Rect) -> Option<Resolved> {
        let mut pieces = Vec::new();
        let (points_at, first, last, size) = match part {
            RangePart::Cells { .. } => (
                resolve::GRID_REGION,
                Step::Cell(rect.rows.0, rect.columns.0),
                Step::Cell(rect.rows.1, rect.columns.1),
                (lines(rect.rows), lines(rect.columns)),
            ),
            RangePart::Items(a, b) => (resolve::LIST_ITEMS, Step::Item(a), Step::Item(b), (lines((a, b)), 1)),
            RangePart::Elements(..) => (
                resolve::ARRAY_REGION,
                Step::Element(rect.rows.0, rect.columns.0),
                Step::Element(rect.rows.1, rect.columns.1),
                (lines(rect.rows), lines(rect.columns)),
            ),
            RangePart::Rows(field, rows) => {
                let ((a, b), count) = match rows {
                    Some(rows) => (rows, lines(rows)),
                    // A whole field: its rows now, none in an empty table.
                    None => {
                        let count = size_of(&*self.glance(&container)?).0;
                        ((0, count.saturating_sub(1)), count)
                    }
                };
                (
                    resolve::TABLE_FIELD,
                    Step::Field(field, a),
                    Step::Field(field, b),
                    (count, 1),
                )
            }
            // R235: from the leftmost field's first row to the rightmost
            // field's last, as wide as the fields between them now.
            RangePart::Fields(a, b, rows) => {
                let fields = self.fields_between(&container, a, b)?;
                let ((first, last), count) = match rows {
                    Some(rows) => (rows, lines(rows)),
                    None => {
                        let count = size_of(&*self.glance(&container)?).0;
                        ((0, count.saturating_sub(1)), count)
                    }
                };
                (
                    resolve::TABLE_FIELD,
                    Step::Field(*fields.first()?, first),
                    Step::Field(*fields.last()?, last),
                    (count, fields.len() as u32),
                )
            }
            // R236: from the first piece's first row to the last row, with
            // each piece's two end fields as the Table has them now, the
            // leftmost first; as wide as the fields the pieces cover.
            RangePart::List(ref listed, rows) => {
                let Ok(Here::Value(Value::Table(table))) = self.walk(&container) else {
                    return None;
                };
                let mut width = 0;
                for (a, b) in listed.iter() {
                    let fields = table.between(*a, *b)?;
                    width += fields.len() as u32;
                    pieces.push((fields.first()?.id, fields.last()?.id));
                }
                let ((first, last), count) = match rows {
                    Some(rows) => (rows, lines(rows)),
                    None => {
                        let count = table.row_count() as u32;
                        ((0, count.saturating_sub(1)), count)
                    }
                };
                let field = pieces.first()?.0;
                (
                    resolve::TABLE_FIELD,
                    Step::Field(field, first),
                    Step::Field(field, last),
                    (count, width),
                )
            }
            RangePart::Spill => return None,
        };
        let first = container.then(first);
        Some(Resolved {
            status: resolve::OK,
            points_at,
            pieces,
            shape: Some((first, Some(last))),
            rows: size.0,
            columns: size.1,
        })
    }
}
