//! R209: calculation-only references. Stored values and bytes never contain one.
use crate::address::{Address, Step};
use crate::error::EngineError;
use crate::eval::{Call, Evaluator};
use crate::formula::{Coord, Extent, RangePart};
use crate::graph::Rect;
use crate::kinds::ErrorKind;
use crate::read::Place;
use crate::value::Value;

#[derive(Clone, Debug)]
pub(crate) enum EvalAnswer {
    Value(Value),
    Reference(Box<Place>),
}

impl Default for EvalAnswer {
    fn default() -> Self {
        Self::Value(Value::Empty)
    }
}

impl From<Value> for EvalAnswer {
    fn from(value: Value) -> Self {
        Self::Value(value)
    }
}

impl EvalAnswer {
    pub(crate) fn reference(place: Place) -> Self {
        Self::Reference(Box::new(place))
    }
}

impl Evaluator<'_> {
    pub(crate) fn preserves_references(&self, tree: &crate::formula::Node) -> bool {
        self.reference_mode.unwrap_or_else(|| {
            crate::reference_reads::dynamic(tree, self.functions) || self.doc.dynamic_reference_tree(tree, self.ctx)
        })
    }

    fn resolved_reference(&self, place: Place) -> Place {
        if let Place::Untyped(at, steps, range) = place {
            if self.doc.formula_at(&at).is_some() {
                let source = Place::Slot(at.clone());
                self.track(&source);
                if self.blocked(&source) {
                    return Place::Gone(ErrorKind::Calc);
                }
            }
            self.doc.retype(at, &steps, range)
        } else {
            place
        }
    }
    /// A leaf before its consumer chooses whether to read or inspect it.
    pub(crate) fn answer(&self, node: &crate::formula::Node) -> Option<Result<EvalAnswer, EngineError>> {
        if let Some(reference) = crate::eval::written_reference(node) {
            let place = self.doc.place(reference, self.ctx);
            let invalid_grid = grid_area(&place).is_some_and(|(container, _)| {
                let own_grid = matches!(self.ctx.at.path.last(), Some(Step::Cell(..)))
                    && container.root == self.ctx.at.root
                    && container.path == self.ctx.at.path[..self.ctx.at.path.len() - 1];
                !own_grid && !matches!(self.doc.walk(&container), Ok(crate::read::Here::Value(Value::Grid(_))))
            });
            return Some(if matches!(place, Place::Gone(_)) || invalid_grid {
                self.reference(reference).map(EvalAnswer::Value)
            } else {
                Ok(EvalAnswer::reference(place))
            });
        }
        let mut node = node;
        while let crate::formula::Node::Group(inner) = node {
            node = inner;
        }
        if let crate::formula::Node::Local(level, _) = node {
            return Some(Ok(self.local_answer(*level)));
        }
        self.leaf(node).map(|value| value.map(EvalAnswer::Value))
    }
    pub(crate) fn dereference(&self, answer: EvalAnswer) -> Result<Value, EngineError> {
        match answer {
            EvalAnswer::Value(value) => Ok(value),
            EvalAnswer::Reference(place) => self.place_value(*place),
        }
    }
}

impl Call<'_, '_> {
    /// An error supplied as the argument itself, without reading a valid
    /// reference's contents. Resolving the reference runs compound arguments
    /// first; its cached error, a local error or a literal can then pass on.
    pub(crate) fn reference_argument_error(&self, index: usize) -> Result<Option<Value>, EngineError> {
        let answer = match self.values.get(index).and_then(Option::as_ref) {
            Some(answer) => Some(Ok(answer.clone())),
            None => self.arguments.get(index).and_then(|node| self.eval.answer(node)),
        };
        Ok(match answer.transpose()? {
            Some(EvalAnswer::Value(error @ Value::Error(_))) => Some(error),
            _ => None,
        })
    }

    /// The resolved argument location, through reference-returning calls.
    /// A non-reference answers None; asking for it never reads its cells.
    pub(crate) fn reference(&mut self, index: usize) -> Result<Option<Place>, EngineError> {
        if let Some(Some(answer)) = self.values.get(index) {
            return Ok(match answer {
                EvalAnswer::Reference(place) => Some(self.eval.resolved_reference(place.as_ref().clone())),
                _ => None,
            });
        }
        let node = self.arguments.get(index).ok_or(EngineError::OutOfRange)?;
        if let Some(reference) = crate::eval::written_reference(node) {
            return Ok(Some(
                self.eval
                    .resolved_reference(self.eval.doc.place(reference, self.eval.ctx)),
            ));
        }
        let mut local = node;
        while let crate::formula::Node::Group(inner) = local {
            local = inner;
        }
        if let crate::formula::Node::Local(level, _) = local {
            return Ok(match self.eval.local_answer(*level) {
                EvalAnswer::Reference(place) => Some(self.eval.resolved_reference(*place)),
                _ => None,
            });
        }
        if self.eval.leaf(node).is_none() {
            self.need = Some(index);
            return Err(crate::eval::NEEDED);
        }
        Ok(None)
    }

    pub(crate) fn return_reference(&mut self, place: Place) -> Result<Value, EngineError> {
        self.returned = Some(place);
        Ok(Value::Empty)
    }
}

/// A Grid reference's container and rectangle, including a single cell.
pub(crate) fn grid_area(place: &Place) -> Option<(Address, Rect)> {
    match place {
        Place::Range(container, RangePart::Cells { .. }, area) => Some((container.clone(), *area)),
        Place::Slot(at) => {
            let (Step::Cell(row, column), path) = at.path.split_last()? else {
                return None;
            };
            Some((
                Address {
                    root: at.root,
                    path: path.to_vec(),
                },
                Rect {
                    rows: (*row, *row),
                    columns: (*column, *column),
                },
            ))
        }
        _ => None,
    }
}

pub(crate) fn grid_place(container: Address, area: Rect) -> Place {
    if area.rows.0 == area.rows.1 && area.columns.0 == area.columns.1 {
        return Place::Slot(container.then(Step::Cell(area.rows.0, area.columns.0)));
    }
    let axis = |(a, b)| Extent::Lines(Coord::Absolute(a), Coord::Absolute(b));
    Place::Range(
        container,
        RangePart::Cells {
            rows: axis(area.rows),
            columns: axis(area.columns),
        },
        area,
    )
}

pub(crate) fn between(left: EvalAnswer, right: EvalAnswer, at: &Address) -> EvalAnswer {
    let (left, right) = match (left, right) {
        (EvalAnswer::Value(Value::Error(error)), _) | (_, EvalAnswer::Value(Value::Error(error))) => {
            return Value::Error(error).into();
        }
        (EvalAnswer::Reference(left), EvalAnswer::Reference(right)) => (left, right),
        _ => return Value::error_at(ErrorKind::Value, at).into(),
    };
    let (Some((a, x)), Some((b, y))) = (grid_area(&left), grid_area(&right)) else {
        return Value::error_at(ErrorKind::Ref, at).into();
    };
    if a != b {
        return Value::error_at(ErrorKind::Ref, at).into();
    }
    EvalAnswer::reference(grid_place(
        a,
        Rect {
            rows: (x.rows.0.min(y.rows.0), x.rows.1.max(y.rows.1)),
            columns: (x.columns.0.min(y.columns.0), x.columns.1.max(y.columns.1)),
        },
    ))
}
