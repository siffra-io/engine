//! Reads a workbook's cells: each filled cell's last value (what Excel saved)
//! and its formula text. Reads from bytes only, so the same code runs in
//! the browser later.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use calamine::{
    Data, DataRef, Reader, SheetType, Xlsx, XlsxFormulaMetadata, open_workbook_auto_from_rs,
};

/// A value as Excel saved it.
#[derive(Clone, Debug, PartialEq)]
pub enum Plain {
    Number(f64),
    Text(String),
    Boolean(bool),
    /// Excel's error text, such as `#N/A`.
    Error(String),
    /// A number in a date or time format: the serial (days since
    /// 1899-12-30).
    Serial(f64),
    /// A number in an elapsed-time format such as `[h]:mm`: days.
    Duration(f64),
}

/// A filled cell of a sheet. Rows and columns count from 0.
#[derive(Clone, Debug)]
pub struct Cell {
    pub row: u32,
    pub column: u32,
    /// The last value: for a formula, Excel's last result.
    pub value: Option<Plain>,
    /// The formula text, without its `=`.
    pub formula: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub name: String,
    /// Sorted by row, then column.
    pub cells: Vec<Cell>,
    /// Each cell with a style that sets something, filled or not: row,
    /// column and the style id (an index into `Book::looks`). Sorted.
    pub styled: Vec<(u32, u32, usize)>,
    /// What the sheet's part holds besides cells (xlsx only).
    pub parts: crate::parts::SheetParts,
}

/// What a workbook holds that the importer reads.
#[derive(Clone, Debug, Default)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    /// Defined names: name and formula text.
    pub names: Vec<(String, String)>,
    /// Sheets that hold no cells (chart sheets, dialog sheets): their names.
    pub other_sheets: Vec<String>,
    /// Excel tables, by the index of their sheet in `sheets`.
    pub tables: Vec<(usize, crate::tables::Table)>,
    /// Cells of array formulas over several cells, each given its own
    /// `INDEX(...)`: how many.
    pub array_cells: usize,
    /// A sheet's own names written out on that sheet: how many.
    pub local_names: usize,
    /// The workbook's cell styles as Grid looks, by Excel's style id.
    pub looks: Vec<crate::looks::Converted>,
}

