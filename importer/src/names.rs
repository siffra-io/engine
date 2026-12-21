//! Excel's defined names, made workbook Names (step 2).
//!
//! A Grid name is letters and digits (R13) and never all capitals, so
//! `DDENA_USERS` becomes `DdenaUsers` and `TAX2023` becomes `Tax2023`.
//! Each Name holds its definition as a formula (`='Rates'!A1:B9`, `=0.06`),
//! and every formula that reads the Excel name is rewritten to the Grid one.

use std::collections::{BTreeSet, HashMap};

use crate::habits::{Token, next_solid, tokens};

/// A Grid name for an Excel name: words joined, each all-capital word
/// title-cased, unique among `taken` (lower case).
pub fn grid_name(excel: &str, taken: &mut BTreeSet<String>) -> String {
    let words: Vec<String> = excel
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            if w.chars().any(char::is_lowercase) {
                let mut cs = w.chars();
                let first = cs.next().map(|f| f.to_uppercase().collect::<String>());
                first.unwrap_or_default() + cs.as_str()
            } else {
                let mut cs = w.chars();
                let first = cs.next().map(|f| f.to_uppercase().collect::<String>());
                first.unwrap_or_default() + &cs.as_str().to_lowercase()
            }
        })
        .collect();
    let mut base = words.concat();
    if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) {
        base = format!("Name{base}");
    }
    if !base.chars().any(char::is_lowercase) {
        // No letters to lower (digits only, or a script without case).
        base = format!("Name{base}");
    }
    let mut name = base.clone();
    let mut extra = 2;
    while !taken.insert(name.to_lowercase()) {
        name = format!("{base}{extra}");
        extra += 1;
    }
    name
}

/// Rewrites the words of formula text that are Excel names (any case, not
/// called as functions, not after a sheet) to their Grid names. Answers the
/// text and how many it changed.
pub fn rename(text: &str, names: &HashMap<String, String>) -> (String, usize) {
    if names.is_empty() {
        return (text.to_string(), 0);
    }
    let list = tokens(text);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut changed = 0;
    for (i, t) in list.iter().enumerate() {
        let Token::Word(a, b) = *t else { continue };
        let called = next_solid(&list, i).is_some_and(|j| matches!(list[j], Token::Open(_)));
        if called {
            continue;
        }
        if let Some(grid) = names.get(&text[a..b].to_lowercase()) {
            out.push_str(&text[last..a]);
            out.push_str(grid);
            last = b;
            changed += 1;
        }
    }
    out.push_str(&text[last..]);
    (out, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_grid_rules() {
        let mut taken = BTreeSet::from(["rates".to_string()]);
        assert_eq!(grid_name("DDENA_USERS", &mut taken), "DdenaUsers");
        assert_eq!(grid_name("TAX2023", &mut taken), "Tax2023");
        assert_eq!(grid_name("taxRate", &mut taken), "TaxRate");
        assert_eq!(grid_name("Rates", &mut taken), "Rates2");
        assert_eq!(grid_name("_2003", &mut taken), "Name2003");
        assert_eq!(grid_name("CALL1", &mut taken), "Call1");
    }

    #[test]
    fn formulas_read_the_new_names() {
        let names = HashMap::from([
            ("ddena_users".to_string(), "DdenaUsers".to_string()),
            ("rate".to_string(), "Rate".to_string()),
        ]);
        assert_eq!(
            rename("=VLOOKUP(G2,DDENA_USERS,2,FALSE)*rate", &names),
            ("=VLOOKUP(G2,DdenaUsers,2,FALSE)*Rate".to_string(), 2)
        );
        // Not inside an error value.
        let a = HashMap::from([("a".to_string(), "NameA".to_string())]);
        assert_eq!(rename("={1,#N/A}", &a).1, 0);
        // Not inside text, not a function, not after a sheet.
        assert_eq!(rename("=\"rate\"&RATE(1,2,3)&'S'!rate", &names).1, 0);
    }
}
