//! Names that belong to one sheet (Excel's "Scope: Sheet1"). Grid's names
//! are workbook-wide, so when several sheets each hold their own
//! `DiscRate`, only the first comes across, and the other sheets read the
//! wrong one. On its own sheet, a sheet's name that is a fixed reference or
//! a number is written out in place: `=DiscRate-0.0025` on Sheet2 becomes
//! `=Sheet2!$B$5-0.0025`. calamine doesn't give a name's sheet, so the
//! names are read from the workbook part here.

use std::io::Cursor;

use crate::tables::{attribute, part, tags};

/// Each sheet's own names, by the sheet's place in the workbook: the
/// name and what it stands for.
pub fn read(bytes: &[u8]) -> Vec<(usize, String, String)> {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    let Some(workbook) = part(&mut zip, "xl/workbook.xml") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (at, _) in workbook.match_indices("<definedName ") {
        let rest = &workbook[at..];
        let Some(open_end) = rest.find('>') else {
            continue;
        };
        let tag = &rest[..open_end];
        let (Some(name), Some(sheet)) = (
            attribute(tag, "name"),
            attribute(tag, "localSheetId").and_then(|s| s.parse::<usize>().ok()),
        ) else {
            continue;
        };
        let Some(close) = rest.find("</definedName>") else {
            continue;
        };
        let text = unescape(&rest[open_end + 1..close]);
        if fixed(&text) {
            out.push((sheet, unescape(name), text));
        }
    }
    out
}

/// The sheet names in the workbook part, in order (what `localSheetId`
/// counts).
pub fn sheet_order(bytes: &[u8]) -> Vec<String> {
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Vec::new();
    };
    let Some(workbook) = part(&mut zip, "xl/workbook.xml") else {
        return Vec::new();
    };
    tags(&workbook, "sheet")
        .filter_map(|s| attribute(s, "name").map(unescape))
        .collect()
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Whether a name stands for something that doesn't depend on the cell
/// reading it: a number, or a reference fixed with `$` on a named sheet.
fn fixed(text: &str) -> bool {
    if text.parse::<f64>().is_ok() {
        return true;
    }
    let Some((sheet, cells)) = text.rsplit_once('!') else {
        return false;
    };
    let sheet_ok = if let Some(q) = sheet.strip_prefix('\'') {
        q.ends_with('\'') && !q.starts_with('[')
    } else {
        !sheet.is_empty()
            && sheet
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
    };
    let absolute = |cell: &str| {
        let Some(c) = cell.strip_prefix('$') else {
            return false;
        };
        let letters = c.bytes().take_while(u8::is_ascii_alphabetic).count();
        let Some(row) = c[letters..].strip_prefix('$') else {
            return false;
        };
        letters > 0 && !row.is_empty() && row.bytes().all(|b| b.is_ascii_digit())
    };
    sheet_ok && cells.split(':').count() <= 2 && cells.split(':').all(absolute)
}

/// The formula with each of `names` (outside quotes, not a function or a
/// sheet name) written out. Answers the text and how many were.
pub fn write_out(formula: &str, names: &[(String, String)]) -> (String, usize) {
    let mut out = String::with_capacity(formula.len());
    let mut count = 0;
    let mut word = String::new();
    let mut in_string = false;
    let mut chars = formula.chars().peekable();
    let flush = |word: &mut String, out: &mut String, next: Option<char>, count: &mut usize| {
        if !word.is_empty() {
            let prev = out.chars().last();
            let found = names.iter().find(|(n, _)| n.eq_ignore_ascii_case(word));
            match found {
                Some((_, text))
                    if next != Some('(')
                        && next != Some('!')
                        && prev != Some('!')
                        && prev != Some('[') =>
                {
                    out.push('(');
                    out.push_str(text);
                    out.push(')');
                    *count += 1;
                }
                _ => out.push_str(word),
            }
            word.clear();
        }
    };
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c.is_alphanumeric() || c == '_' || c == '.' || c == '\\' || c == '$' {
            word.push(c);
            continue;
        }
        flush(&mut word, &mut out, Some(c), &mut count);
        if c == '\'' {
            // A quoted sheet name: copied as it is.
            out.push(c);
            for d in chars.by_ref() {
                out.push(d);
                if d == '\'' {
                    break;
                }
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
    }
    flush(&mut word, &mut out, None, &mut count);
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheets_own_names_are_written_out() {
        assert!(fixed("Sheet2!$B$5"));
        assert!(fixed("'My Sheet'!$B$5:$C$9"));
        assert!(fixed("0.05"));
        assert!(!fixed("Sheet2!B5"));
        assert!(!fixed("'[1]Rates'!$B$5"));
        assert!(!fixed("OFFSET(Sheet2!$A$1,0,0)"));
        let names = vec![("DiscRate".to_string(), "Sheet2!$B$5".to_string())];
        assert_eq!(
            write_out("DiscRate-0.0025+discrate*2", &names),
            ("(Sheet2!$B$5)-0.0025+(Sheet2!$B$5)*2".to_string(), 2)
        );
        assert_eq!(
            write_out(
                "\"DiscRate\"&Other!DiscRate&'DiscRate'!A1&DiscRate2",
                &names
            )
            .1,
            0
        );
    }
}
