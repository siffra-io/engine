//! Excel tables (Insert > Table), read from the xlsx parts: which sheet each
//! sits on and the range it covers (step 3, pass 1). calamine gives a table
//! only together with all its cells, so the parts are read here.

use std::io::{Cursor, Read};

use crate::regions::Box2;

/// One Excel table: the sheet (by its name), its name, and its range,
/// header and total rows included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub sheet: String,
    pub name: String,
    pub area: Box2,
    pub header_rows: u32,
    pub total_rows: u32,
}

pub(crate) fn part(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut file = zip.by_name(name).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

/// The value of `name="..."` inside one XML tag.
pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

/// Every `<name ...>` tag in some XML.
pub(crate) fn tags<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    let open = format!("<{name} ");
    xml.match_indices(&open)
        .filter_map(move |(at, _)| xml[at..].find('>').map(|end| &xml[at..at + end]))
        .collect::<Vec<_>>()
        .into_iter()
}

/// `B2` as (row, column) from 0.
pub(crate) fn cell(text: &str) -> Option<(u32, u32)> {
    let letters: String = text.chars().take_while(char::is_ascii_alphabetic).collect();
    let digits = &text[letters.len()..];
    let mut column = 0u32;
    for c in letters.chars() {
        column = column * 26 + (c.to_ascii_uppercase() as u32 - 'A' as u32 + 1);
    }
    let row: u32 = digits.parse().ok()?;
    Some((row.checked_sub(1)?, column.checked_sub(1)?))
}

/// A part's path from a relationship target, relative to `xl/` or `xl/worksheets/`.
pub(crate) fn resolve(base: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_string();
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    for piece in target.split('/') {
        match piece {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// The Excel tables of an xlsx, or none when it holds none or can't be read.
pub fn read(bytes: &[u8]) -> Vec<Table> {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    if !zip
        .file_names()
        .any(|n| n.is_ok_and(|n| n.starts_with("xl/tables/")))
    {
        return Vec::new();
    }
    let (Some(workbook), Some(rels)) = (
        part(&mut zip, "xl/workbook.xml"),
        part(&mut zip, "xl/_rels/workbook.xml.rels"),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sheet in tags(&workbook, "sheet") {
        let (Some(name), Some(id)) = (attribute(sheet, "name"), attribute(sheet, "r:id")) else {
            continue;
        };
        let Some(target) = tags(&rels, "Relationship")
            .find(|r| attribute(r, "Id") == Some(id))
            .and_then(|r| attribute(r, "Target"))
        else {
            continue;
        };
        let path = resolve("xl", target);
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", &path));
        let Some(sheet_rels) = part(&mut zip, &format!("{folder}/_rels/{file}.rels")) else {
            continue;
        };
        for rel in tags(&sheet_rels, "Relationship")
            .filter(|r| attribute(r, "Type").is_some_and(|t| t.ends_with("/table")))
        {
            let Some(target) = attribute(rel, "Target") else {
                continue;
            };
            let Some(xml) = part(&mut zip, &resolve(folder, target)) else {
                continue;
            };
            let Some(head) = tags(&xml, "table").next() else {
                continue;
            };
            let Some((a, b)) = attribute(head, "ref").and_then(|r| r.split_once(':')) else {
                continue;
            };
            let (Some(a), Some(b)) = (cell(a), cell(b)) else {
                continue;
            };
            out.push(Table {
                sheet: name.replace("&amp;", "&").replace("&apos;", "'"),
                name: attribute(head, "displayName")
                    .or(attribute(head, "name"))
                    .unwrap_or_default()
                    .to_string(),
                area: Box2 {
                    rows: (a.0, b.0),
                    columns: (a.1, b.1),
                },
                header_rows: attribute(head, "headerRowCount")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(1),
                total_rows: attribute(head, "totalsRowCount")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cells_and_paths() {
        assert_eq!(cell("B2"), Some((1, 1)));
        assert_eq!(cell("AA10"), Some((9, 26)));
        assert_eq!(
            resolve("xl", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve("xl/worksheets", "../tables/table1.xml"),
            "xl/tables/table1.xml"
        );
        assert_eq!(
            attribute("<table id=\"1\" ref=\"A1:C9\"", "ref"),
            Some("A1:C9")
        );
    }
}
