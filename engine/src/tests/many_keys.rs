//! R247: one lookup with many keys: the index it makes for itself must give what
//! searching for each key by itself gives.

use super::formula_lookups::value;
use super::wire::Page;
use crate::*;

const ROWS: u32 = 80;

/// The searched column: numbers, text in either case, TRUE, dates, errors,
/// a formula, blanks, and values that come back further down.
fn searched(row: u32) -> String {
    match row % 9 {
        0 => String::new(),
        1 => "=1/0".into(),
        2 => format!("=B{}+0", row % 5 + 1),
        3 => "TRUE".into(),
        4 => format!("K{}", row % 7),
        5 => format!("k{}", row % 11),
        6 => format!("stra{}e {}", if row.is_multiple_of(2) { "ß" } else { "ss" }, row % 4),
        _ => (row % 13).to_string(),
    }
}

/// The keys: some there, some not, one twice, and some no search can find.
fn keys() -> Vec<String> {
    let mut keys: Vec<String> = (0..14).map(|n| n.to_string()).collect();
    keys.extend((0..12).map(|n| format!("k{n}")));
    let more = [
        "TRUE",
        "FALSE",
        "=1/0",
        "",
        "STRASSE 1",
        "straße 2",
        "3",
        "K*",
        "none",
        "0",
        "-0",
    ];
    keys.extend(more.map(String::from));
    keys
}

struct Example {
    page: Page,
    at: Address,
    keys: usize,
}

fn example() -> Example {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let mut cells: Vec<(u32, u32, String)> = Vec::new();
    for row in 0..ROWS {
        cells.push((row, 0, searched(row)));
        cells.push((row, 1, (row * 3 % 17).to_string()));
        // The same column lying down, from row 100.
        cells.push((99, row, searched(row)));
    }
    let keys = keys();
    for (row, key) in keys.iter().enumerate() {
        cells.push((row as u32, 3, key.clone()));
    }
    let cells: Vec<(u32, u32, &str)> = cells
        .iter()
        .filter(|cell| !cell.2.is_empty())
        .map(|(row, column, text)| (*row, *column, text.as_str()))
        .collect();
    let block = page.grid("Sheet", &cells);
    let at = page.cell(block, 0, 8);
    Example {
        page,
        at,
        keys: keys.len(),
    }
}

#[test]
fn r247_one_lookup_with_many_keys_answers_as_one_lookup_per_key() {
    let mut e = example();
    let data = "$A$1:$A$80";
    let across = "$A$100:$CB$100";
    let whole = "IF(TRUE,$A$1:$A$80)";
    let mut found = 0;
    for formula in [
        format!("=XMATCH(KEY,{data})"),
        format!("=XMATCH(KEY,{data},0,-1)"),
        format!("=XMATCH(KEY,{data},2)"),
        format!("=XMATCH(KEY,{data},2,-1)"),
        format!("=XMATCH(KEY,{data},-1)"),
        format!("=MATCH(KEY,{data},0)"),
        format!("=XLOOKUP(KEY,{data},$B$1:$B$80)"),
        format!("=XLOOKUP(KEY,{data},$B$1:$B$80,\"no\")"),
        "=VLOOKUP(KEY,$A$1:$B$80,2,FALSE)".to_string(),
        format!("=XMATCH(KEY,{across})"),
        format!("=XMATCH(KEY,{across},0,-1)"),
        format!("=XMATCH(KEY,{whole})"),
    ] {
        let all = value(
            &mut e.page,
            &e.at,
            &formula.replace("KEY", &format!("$D$1:$D${}", e.keys)),
        );
        let Value::Array(all) = all else {
            panic!("{formula}: {all:?}")
        };
        for row in 0..e.keys {
            let one = value(&mut e.page, &e.at, &formula.replace("KEY", &format!("$D${}", row + 1)));
            let many = all.get(row, 0).and_then(Slot::value).unwrap_or(&Value::Empty);
            assert_eq!(format!("{many:?}"), format!("{one:?}"), "{formula}, key {row}");
            found += usize::from(one.error_kind().is_none());
        }
    }
    assert!(found > 100, "only {found} keys were found");
}
