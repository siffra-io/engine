//! R104: reading a sealed record back (`seal.rs` writes it). The checksum is
//! checked before anything inside is read, and anything that doesn't read
//! answers `record_mismatch`.

use crate::address::{Address, KeyId, Reference, Root, Step};
use crate::comments::{Comment, CommentId};
use crate::document::{Block, BlockId, Document, Sheet, SheetId};
use crate::error::EngineError;
use crate::grid::Removed;
use crate::lines::{Axis, LineShift};
use crate::named_styles::NamedStyle;
use crate::names::{NameId, Named, NamedItem};
use crate::object::Object;
use crate::record::{Entry, Record};
use crate::shared::Text;
use crate::slot::{Slot, StyleId, ValidationId};
use crate::styles::{FormatId, Look, NamedStyleId, PartId};
use crate::table::FieldId;

use crate::wire::seal::{SEAL_VERSION, checksum};

/// The record in sealed bytes, for `undo` or `redo` on `doc`. Bytes that
/// were cut or changed, or that don't read, answer `record_mismatch`
/// (R104). Formulas are kept once by content again (R56).
pub(crate) fn unseal(bytes: &[u8], doc: &mut Document) -> Result<Record, EngineError> {
    let mismatch = EngineError::RecordMismatch;
    if bytes.len() < 9 {
        return Err(mismatch);
    }
    let (body, sum) = bytes.split_at(bytes.len() - 8);
    let mut stored = [0u8; 8];
    stored.copy_from_slice(sum);
    if checksum(body) != u64::from_le_bytes(stored) || body[0] != SEAL_VERSION {
        return Err(mismatch);
    }
    let mut r = Unsealer {
        bytes: body,
        at: 1,
        doc,
    };
    let count = r.count()?;
    let mut entries = Vec::new();
    for _ in 0..count {
        entries.push(r.entry().map_err(|_| mismatch)?);
    }
    if r.at != body.len() {
        return Err(mismatch);
    }
    Ok(Record { entries })
}

pub(super) struct Unsealer<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
    pub(super) doc: &'a mut Document,
}

pub(super) type Opened<T> = Result<T, EngineError>;

