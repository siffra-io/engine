//! R209: one shared rectangular view of a resolved reference.
use crate::address::{Address, Step};
use crate::document::Document;
use crate::formula::{Bracket, RangePart};
use crate::graph::Rect;
use crate::kinds::ErrorKind;
use crate::read::{Here, Place};
use crate::value::Value;

impl crate::eval::Call<'_, '_> {
    /// A computed container's shape is a value dependency; selecting a Grid
    /// cell or inspecting its formula does not read that cell's value.
    pub(crate) fn reference_view(&self, place: Place) -> Result<ReferenceView, Value> {
        let shape = match &place {
            Place::Range(container, ..) => Some(container.clone()),
            Place::Spilled(at) => Some(at.clone()),
            Place::Slot(at) if crate::eval_reference::grid_area(&place).is_none() => match at.path.last() {
                Some(Step::Item(_) | Step::Element(..) | Step::Field(..)) => {
                    let mut parent = at.clone();
                    parent.path.pop();
                    Some(parent)
                }
                _ => Some(at.clone()),
            },
            _ => None,
        };
        if let Some(at) = shape
            && self.eval.doc.formula_at(&at).is_some()
        {
            let source = Place::Slot(at);
            self.eval.track(&source);
            if self.eval.blocked(&source) {
                return Err(Value::error_at(ErrorKind::Calc, self.eval.ctx.at));
            }
        }
        ReferenceView::of(self.eval.doc, place).map_err(|kind| self.fail(kind, "invalid_reference").into())
    }
}

pub(crate) struct ReferenceView {
    pub(crate) container: Address,
    pub(crate) part: Option<RangePart>,
    pub(crate) area: Rect,
    /// R235: for a range of Table fields, the fields it covers now, leftmost
    /// first. The area's columns then count along these, from 0.
    pub(crate) fields: Vec<crate::table::FieldId>,
}

impl ReferenceView {
    pub(crate) fn of(doc: &Document, place: Place) -> Result<Self, ErrorKind> {
        if let Some((container, area)) = crate::eval_reference::grid_area(&place) {
            if !matches!(doc.walk(&container), Ok(Here::Value(Value::Grid(_)))) {
                return Err(ErrorKind::Ref);
            }
            return Ok(Self {
                container,
                part: Some(RangePart::Cells {
                    rows: crate::formula::Extent::Whole,
                    columns: crate::formula::Extent::Whole,
                }),
                area,
                fields: Vec::new(),
            });
        }
        match place {
            Place::Gone(kind) => Err(kind),
            Place::Vacant { .. } => Err(ErrorKind::Ref),
            Place::Slot(at) => {
                if doc.reach(&at).is_err() {
                    return Err(ErrorKind::Ref);
                }
                if let Some((step, path)) = at.path.split_last() {
                    let (part, row, column) = match step {
                        Step::Item(row) => (Some(RangePart::Items(*row, *row)), *row, 0),
                        Step::Element(row, column) => (
                            Some(RangePart::Elements(Bracket::One(*row), Bracket::One(*column))),
                            *row,
                            *column,
                        ),
                        Step::Field(field, row) => (Some(RangePart::Rows(*field, Some((*row, *row)))), *row, field.0),
                        _ => (None, 0, 0),
                    };
                    if let Some(part) = part {
                        return Ok(Self {
                            container: Address {
                                root: at.root,
                                path: path.to_vec(),
                            },
                            part: Some(part),
                            area: Rect {
                                rows: (row, row),
                                columns: (column, column),
                            },
                            fields: Vec::new(),
                        });
                    }
                }
                let (part, rows, columns) = match doc.walk(&at) {
                    Ok(Here::Value(Value::List(v))) => (Some(RangePart::Items(0, 0)), v.len(), 1),
                    Ok(Here::Value(Value::Array(v))) => (
                        Some(RangePart::Elements(Bracket::One(0), Bracket::One(0))),
                        v.rows(),
                        v.columns(),
                    ),
                    Ok(Here::Value(Value::Object(_) | Value::Grid(_) | Value::Table(_))) => {
                        return Err(ErrorKind::Value);
                    }
                    _ => (None, 1, 1),
                };
                if rows == 0 || columns == 0 {
                    return Err(ErrorKind::Ref);
                }
                Ok(Self {
                    container: at,
                    part,
                    area: Rect {
                        rows: (0, rows as u32 - 1),
                        columns: (0, columns as u32 - 1),
                    },
                    fields: Vec::new(),
                })
            }
            Place::Range(container, mut part, mut area) => {
                let Ok(Here::Value(value)) = doc.walk(&container) else {
                    return Err(ErrorKind::Ref);
                };
                if !crate::read_ranges::range_fits(value, &part, area) {
                    return Err(ErrorKind::Ref);
                }
                let mut fields = Vec::new();
                match (&part, value) {
                    (RangePart::Items(..), Value::List(_)) => area.columns = (0, 0),
                    (RangePart::Items(..), Value::Array(v)) => {
                        area.columns = (0, v.columns() as u32 - 1);
                        part = RangePart::Elements(
                            Bracket::Span(area.rows.0, area.rows.1),
                            Bracket::Span(area.columns.0, area.columns.1),
                        );
                    }
                    (RangePart::Rows(_, None), Value::Table(t)) if t.row_count() > 0 => {
                        area.rows = (0, t.row_count() as u32 - 1)
                    }
                    (RangePart::Fields(_, _, rows) | RangePart::List(_, rows), Value::Table(t)) => {
                        if rows.is_none() && t.row_count() > 0 {
                            area.rows = (0, t.row_count() as u32 - 1);
                        }
                        fields = t.covered(&part).ok_or(ErrorKind::Ref)?;
                        area.columns = (0, fields.len() as u32 - 1);
                    }
                    _ => {}
                }
                if area.rows.1 == u32::MAX {
                    return Err(ErrorKind::Ref);
                }
                Ok(Self {
                    container,
                    part: Some(part),
                    area,
                    fields,
                })
            }
            Place::Spilled(at) => {
                let Some((Step::Cell(r, c), path)) = at.path.split_last() else {
                    return Err(ErrorKind::Ref);
                };
                let container = Address {
                    root: at.root,
                    path: path.to_vec(),
                };
                let Some(spill) = doc
                    .calc
                    .spills
                    .get(&container)
                    .and_then(|s| s.get(&(*r, *c)))
                    .filter(|s| s.placed)
                else {
                    return Err(ErrorKind::Ref);
                };
                Self::of(doc, crate::eval_reference::grid_place(container, spill.area))
            }
            _ => Err(ErrorKind::Ref),
        }
    }