fn plain(data: &Data) -> Option<Plain> {
    Some(match data {
        Data::Empty => return None,
        Data::Int(n) => Plain::Number(*n as f64),
        Data::Float(f) if f.is_finite() => Plain::Number(*f),
        Data::Float(_) => return None,
        Data::String(s) if s.is_empty() => return None,
        Data::String(s) => Plain::Text(s.replace('\r', "")),
        Data::Bool(b) => Plain::Boolean(*b),
        Data::DateTime(d) if d.is_duration() => Plain::Duration(d.as_f64()),
        Data::DateTime(d) => Plain::Serial(d.as_f64()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => Plain::Text(s.clone()),
        Data::Error(e) => Plain::Error(e.to_string()),
    })
}

fn plain_ref(data: &DataRef<'_>) -> Option<Plain> {
    Some(match data {
        DataRef::Empty => return None,
        DataRef::Int(n) => Plain::Number(*n as f64),
        DataRef::Float(f) if f.is_finite() => Plain::Number(*f),
        DataRef::Float(_) => return None,
        DataRef::String(s) if s.is_empty() => return None,
        DataRef::SharedString("") => return None,
        DataRef::String(s) => Plain::Text(s.replace('\r', "")),
        DataRef::SharedString(s) => Plain::Text(s.replace('\r', "")),
        DataRef::Bool(b) => Plain::Boolean(*b),
        DataRef::DateTime(d) if d.is_duration() => Plain::Duration(d.as_f64()),
        DataRef::DateTime(d) => Plain::Serial(d.as_f64()),
        DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => Plain::Text(s.clone()),
        DataRef::Error(e) => Plain::Error(e.to_string()),
    })
}

/// Reads a workbook (xlsx, xlsm, xlsb or xls) from its bytes.
pub fn read(bytes: &[u8]) -> Result<Book, String> {
    if bytes.starts_with(b"PK")
        && let Ok(book) = read_xlsx(bytes)
    {
        return Ok(book);
    }
    read_any(bytes)
}

/// An xlsx or xlsm workbook, read cell by cell. A shared formula is moved
/// from its anchor cell, as Excel does: calamine (0.38) moved it from the
/// top-left of its range, which is wrong when the anchor isn't there.
fn read_xlsx(bytes: &[u8]) -> Result<Book, String> {
    let mut file = Xlsx::new(Cursor::new(bytes.to_vec())).map_err(|e| e.to_string())?;
    let mut book = Book {
        names: file.defined_names().to_vec(),
        ..Book::default()
    };
    let metadata: Vec<(String, SheetType)> = file
        .sheets_metadata()
        .iter()
        .map(|s| (s.name.clone(), s.typ))
        .collect();
    let parts = crate::parts::read(bytes);
    let order = crate::locals::sheet_order(bytes);
    let locals = crate::locals::read(bytes);
    for (name, typ) in metadata {
        if typ != SheetType::WorkSheet {
            book.other_sheets.push(name);
            continue;
        }
        let mut cells: BTreeMap<(u32, u32), Cell> = BTreeMap::new();
        let mut anchors: HashMap<usize, ((u32, u32), String)> = HashMap::new();
        let mut derived: Vec<((u32, u32), usize)> = Vec::new();
        {
            let mut reader = file
                .worksheet_cells_reader(&name)
                .map_err(|e| e.to_string())?;
            while let Some(record) = reader
                .next_cell_with_formula_metadata()
                .map_err(|e| e.to_string())?
            {
                let (row, column) = record.pos;
                let formula = match record.formula {
                    Some(XlsxFormulaMetadata::Normal { formula }) => Some(formula),
                    Some(XlsxFormulaMetadata::Shared {
                        shared_index,
                        formula,
                        ..
                    }) => {
                        anchors.insert(shared_index, ((row, column), formula.clone()));
                        Some(formula)
                    }
                    Some(XlsxFormulaMetadata::SharedDerived { shared_index }) => {
                        derived.push(((row, column), shared_index));
                        None
                    }
                    _ => None,
                };
                let value = plain_ref(&record.value);
                let formula = formula.filter(|f| !f.is_empty());
                if value.is_some() || formula.is_some() {
                    cells.insert(
                        (row, column),
                        Cell {
                            row,
                            column,
                            value,
                            formula,
                        },
                    );
                }
            }
        }
        let mut styled = Vec::new();
        {
            let mut reader = file
                .worksheet_cells_reader(&name)
                .map_err(|e| e.to_string())?;
            if book.looks.is_empty() {
                let palette = reader.styles();
                let base = palette.first().and_then(|s| s.font.clone());
                book.looks = palette
                    .iter()
                    .map(|s| crate::looks::convert(s, base.as_ref()))
                    .collect();
            }
            while let Some((row, column, id)) = reader.next_style_id().map_err(|e| e.to_string())? {
                if book.looks.get(id).is_some_and(|l| l.styled) {
                    styled.push((row, column, id));
                }
            }
        }
        styled.sort_unstable();
        for ((row, column), index) in derived {
            let Some(((r0, c0), text)) = anchors.get(&index) else {
                continue;
            };
            let text = crate::refs::shift(
                text,
                i64::from(row) - i64::from(*r0),
                i64::from(column) - i64::from(*c0),
            );
            let cell = cells.entry((row, column)).or_insert(Cell {
                row,
                column,
                value: None,
                formula: None,
            });
            cell.formula = Some(text);
        }
        let own: Vec<(String, String)> = locals
            .iter()
            .filter(|(sheet, _, _)| order.get(*sheet) == Some(&name))
            .map(|(_, n, f)| (n.clone(), f.clone()))
            .collect();
        if !own.is_empty() {
            for cell in cells.values_mut() {
                if let Some(f) = &cell.formula {
                    let (text, n) = crate::locals::write_out(f, &own);
                    if n > 0 {
                        cell.formula = Some(text);
                        book.local_names += n;
                    }
                }
            }
        }
        for area in parts.get(&name).into_iter().flat_map(|p| &p.arrays) {
            let Some(formula) = cells
                .get(&(area.rows.0, area.columns.0))
                .and_then(|c| c.formula.clone())
            else {
                continue;
            };
            for row in area.rows.0..=area.rows.1 {
                for column in area.columns.0..=area.columns.1 {
                    let cell = cells.entry((row, column)).or_insert(Cell {
                        row,
                        column,
                        value: None,
                        formula: None,
                    });
                    cell.formula = Some(crate::arrays::one_cell(&formula, area, row, column));
                    book.array_cells += 1;
                }
            }
        }
        let sheet_parts = parts.get(&name).cloned().unwrap_or_default();
        book.sheets.push(Sheet {
            name,
            cells: cells.into_values().collect(),
            styled,
            parts: sheet_parts,
        });
    }
    for table in crate::tables::read(bytes) {
        if let Some(index) = book.sheets.iter().position(|s| s.name == table.sheet) {
            book.tables.push((index, table));
        }
    }
    Ok(book)
}

/// Any other workbook calamine reads (xls, xlsb).
fn read_any(bytes: &[u8]) -> Result<Book, String> {
    let mut book_file =
        open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(|e| e.to_string())?;
    let mut book = Book {
        names: book_file.defined_names().to_vec(),
        ..Book::default()
    };
    let metadata: Vec<(String, SheetType)> = book_file
        .sheets_metadata()
        .iter()
        .map(|s| (s.name.clone(), s.typ))
        .collect();
    for (name, typ) in metadata {
        if typ != SheetType::WorkSheet {
            book.other_sheets.push(name);
            continue;
        }
        let mut cells: BTreeMap<(u32, u32), Cell> = BTreeMap::new();
        if let Ok(range) = book_file.worksheet_range(&name)
            && let Some((r0, c0)) = range.start()
        {
            for (r, c, data) in range.used_cells() {
                let (row, column) = (r0 + r as u32, c0 + c as u32);
                if let Some(value) = plain(data) {
                    cells.insert(
                        (row, column),
                        Cell {
                            row,
                            column,
                            value: Some(value),
                            formula: None,
                        },
                    );
                }
            }
        }
        if let Ok(range) = book_file.worksheet_formula(&name)
            && let Some((r0, c0)) = range.start()
        {
            for (r, c, text) in range.used_cells() {
                if text.is_empty() {
                    continue;
                }
                let (row, column) = (r0 + r as u32, c0 + c as u32);
                let cell = cells.entry((row, column)).or_insert(Cell {
                    row,
                    column,
                    value: None,
                    formula: None,
                });
                cell.formula = Some(text.strip_prefix('=').unwrap_or(text).to_string());
            }
        }
        book.sheets.push(Sheet {
            name,
            cells: cells.into_values().collect(),
            styled: Vec::new(),
            parts: crate::parts::SheetParts::default(),
        });
    }
    // calamine reads a reference to another workbook's sheet in an xls as a
    // reference to this workbook's sheet at the same place, or to `#REF`
    // when there is none: such a reference reads an empty sheet, or comes
    // out as `#REF!A1`. Both are written as references to another workbook.
    let empty: Vec<String> = book
        .sheets
        .iter()
        .filter(|s| s.cells.is_empty())
        .map(|s| s.name.clone())
        .collect();
    for sheet in &mut book.sheets {
        for cell in &mut sheet.cells {
            if let Some(f) = &cell.formula {
                cell.formula = Some(outside(f, &empty));
            }
        }
    }
    Ok(book)
}

/// A formula with each reference to a sheet in `empty`, and each `#REF!A1`,
/// written as a reference to another workbook (`'[0]Sheet3'!A1`). Text in
/// quotes is left as it is.
fn outside(formula: &str, empty: &[String]) -> String {
    let mut out = String::with_capacity(formula.len());
    let mut rest = formula;
    while let Some(c) = rest.chars().next() {
        if c == '"' {
            let end = rest[1..].find('"').map_or(rest.len(), |e| e + 2);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let word_start = !out.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.');
        if word_start {
            let after_cell = |r: &str| {
                let r = r.trim_start_matches('$');
                r.starts_with(|c: char| c.is_ascii_alphabetic())
            };
            if let Some(r) = rest.strip_prefix("#REF!")
                && after_cell(r)
            {
                out.push_str("'[0]#REF'!");
                rest = r;
                continue;
            }
            if let Some(name) = empty.iter().find(|n| {
                let plain = rest
                    .strip_prefix(n.as_str())
                    .and_then(|r| r.strip_prefix('!'));
                let quoted = rest
                    .strip_prefix('\'')
                    .and_then(|r| r.strip_prefix(n.replace('\'', "''").as_str()))
                    .and_then(|r| r.strip_prefix("'!"));
                plain.or(quoted).is_some_and(after_cell)
            }) {
                let quoted = rest.starts_with('\'');
                let skip = if quoted {
                    name.replace('\'', "''").len() + 3
                } else {
                    name.len() + 1
                };
                out.push_str(&format!("'[0]{}'!", name.replace('\'', "''")));
                rest = &rest[skip..];
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xls_references_outside_the_workbook() {
        let empty = vec!["Sheet3".to_string(), "Old's".to_string()];
        assert_eq!(outside("Sheet3!A1+B2", &empty), "'[0]Sheet3'!A1+B2");
        assert_eq!(outside("'Old''s'!$B$2", &empty), "'[0]Old''s'!$B$2");
        assert_eq!(outside("#REF!C1*2", &empty), "'[0]#REF'!C1*2");
        assert_eq!(outside("#REF!+1", &empty), "#REF!+1");
        assert_eq!(
            outside("MySheet3!A1&\"Sheet3!A1\"", &empty),
            "MySheet3!A1&\"Sheet3!A1\""
        );
        assert_eq!(outside("Sheet1!A1", &empty), "Sheet1!A1");
    }
}
