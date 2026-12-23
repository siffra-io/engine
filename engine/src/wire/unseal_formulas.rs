//! R102, R104: reading a sealed record's formulas back: references, ranges
//! and compiled trees.

use crate::address::KeyId;
use crate::document::BlockId;
use crate::error::EngineError;
use crate::formula::{
    Away, Bracket, CellRef, Coord, Extent, FormulaRef, Lambda, LambdaParam, Node, Prefix, RangePart, RefStep, Target,
};
use crate::functions::FunctionId;
use crate::names::NameId;
use crate::shared::Shared;
use crate::table::FieldId;
use crate::wire::seal::INFIXES;
use crate::wire::unseal::{Opened, Unsealer};

impl Unsealer<'_> {
    fn coord(&mut self) -> Opened<Coord> {
        match self.u8()? {
            0 => Ok(Coord::Absolute(self.u32()?)),
            1 => Ok(Coord::Relative(self.i64()?)),
            _ => Err(EngineError::RecordMismatch),
        }
    }

    fn extent(&mut self) -> Opened<Extent> {
        match self.u8()? {
            0 => Ok(Extent::Whole),
            1 => Ok(Extent::Lines(self.coord()?, self.coord()?)),
            _ => Err(EngineError::RecordMismatch),
        }
    }

    fn bracket(&mut self) -> Opened<Bracket> {
        match self.u8()? {
            0 => Ok(Bracket::One(self.u32()?)),
            1 => Ok(Bracket::Span(self.u32()?, self.u32()?)),
            _ => Err(EngineError::RecordMismatch),
        }
    }

    pub(super) fn range(&mut self) -> Opened<RangePart> {
        Ok(match self.u8()? {
            0 => RangePart::Cells {
                rows: self.extent()?,
                columns: self.extent()?,
            },
            1 => RangePart::Items(self.u32()?, self.u32()?),
            2 => RangePart::Elements(self.bracket()?, self.bracket()?),
            3 => {
                let field = FieldId(self.u32()?);
                let span = if self.present()? {
                    Some((self.u32()?, self.u32()?))
                } else {
                    None
                };
                RangePart::Rows(field, span)
            }
            4 => RangePart::Spill,
            5 => {
                let (first, last) = (FieldId(self.u32()?), FieldId(self.u32()?));
                let span = if self.present()? {
                    Some((self.u32()?, self.u32()?))
                } else {
                    None
                };
                RangePart::Fields(first, last, span)
            }
            6 => {
                let count = self.u32()? as usize;
                let mut pieces = Vec::new();
                for _ in 0..count {
                    pieces.push((FieldId(self.u32()?), FieldId(self.u32()?)));
                }
                let span = if self.present()? {
                    Some((self.u32()?, self.u32()?))
                } else {
                    None
                };
                RangePart::List(crate::shared::Shared::new(pieces), span)
            }
            _ => return Err(EngineError::RecordMismatch),
        })
    }

    fn away(&mut self) -> Opened<Away> {
        let down = self.bool()?;
        Ok(match self.u32()? {
            0 => return Err(EngineError::RecordMismatch),
            by if down => Away::Down(by),
            by => Away::Up(by),
        })
    }

    fn formula_ref(&mut self) -> Opened<FormulaRef> {
        let target = match self.u8()? {
            0 => Target::Block(BlockId(self.u64()?)),
            1 => Target::Name(NameId(self.u32()?)),
            2 => Target::Own,
            3 => Target::Unresolved(self.text()?),
            4 => Target::This,
            _ => return Err(EngineError::RecordMismatch),
        };
        let mut path = Vec::new();
        for _ in 0..self.count()? {
            path.push(match self.u8()? {
                0 => RefStep::Key(KeyId(self.u32()?)),
                1 => RefStep::Item(self.u32()?),
                2 => RefStep::Element(self.u32()?, self.u32()?),
                3 => RefStep::Field(FieldId(self.u32()?), self.u32()?),
                4 => RefStep::Cell(CellRef {
                    row: self.coord()?,
                    column: self.coord()?,
                }),
                5 => RefStep::Position(self.bracket()?),
                6 => RefStep::FieldName(self.text()?),
                7 => RefStep::Here(FieldId(self.u32()?)),
                8 => RefStep::HereName(self.text()?),
                9 => RefStep::Neighbour(FieldId(self.u32()?), self.away()?),
                10 => {
                    let name = self.text()?;
                    RefStep::NeighbourName(name, self.away()?)
                }
                _ => return Err(EngineError::RecordMismatch),
            });
        }
        let range = if self.present()? { Some(self.range()?) } else { None };
        Ok(FormulaRef {
            target,
            path,
            range,
            deleted: self.bool()?,
        })
    }

    fn nodes(&mut self, depth: usize) -> Opened<Vec<Node>> {
        let mut nodes = Vec::new();
        for _ in 0..self.count()? {
            nodes.push(self.node(depth)?);
        }
        Ok(nodes)
    }

    pub(super) fn node(&mut self, depth: usize) -> Opened<Node> {
        let depth = Self::deeper(depth)?;
        Ok(match self.u8()? {
            0 => Node::Number(self.f64()?),
            1 => Node::Text(self.text()?),
            2 => Node::Boolean(self.bool()?),
            3 => Node::Error(self.error_kind()?),
            4 => {
                let mut rows = Vec::new();
                for _ in 0..self.count()? {
                    rows.push(self.nodes(depth)?);
                }
                Node::Array(rows)
            }
            5 => Node::Reference(self.formula_ref()?),
            6 => {
                let op = match self.u8()? {
                    0 => Prefix::Minus,
                    1 => Prefix::Plus,
                    _ => return Err(EngineError::RecordMismatch),
                };
                Node::Prefix(op, Box::new(self.node(depth)?))
            }
            7 => {
                let first = Box::new(self.node(depth)?);
                let mut rest = Vec::new();
                for _ in 0..self.count()? {
                    let op = *INFIXES
                        .get(usize::from(self.u8()?))
                        .ok_or(EngineError::RecordMismatch)?;
                    rest.push((op, self.node(depth)?));
                }
                Node::Chain(first, rest)
            }
            8 => Node::Percent(Box::new(self.node(depth)?)),
            9 => Node::Group(Box::new(self.node(depth)?)),
            10 => {
                let id = FunctionId(self.u32()?);
                Node::Call(id, self.nodes(depth)?)
            }
            11 => {
                let name = self.text()?;
                Node::UnknownCall(name, self.nodes(depth)?)
            }
            12 => Node::Omitted,
            13 => Node::List(self.nodes(depth)?),
            14 => {
                let mut bindings = Vec::new();
                for _ in 0..self.count()? {
                    let name = self.text()?;
                    bindings.push((name, self.node(depth)?));
                }
                Node::Let(bindings, Box::new(self.node(depth)?))
            }
            15 => {
                let mut params = Vec::new();
                for _ in 0..self.count()? {
                    let name = self.text()?;
                    params.push(LambdaParam {
                        name,
                        optional: self.bool()?,
                    });
                }
                let body = self.node(depth)?;
                Node::Lambda(Shared::new(Lambda { params, body }))
            }
            16 => {
                let level = self.u32()?;
                Node::Local(level, self.text()?)
            }
            17 => {
                let callee = Box::new(self.node(depth)?);
                Node::Invoke(callee, self.nodes(depth)?)
            }
            18 => Node::Function(FunctionId(self.u32()?)),
            _ => return Err(EngineError::RecordMismatch),
        })
    }
}
