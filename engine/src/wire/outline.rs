//! R112: the outline: each block, named item, sheet, look, validation
//! object and comment, and its bytes both ways.

use crate::address::{Keys, Reference};
use crate::comments::CommentId;
use crate::document::{BlockId, SheetId};
use crate::error::EngineError;
use crate::filters::RowFilter;
use crate::names::NameId;
use crate::object::Object;
use crate::slot::{StyleId, ValidationId};
use crate::styles::NamedStyleId;
use crate::table::FieldId;
use crate::value::Value;
use crate::wire::answer::{bool_byte, read_anchor, read_fields, write_anchor, write_fields};
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::ops::{from_one, one, read_filters, write_filters};
use crate::wire::references::KeyTable;
use crate::wire::values::{
    read_field_formulas, read_object, read_optional_text, read_value, write_field_formulas, write_object,
    write_optional_text, write_value,
};
use crate::wire::window::{lines, read_lines};

/// The document's outline (R112).
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub blocks: Vec<OutlineBlock>,
    pub names: Vec<OutlineName>,
    /// Each sheet in tab order (R217): its name, whether it is hidden, and
    /// its tab colour.
    pub sheets: Vec<OutlineSheet>,
    pub styles: Vec<OutlineStyle>,
    pub validations: Vec<(ValidationId, Object)>,
    /// Each comment whole: its anchor, or why it can't be sent, and
    /// its Object, which holds its messages.
    pub comments: Vec<(CommentId, Result<Reference, EngineError>, Object)>,
    /// R224: the workbook's settings.
    pub settings: Object,
    /// R227: every named style in id order.
    pub named_styles: Vec<OutlineNamedStyle>,
}

/// One sheet in the outline (R217).
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineSheet {
    pub id: SheetId,
    pub name: String,
    pub hidden: bool,
    pub color: Option<String>,
    /// R222: locked by the owner.
    pub locked: bool,
}

/// One block in the outline: its layout's value (which holds its sheet,
/// R15), what its `data` holds, and that data's size and fields.
#[derive(Clone, Debug)]
pub struct OutlineBlock {
    pub id: BlockId,
    pub name: Option<String>,
    pub layout: Value,
    /// `data::NONE`, `GRID`, `TABLE`, `OTHER`, `LIST` or `ARRAY`.
    pub data: u8,
    pub rows: u32,
    pub columns: u32,
    pub fields: Vec<(FieldId, String)>,
    /// The block's Properties (R137): its keys that don't start with `_`,
    /// other than `data`, in the order they were added (R27).
    pub properties: Vec<String>,
    /// R155: a Table's filters, and the rows they hide by position, first
    /// to last.
    pub filters: Vec<RowFilter>,
    pub hidden: Vec<u32>,
    /// R220: every row height and column width set on a Grid or a Table
    /// at `data`, by position, in 8 px steps (R219). A Table's columns are
    /// its fields.
    pub row_sizes: Vec<(u32, u32)>,
    pub column_sizes: Vec<(u32, u32)>,
    /// R221: whether its `_locked` holds TRUE.
    pub locked: bool,
    /// R229: the style id each row and each column holds itself, by
    /// position: a Grid's lines, or a Table's rows and fields. A line with
    /// no look of its own isn't listed, and a cell's own style never is.
    pub row_styles: Vec<(u32, u32)>,
    pub column_styles: Vec<(u32, u32)>,
    /// R239: a Table's calculated fields, each with its formula's text.
    pub field_formulas: Vec<(FieldId, String)>,
}

/// What a block's `data` holds, in the outline.
pub(crate) mod data {
    pub(crate) const NONE: u8 = 0;
    pub(crate) const GRID: u8 = 1;
    pub(crate) const TABLE: u8 = 2;
    pub(crate) const OTHER: u8 = 3;
    /// R139.
    pub(crate) const LIST: u8 = 4;
    pub(crate) const ARRAY: u8 = 5;
}

/// One named item: its name and, when it holds a reference, the reference
/// or why it can't be sent. A value of its own is read with evaluate.
#[derive(Clone, Debug)]
pub struct OutlineName {
    pub id: NameId,
    pub name: String,
    pub reference: Option<Result<Reference, EngineError>>,
}

/// One look of the style dictionary (R60): its five Object parts and its
/// number format code.
#[derive(Clone, Debug)]
pub struct OutlineStyle {
    pub id: StyleId,
    pub parts: [Option<Object>; 5],
    pub number_format: Option<String>,
    /// R226: the named style it is based on.
    pub based_on: Option<NamedStyleId>,
}

/// One named style in the outline (R227), removed ones too.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineNamedStyle {
    pub id: NamedStyleId,
    pub name: String,
    pub look: StyleId,
    pub removed: bool,
}

