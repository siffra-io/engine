//! What a sheet's own part holds besides its cells, read from the xlsx
//! because calamine doesn't give it (step 5): array formula ranges, column
//! widths and row heights, hidden lines, frozen panes, merged cells, data
//! validation and comments.

use std::collections::HashMap;
use std::io::Cursor;

use crate::regions::Box2;
use crate::tables::{attribute, cell, part, resolve, tags};

/// A range of columns with its width, in Excel's characters.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns {
    /// From 0, both ends included.
    pub first: u32,
    pub last: u32,
    pub width: Option<f64>,
    pub hidden: bool,
}

/// A row with its height, in points.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub row: u32,
    pub height: Option<f64>,
    pub hidden: bool,
}

/// One `<dataValidation>`: its ranges and attributes, and its formulas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Validation {
    pub ranges: Vec<Box2>,
    pub kind: String,
    pub operator: String,
    pub allow_blank: bool,
    /// Excel's attribute is inverted: true hides the arrow.
    pub hide_dropdown: bool,
    pub error_style: String,
    /// Whether Excel stops or warns on a wrong value at all.
    pub show_error: bool,
    pub prompt: Option<String>,
    pub error: Option<String>,
    pub formula1: Option<String>,
    pub formula2: Option<String>,
}

/// One legacy comment (a note): its cell, author and text.
#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub row: u32,
    pub column: u32,
    pub author: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct SheetParts {
    pub arrays: Vec<Box2>,
    pub columns: Vec<Columns>,
    pub rows: Vec<Row>,
    /// The sheet's default row height in points and column width in
    /// characters, when it says.
    pub default_row: Option<f64>,
    pub default_column: Option<f64>,
    /// How many of the sheet's first rows and columns are frozen.
    pub frozen: (u32, u32),
    pub merged: usize,
    pub validations: Vec<Validation>,
    pub comments: Vec<Comment>,
}

/// Each worksheet's parts, by sheet name.
pub fn read(bytes: &[u8]) -> HashMap<String, SheetParts> {
    let mut out = HashMap::new();
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return out;
    };
    let (Some(workbook), Some(rels)) = (
        part(&mut zip, "xl/workbook.xml"),
        part(&mut zip, "xl/_rels/workbook.xml.rels"),
    ) else {
        return out;
    };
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
        let Some(xml) = part(&mut zip, &path) else {
            continue;
        };
        let mut parts = sheet_parts(&xml);
        let (folder, file) = path.rsplit_once('/').unwrap_or(("", &path));
        if let Some(sheet_rels) = part(&mut zip, &format!("{folder}/_rels/{file}.rels")) {
            for rel in tags(&sheet_rels, "Relationship")
                .filter(|r| attribute(r, "Type").is_some_and(|t| t.ends_with("/comments")))
            {
                if let Some(xml) =
                    attribute(rel, "Target").and_then(|t| part(&mut zip, &resolve(folder, t)))
                {
                    parts.comments.extend(comments(&xml));
                }
            }
        }
        out.insert(unescape(name), parts);
    }
    out
}

/// When the workbook was last saved (`docProps/core.xml`), in ms since
/// 1970 UTC: the time an imported comment carries, as Excel's notes have
/// none of their own.
pub fn modified(bytes: &[u8]) -> Option<f64> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let core = part(&mut zip, "docProps/core.xml")?;
    let at = core.find("<dcterms:modified")?;
    let start = at + core[at..].find('>')? + 1;
    let text = &core[start..start + core[start..].find('<')?];
    // 2001-05-12T15:22:00Z
    let n = |a: usize, b: usize| text.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, min, s) = (
        n(11, 13).unwrap_or(0),
        n(14, 16).unwrap_or(0),
        n(17, 19).unwrap_or(0),
    );
    // Days from 1970 to the date (proleptic Gregorian).
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + h * 3600 + min * 60 + s) * 1000) as f64)
}

pub(crate) fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#10;", "\n")
        .replace("&#13;", "")
        .replace("&amp;", "&")
}

fn flag(tag: &str, name: &str) -> bool {
    matches!(attribute(tag, name), Some("1" | "true"))
}

fn number(tag: &str, name: &str) -> Option<f64> {
    attribute(tag, name).and_then(|n| n.parse().ok())
}

/// The text between `<name ...>` (or `<name>`) and `</name>` after `from`.
fn inner<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = xml.find(&format!("<{name}"))?;
    let start = open + xml[open..].find('>')? + 1;
    if xml[..start].ends_with("/>") {
        return None;
    }
    let end = start + xml[start..].find(&format!("</{name}>"))?;
    Some(&xml[start..end])
}

/// A range list such as `A1:B9 D4`, from 0.
fn ranges(sqref: &str) -> Vec<Box2> {
    sqref
        .split_whitespace()
        .filter_map(|r| {
            let (a, b) = r.split_once(':').unwrap_or((r, r));
            let (a, b) = (cell(a)?, cell(b)?);
            Some(Box2 {
                rows: (a.0.min(b.0), a.0.max(b.0)),
                columns: (a.1.min(b.1), a.1.max(b.1)),
            })
        })
        .collect()
}