impl Unsealer<'_> {
    fn take(&mut self, n: usize) -> Opened<&[u8]> {
        if n > self.bytes.len() - self.at {
            return Err(EngineError::RecordMismatch);
        }
        let out = &self.bytes[self.at..self.at + n];
        self.at += n;
        Ok(out)
    }
    pub(super) fn u8(&mut self) -> Opened<u8> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn u32(&mut self) -> Opened<u32> {
        let mut b = [0u8; 4];
        b.copy_from_slice(self.take(4)?);
        Ok(u32::from_le_bytes(b))
    }
    pub(super) fn u64(&mut self) -> Opened<u64> {
        let mut b = [0u8; 8];
        b.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(b))
    }
    pub(super) fn i64(&mut self) -> Opened<i64> {
        Ok(self.u64()? as i64)
    }
    pub(super) fn f64(&mut self) -> Opened<f64> {
        Ok(f64::from_bits(self.u64()?))
    }
    pub(super) fn count(&mut self) -> Opened<usize> {
        let n = self.u64()?;
        if n > (self.bytes.len() - self.at) as u64 {
            return Err(EngineError::RecordMismatch);
        }
        Ok(n as usize)
    }
    /// A number of rows, or a row's position: not how many follow here.
    pub(super) fn place(&mut self) -> Opened<usize> {
        usize::try_from(self.u64()?).map_err(|_| EngineError::RecordMismatch)
    }
    pub(super) fn bool(&mut self) -> Opened<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(EngineError::RecordMismatch),
        }
    }
    pub(super) fn text(&mut self) -> Opened<Text> {
        let n = self.count()?;
        let bytes = self.take(n)?;
        std::str::from_utf8(bytes)
            .map(Text::from)
            .map_err(|_| EngineError::RecordMismatch)
    }
    pub(super) fn present(&mut self) -> Opened<bool> {
        self.bool()
    }
    pub(super) fn option_u32(&mut self) -> Opened<Option<u32>> {
        if self.present()? {
            Ok(Some(self.u32()?))
        } else {
            Ok(None)
        }
    }

    fn entry(&mut self) -> Opened<Entry> {
        Ok(match self.u8()? {
            1 => {
                let at = self.address()?;
                let key = if self.present()? {
                    let place = self.count()?;
                    Some((place, self.text()?))
                } else {
                    None
                };
                let before = self.option_slot()?;
                let after = self.option_slot()?;
                Entry::Slot { at, key, before, after }
            }
            2 => {
                let id = BlockId(self.u64()?);
                let before = self.option_block()?;
                let after = self.option_block()?;
                Entry::Block { id, before, after }
            }
            3 => {
                let id = NameId(self.u32()?);
                let before = self.option_named()?;
                let after = self.option_named()?;
                Entry::Named { id, before, after }
            }
            4 => {
                let id = SheetId(self.u32()?);
                let position = self.count()?;
                let before = self.option_sheet()?;
                let after = self.option_sheet()?;
                Entry::Sheet {
                    id,
                    position,
                    before,
                    after,
                }
            }
            5 => {
                let id = CommentId(self.u32()?);
                let before = self.option_comment()?;
                let after = self.option_comment()?;
                Entry::Comment { id, before, after }
            }
            6 => {
                let id = StyleId(self.u32()?);
                let before = self.option_look()?;
                let after = self.option_look()?;
                Entry::Look { id, before, after }
            }
            7 => {
                let id = ValidationId(self.u32()?);
                let before = self.option_object()?;
                let after = self.option_object()?;
                Entry::Validation { id, before, after }
            }
            8 => {
                let name = self.text()?.to_string();
                Entry::Unresolved {
                    name,
                    before: self.bool()?,
                    after: self.bool()?,
                }
            }
            9 => {
                let block = BlockId(self.u64()?);
                let axis = self.axis()?;
                let shift = match self.u8()? {
                    0 => LineShift::Insert {
                        at: self.u32()?,
                        count: self.u32()?,
                    },
                    1 => LineShift::Delete {
                        at: self.u32()?,
                        count: self.u32()?,
                    },
                    _ => return Err(EngineError::RecordMismatch),
                };
                let mut removed = Removed::default();
                for _ in 0..self.count()? {
                    let position = (self.u32()?, self.u32()?);
                    removed.cells.push((position, self.slot(0)?));
                }
                for _ in 0..self.count()? {
                    removed.styles.push((self.u32()?, StyleId(self.u32()?)));
                }
                for _ in 0..self.count()? {
                    removed.sizes.push((self.u32()?, self.u32()?));
                }
                for _ in 0..self.count()? {
                    removed.validations.push((self.u32()?, ValidationId(self.u32()?)));
                }
                for _ in 0..self.count()? {
                    let position = (self.u32()?, self.u32()?);
                    let node = self.node(0)?;
                    removed.formulas.push((position, self.doc.intern(node)));
                }
                Entry::Lines {
                    block,
                    axis,
                    shift,
                    removed,
                }
            }
            10 => Entry::LineLook {
                block: BlockId(self.u64()?),
                axis: self.axis()?,
                line: self.u32()?,
                size: self.bool()?,
                before: self.option_u32()?,
                after: self.option_u32()?,
            },
            11 => Entry::LineValidation {
                block: BlockId(self.u64()?),
                axis: self.axis()?,
                line: self.u32()?,
                before: self.option_u32()?,
                after: self.option_u32()?,
            },
            12 => Entry::Settings {
                before: self.object(0)?,
                after: self.object(0)?,
            },
            13 => Entry::NamedStyle {
                id: NamedStyleId(self.u32()?),
                before: self.option_named_style()?,
                after: self.option_named_style()?,
            },
            14 => Entry::Rows(self.rows_entry()?),
            15 => Entry::FieldFormula(self.field_formula_entry()?),
            _ => return Err(EngineError::RecordMismatch),
        })
    }

    fn option_named_style(&mut self) -> Opened<Option<NamedStyle>> {
        if !self.present()? {
            return Ok(None);
        }
        Ok(Some(NamedStyle {
            name: self.text()?,
            look: StyleId(self.u32()?),
            removed: self.bool()?,
        }))
    }

    fn axis(&mut self) -> Opened<Axis> {
        match self.u8()? {
            0 => Ok(Axis::Rows),
            1 => Ok(Axis::Columns),
            _ => Err(EngineError::RecordMismatch),
        }
    }

    fn option_slot(&mut self) -> Opened<Option<Slot>> {
        if self.present()? {
            Ok(Some(self.slot(0)?))
        } else {
            Ok(None)
        }
    }
    fn option_block(&mut self) -> Opened<Option<Block>> {
        if self.present()? {
            Ok(Some(Block::from_object(self.object(0)?)))
        } else {
            Ok(None)
        }
    }
    fn option_named(&mut self) -> Opened<Option<NamedItem>> {
        if !self.present()? {
            return Ok(None);
        }
        let name = self.text()?;
        let content = match self.u8()? {
            0 => Named::Value(self.slot(0)?),
            1 => Named::Reference(self.reference()?),
            _ => return Err(EngineError::RecordMismatch),
        };
        Ok(Some(NamedItem { name, content }))
    }
    fn option_sheet(&mut self) -> Opened<Option<Sheet>> {
        if !self.present()? {
            return Ok(None);
        }
        Ok(Some(Sheet {
            id: SheetId(self.u32()?),
            name: self.text()?,
            hidden: self.present()?,
            color: if self.present()? { Some(self.text()?) } else { None },
            locked: self.present()?,
        }))
    }
    fn option_comment(&mut self) -> Opened<Option<Comment>> {
        if !self.present()? {
            return Ok(None);
        }
        let anchor = self.reference()?;
        Ok(Some(Comment::from_parts(anchor, self.object(0)?)))
    }
    fn option_look(&mut self) -> Opened<Option<Look>> {
        if !self.present()? {
            return Ok(None);
        }
        let mut parts = [None; 5];
        for part in &mut parts {
            *part = self.option_u32()?.map(PartId);
        }
        let [font, fill, border, alignment, protection] = parts;
        Ok(Some(Look {
            font,
            fill,
            border,
            alignment,
            protection,
            number_format: self.option_u32()?.map(FormatId),
            based_on: self.option_u32()?.map(NamedStyleId),
        }))
    }
    fn option_object(&mut self) -> Opened<Option<Object>> {
        if self.present()? {
            Ok(Some(self.object(0)?))
        } else {
            Ok(None)
        }
    }

    fn root(&mut self) -> Opened<Root> {
        match self.u8()? {
            0 => Ok(Root::Block(BlockId(self.u64()?))),
            1 => Ok(Root::Name(NameId(self.u32()?))),
            _ => Err(EngineError::RecordMismatch),
        }
    }

    pub(super) fn address(&mut self) -> Opened<Address> {
        let root = self.root()?;
        let mut path = Vec::new();
        for _ in 0..self.count()? {
            path.push(match self.u8()? {
                0 => Step::Key(KeyId(self.u32()?)),
                1 => Step::Item(self.u32()?),
                2 => Step::Element(self.u32()?, self.u32()?),
                3 => Step::Cell(self.u32()?, self.u32()?),
                4 => Step::Field(FieldId(self.u32()?), self.u32()?),
                _ => return Err(EngineError::RecordMismatch),
            });
        }
        Ok(Address { root, path })
    }

    fn reference(&mut self) -> Opened<Reference> {
        let target = self.address()?;
        let range = if self.present()? { Some(self.range()?) } else { None };
        Ok(Reference {
            target,
            range,
            deleted: self.bool()?,
        })
    }
}