    pub(crate) fn rows(&self) -> u32 {
        self.area.rows.1 - self.area.rows.0 + 1
    }
    pub(crate) fn columns(&self) -> u32 {
        if matches!(self.part, Some(RangePart::Rows(..))) {
            1
        } else {
            self.area.columns.1 - self.area.columns.0 + 1
        }
    }

    /// Select a relative rectangle; keeps the source's reference kind.
    pub(crate) fn select(&self, rows: (u32, u32), columns: (u32, u32)) -> Place {
        let rows = (self.area.rows.0 + rows.0, self.area.rows.0 + rows.1);
        let columns = (self.area.columns.0 + columns.0, self.area.columns.0 + columns.1);
        let area = Rect { rows, columns };
        let one = rows.0 == rows.1 && columns.0 == columns.1;
        let bracket = |(a, b)| if a == b { Bracket::One(a) } else { Bracket::Span(a, b) };
        match self.part {
            Some(RangePart::Cells { .. }) => crate::eval_reference::grid_place(self.container.clone(), area),
            Some(RangePart::Items(..)) => {
                if one && self.columns() == 1 {
                    Place::Slot(self.container.clone().then(Step::Item(rows.0)))
                } else {
                    Place::Range(self.container.clone(), RangePart::Items(rows.0, rows.1), area)
                }
            }
            Some(RangePart::Elements(..)) => {
                if one {
                    Place::Slot(self.container.clone().then(Step::Element(rows.0, columns.0)))
                } else {
                    Place::Range(
                        self.container.clone(),
                        RangePart::Elements(bracket(rows), bracket(columns)),
                        area,
                    )
                }
            }
            Some(RangePart::Rows(field, _)) => {
                if rows.0 == rows.1 {
                    Place::Slot(self.container.clone().then(Step::Field(field, rows.0)))
                } else {
                    Place::Range(self.container.clone(), RangePart::Rows(field, Some(rows)), area)
                }
            }
            // R236: the columns count along the fields listed, and a part
            // of several of them is a list of those.
            Some(RangePart::List(..)) if columns.0 != columns.1 => {
                let Some(fields) = self.fields.get(columns.0 as usize..=columns.1 as usize) else {
                    return Place::Gone(ErrorKind::Ref);
                };
                let pieces = fields.iter().map(|field| (*field, *field)).collect();
                let area = Rect {
                    rows,
                    columns: (0, u32::MAX),
                };
                Place::Range(
                    self.container.clone(),
                    RangePart::List(crate::shared::Shared::new(pieces), Some(rows)),
                    area,
                )
            }
            // R235: the columns count along the fields the range covers.
            Some(RangePart::Fields(..) | RangePart::List(..)) => {
                let (Some(first), Some(last)) = (
                    self.fields.get(columns.0 as usize).copied(),
                    self.fields.get(columns.1 as usize).copied(),
                ) else {
                    return Place::Gone(ErrorKind::Ref);
                };
                if first != last {
                    let area = Rect {
                        rows,
                        columns: (0, u32::MAX),
                    };
                    Place::Range(self.container.clone(), RangePart::Fields(first, last, Some(rows)), area)
                } else if rows.0 == rows.1 {
                    Place::Slot(self.container.clone().then(Step::Field(first, rows.0)))
                } else {
                    let area = Rect {
                        rows,
                        columns: (first.0, first.0),
                    };
                    Place::Range(self.container.clone(), RangePart::Rows(first, Some(rows)), area)
                }
            }
            _ => Place::Slot(self.container.clone()),
        }
    }

    pub(crate) fn whole(&self) -> Place {
        self.select((0, self.rows() - 1), (0, self.columns() - 1))
    }
}