/// How many of the sheet's first rows and columns are frozen, in its first
/// view. A pane that is only split freezes nothing. `ySplit` counts the rows
/// from the first one the view shows, hidden ones too, so a view that was
/// scrolled when it was frozen starts at its own `topLeftCell`. Columns the
/// same. (All 8,358 frozen sheets of the Enron corpus agree, 525 of them
/// scrolled.)
fn frozen(xml: &str) -> (u32, u32) {
    let first = inner(xml, "sheetViews").and_then(|views| {
        let view = tags(views, "sheetView").next()?;
        let inside = views.split("</sheetView>").next()?;
        // A view closed in its own tag holds no pane.
        (!view.ends_with('/')).then_some((view, tags(inside, "pane").next()?))
    });
    let Some((view, pane)) = first else {
        return (0, 0);
    };
    if !matches!(attribute(pane, "state"), Some("frozen" | "frozenSplit")) {
        return (0, 0);
    }
    let top = attribute(view, "topLeftCell")
        .and_then(cell)
        .unwrap_or((0, 0));
    let last = |start: u32, split: &str, most: u32| match number(pane, split) {
        Some(lines) if lines >= 1.0 => start.saturating_add(lines as u32).min(most),
        _ => 0,
    };
    (
        last(top.0, "ySplit", 1_048_576),
        last(top.1, "xSplit", 16_384),
    )
}

fn sheet_parts(xml: &str) -> SheetParts {
    let mut out = SheetParts {
        frozen: frozen(xml),
        ..SheetParts::default()
    };
    for f in tags(xml, "f") {
        if attribute(f, "t") != Some("array") {
            continue;
        }
        if let Some(area) = attribute(f, "ref")
            .map(ranges)
            .and_then(|r| r.into_iter().next())
            && (area.rows.0 != area.rows.1 || area.columns.0 != area.columns.1)
        {
            out.arrays.push(area);
        }
    }
    if let Some(format) = tags(xml, "sheetFormatPr").next() {
        out.default_row = number(format, "defaultRowHeight");
        out.default_column = number(format, "defaultColWidth")
            .or_else(|| number(format, "baseColWidth").map(|b| b + 8.0 / 7.0));
    }
    for c in tags(xml, "col") {
        let (Some(min), Some(max)) = (number(c, "min"), number(c, "max")) else {
            continue;
        };
        if min < 1.0 || max < min {
            continue;
        }
        out.columns.push(Columns {
            first: min as u32 - 1,
            last: (max as u32).min(16_384) - 1,
            width: flag(c, "customWidth")
                .then(|| number(c, "width"))
                .flatten()
                .or_else(|| number(c, "width")),
            hidden: flag(c, "hidden"),
        });
    }
    for r in tags(xml, "row") {
        let Some(row) = number(r, "r").filter(|&n| n >= 1.0) else {
            continue;
        };
        let height = flag(r, "customHeight").then(|| number(r, "ht")).flatten();
        let hidden = flag(r, "hidden");
        if height.is_some() || hidden {
            out.rows.push(Row {
                row: row as u32 - 1,
                height,
                hidden,
            });
        }
    }
    out.merged = tags(xml, "mergeCell").count();
    let mut rest = xml;
    while let Some(at) = rest.find("<dataValidation ") {
        let block = &rest[at..];
        let end = block.find("</dataValidation>").map_or_else(
            || block.find("/>").map_or(block.len(), |e| e + 2),
            |e| e + "</dataValidation>".len(),
        );
        let whole = &block[..end];
        let tag = &whole[..whole.find('>').unwrap_or(whole.len())];
        out.validations.push(Validation {
            ranges: attribute(tag, "sqref").map(ranges).unwrap_or_default(),
            kind: attribute(tag, "type").unwrap_or("none").to_string(),
            operator: attribute(tag, "operator").unwrap_or("between").to_string(),
            allow_blank: flag(tag, "allowBlank"),
            hide_dropdown: flag(tag, "showDropDown"),
            error_style: attribute(tag, "errorStyle").unwrap_or("stop").to_string(),
            show_error: flag(tag, "showErrorMessage"),
            prompt: attribute(tag, "prompt").map(unescape),
            error: attribute(tag, "error").map(unescape),
            formula1: inner(whole, "formula1").map(unescape),
            formula2: inner(whole, "formula2").map(unescape),
        });
        rest = &block[end..];
    }
    out
}