pub(super) fn write_outline(w: &mut ByteWriter, outline: &Outline, keys: &Keys) -> Result<(), EngineError> {
    w.count(outline.blocks.len());
    for block in &outline.blocks {
        w.u64(block.id.0);
        write_optional_text(w, block.name.as_deref());
        write_value(w, &block.layout, keys)?;
        w.u8(block.data);
        w.u32(block.rows);
        w.u32(block.columns);
        write_fields(w, &block.fields);
        w.count(block.properties.len());
        for key in &block.properties {
            w.text(key);
        }
        write_filters(w, &block.filters, keys)?;
        w.count(block.hidden.len());
        for &row in &block.hidden {
            w.u32(one(row));
        }
        lines(w, &block.row_sizes);
        lines(w, &block.column_sizes);
        w.u8(u8::from(block.locked));
        lines(w, &block.row_styles);
        lines(w, &block.column_styles);
        write_field_formulas(w, &block.field_formulas);
    }
    w.count(outline.names.len());
    for item in &outline.names {
        w.u32(item.id.0);
        w.text(&item.name);
        match &item.reference {
            None => w.u8(0),
            Some(anchor) => {
                w.u8(1);
                write_anchor(w, anchor, keys);
            }
        }
    }
    w.count(outline.sheets.len());
    for sheet in &outline.sheets {
        w.u32(sheet.id.0);
        w.text(&sheet.name);
        w.u8(u8::from(sheet.hidden));
        write_optional_text(w, sheet.color.as_deref());
        w.u8(u8::from(sheet.locked));
    }
    w.count(outline.styles.len());
    for style in &outline.styles {
        w.u32(style.id.0);
        for part in &style.parts {
            match part {
                None => w.u8(0),
                Some(object) => {
                    w.u8(1);
                    write_object(w, object, keys)?;
                }
            }
        }
        write_optional_text(w, style.number_format.as_deref());
        w.u32(style.based_on.map_or(0, |id| id.0));
    }
    w.count(outline.validations.len());
    for (id, object) in &outline.validations {
        w.u32(id.0);
        write_object(w, object, keys)?;
    }
    w.count(outline.comments.len());
    for (id, anchor, object) in &outline.comments {
        w.u32(id.0);
        write_anchor(w, anchor, keys);
        write_object(w, object, keys)?;
    }
    write_object(w, &outline.settings, keys)?;
    w.count(outline.named_styles.len());
    for style in &outline.named_styles {
        w.u32(style.id.0);
        w.text(&style.name);
        w.u32(style.look.0);
        w.u8(u8::from(style.removed));
    }
    Ok(())
}

pub(super) fn read_outline(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Outline, EngineError> {
    let mut outline = Outline::default();
    for _ in 0..r.count(8)? {
        let id = BlockId(r.u64()?);
        let name = read_optional_text(r)?.map(str::to_string);
        let layout = read_value(r, keys)?;
        let data = r.u8()?;
        if data > data::ARRAY {
            return Err(malformed());
        }
        let (rows, columns) = (r.u32()?, r.u32()?);
        let fields = read_fields(r)?;
        let mut properties = Vec::new();
        for _ in 0..r.count(4)? {
            properties.push(r.text()?.to_string());
        }
        let filters = read_filters(r, keys)?;
        let mut hidden = Vec::new();
        for _ in 0..r.count(4)? {
            hidden.push(from_one(r.u32()?)?);
        }
        let row_sizes = read_lines(r)?;
        let column_sizes = read_lines(r)?;
        let locked = bool_byte(r)?;
        let row_styles = read_lines(r)?;
        let column_styles = read_lines(r)?;
        let field_formulas = read_field_formulas(r)?;
        outline.blocks.push(OutlineBlock {
            id,
            name,
            layout,
            data,
            rows,
            columns,
            fields,
            properties,
            filters,
            hidden,
            row_sizes,
            column_sizes,
            locked,
            row_styles,
            column_styles,
            field_formulas,
        });
    }
    for _ in 0..r.count(4)? {
        let id = NameId(r.u32()?);
        let name = r.text()?.to_string();
        let reference = if bool_byte(r)? {
            Some(read_anchor(r, keys)?)
        } else {
            None
        };
        outline.names.push(OutlineName { id, name, reference });
    }
    for _ in 0..r.count(4)? {
        let id = SheetId(r.u32()?);
        let name = r.text()?.to_string();
        let hidden = bool_byte(r)?;
        let color = read_optional_text(r)?.map(str::to_string);
        let locked = bool_byte(r)?;
        outline.sheets.push(OutlineSheet {
            id,
            name,
            hidden,
            color,
            locked,
        });
    }
    for _ in 0..r.count(4)? {
        let id = StyleId(r.u32()?);
        let mut parts = [None, None, None, None, None];
        for part in &mut parts {
            if bool_byte(r)? {
                *part = Some(read_object(r, keys)?);
            }
        }
        let number_format = read_optional_text(r)?.map(str::to_string);
        let based_on = Some(r.u32()?).filter(|&id| id != 0).map(NamedStyleId);
        outline.styles.push(OutlineStyle {
            id,
            parts,
            number_format,
            based_on,
        });
    }
    for _ in 0..r.count(4)? {
        let id = ValidationId(r.u32()?);
        outline.validations.push((id, read_object(r, keys)?));
    }
    for _ in 0..r.count(4)? {
        let id = CommentId(r.u32()?);
        let anchor = read_anchor(r, keys)?;
        outline.comments.push((id, anchor, read_object(r, keys)?));
    }
    outline.settings = read_object(r, keys)?;
    for _ in 0..r.count(13)? {
        outline.named_styles.push(OutlineNamedStyle {
            id: NamedStyleId(r.u32()?),
            name: r.text()?.to_string(),
            look: StyleId(r.u32()?),
            removed: bool_byte(r)?,
        });
    }
    Ok(outline)
}