/// The comments of one comments part.
fn comments(xml: &str) -> Vec<Comment> {
    let authors: Vec<String> = inner(xml, "authors")
        .map(|a| {
            a.split("<author>")
                .skip(1)
                .map(|s| unescape(s.split("</author>").next().unwrap_or_default()))
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for piece in xml.split("<comment ").skip(1) {
        let tag = &piece[..piece.find('>').unwrap_or(piece.len())];
        let Some((row, column)) = attribute(&format!(" {tag}"), "ref").and_then(cell) else {
            continue;
        };
        let author = attribute(&format!(" {tag}"), "authorId")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| authors.get(i).cloned())
            .unwrap_or_default();
        let body = piece.split("</comment>").next().unwrap_or_default();
        // Every run's text, in order.
        let mut text = String::new();
        for t in body.split("<t").skip(1) {
            let Some(open_end) = t.find('>') else {
                continue;
            };
            if t[..open_end].ends_with('/') || !(t.starts_with('>') || t.starts_with(' ')) {
                continue;
            }
            let rest = &t[open_end + 1..];
            text.push_str(&unescape(rest.split("</t>").next().unwrap_or_default()));
        }
        out.push(Comment {
            row,
            column,
            author,
            text,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_saved_time() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "docProps/core.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        std::io::Write::write_all(
            &mut zip,
            br#"<cp:coreProperties><dcterms:modified xsi:type="dcterms:W3CDTF">2001-05-12T15:22:00Z</dcterms:modified></cp:coreProperties>"#,
        )
        .unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        assert_eq!(modified(&bytes), Some(989_680_920_000.0));
    }

    #[test]
    fn reads_frozen_panes() {
        let view = |view: &str, pane: &str| {
            frozen(&format!(
                "<worksheet><sheetViews><sheetView{view} workbookViewId=\"0\"><pane{pane}/>\
                 <selection/></sheetView></sheetViews><sheetData/></worksheet>"
            ))
        };
        let state = " state=\"frozen\"";
        assert_eq!(view("", &format!(" ySplit=\"1\"{state}")), (1, 0));
        assert_eq!(view("", &format!(" xSplit=\"2\"{state}")), (0, 2));
        // The lower pane's own scroll says nothing about the frozen part.
        assert_eq!(
            view(
                "",
                &format!(" xSplit=\"1\" ySplit=\"10\" topLeftCell=\"B47\"{state}")
            ),
            (10, 1)
        );
        // Scrolled when it was frozen: as in the corpus's Vol Book, whose
        // right pane starts at I1, and Texas Desk, whose lower one at A10.
        assert_eq!(
            view(
                " topLeftCell=\"B1\"",
                &format!(" xSplit=\"7\" ySplit=\"2\" topLeftCell=\"J103\"{state}")
            ),
            (2, 8)
        );
        assert_eq!(
            view(
                " topLeftCell=\"A4\"",
                &format!(" xSplit=\"2\" ySplit=\"6\"{state}")
            ),
            (9, 2)
        );
        // Scrolled along an axis that isn't frozen.
        assert_eq!(
            view(" topLeftCell=\"D1\"", &format!(" ySplit=\"3\"{state}")),
            (3, 0)
        );
        assert_eq!(view("", " ySplit=\"1\" state=\"frozenSplit\""), (1, 0));
        // A split that isn't frozen, in twentieths of a point.
        assert_eq!(view("", " ySplit=\"2400\""), (0, 0));
        assert_eq!(view("", " ySplit=\"2400\" state=\"split\""), (0, 0));
        // Another window's view, or a custom view, doesn't count.
        assert_eq!(
            frozen(
                "<worksheet><sheetViews><sheetView workbookViewId=\"0\"/><sheetView workbookViewId=\"1\">\
                 <pane ySplit=\"1\" state=\"frozen\"/></sheetView></sheetViews><customSheetViews>\
                 <customSheetView><pane ySplit=\"4\" state=\"frozen\"/></customSheetView></customSheetViews></worksheet>"
            ),
            (0, 0)
        );
        assert_eq!(frozen("<worksheet><sheetData/></worksheet>"), (0, 0));
    }

    #[test]
    fn reads_sizes_validation_and_comments() {
        let xml = r#"<worksheet><sheetFormatPr defaultRowHeight="15"/><cols><col min="2" max="3" width="20.5" customWidth="1"/><col min="5" max="5" width="9" hidden="1"/></cols><sheetData><row r="2" ht="30" customHeight="1"><c r="B2"><f t="array" ref="B2:C3">X</f></c></row><row r="4" hidden="1"/></sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells><dataValidations><dataValidation type="list" allowBlank="1" sqref="D2:D9 F1"><formula1>"Yes,No"</formula1></dataValidation></dataValidations></worksheet>"#;
        let p = sheet_parts(xml);
        assert_eq!(p.arrays.len(), 1);
        assert_eq!(p.default_row, Some(15.0));
        assert_eq!(p.columns[0].first, 1);
        assert_eq!(p.columns[0].width, Some(20.5));
        assert!(p.columns[1].hidden);
        assert_eq!(p.rows.len(), 2);
        assert_eq!(p.rows[0].height, Some(30.0));
        assert_eq!(p.merged, 1);
        assert_eq!(p.validations[0].kind, "list");
        assert_eq!(p.validations[0].ranges.len(), 2);
        assert_eq!(p.validations[0].formula1.as_deref(), Some("\"Yes,No\""));
        let c = comments(
            r#"<comments><authors><author>Kay</author></authors><commentList><comment ref="C4" authorId="0"><text><r><t>Kay:</t></r><r><t xml:space="preserve"> check</t></r></text></comment></commentList></comments>"#,
        );
        assert_eq!(
            c,
            vec![Comment {
                row: 3,
                column: 2,
                author: "Kay".into(),
                text: "Kay: check".into()
            }]
        );
    }
}
