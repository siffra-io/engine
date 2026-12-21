//! Lists the functions the engine hasn't built yet (their body is still the
//! stub, R59a), so the scoreboard can tell "function not built" apart.
//!
//! PLACEHOLDER: read from the engine's source until the engine can say which
//! functions are built (step 1 report).

use std::path::Path;

fn main() {
    let shapes = Path::new("../engine/src/formulas/shapes.rs");
    println!("cargo:rerun-if-changed={}", shapes.display());
    let text = std::fs::read_to_string(shapes).expect("engine/src/formulas/shapes.rs");
    // Every name in the SHAPES table.
    let table_start = text.find("pub(crate) const SHAPES").expect("SHAPES");
    let table_end = table_start + text[table_start..].find("];").expect("end of SHAPES");
    let mut all = Vec::new();
    for line in text[table_start..table_end].lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("(\"")
            && let Some(end) = rest.find('"')
        {
            all.push(rest[..end].to_string());
        }
    }
    // The bodies `shaped` gives: each match arm's names and its function.
    let body_start = text
        .find("body: Some(match name {")
        .expect("shaped's match");
    let body_end = body_start + text[body_start..].find("_ => stub").expect("the stub arm");
    let arms = &text[body_start + "body: Some(match name {".len()..body_end];
    let mut built = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut rest = arms;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('"') {
            let end = after.find('"').expect("closing quote");
            pending.push(after[..end].to_string());
            rest = &after[end + 1..];
        } else if let Some(after) = rest.strip_prefix("=>") {
            let target: String = after
                .trim_start_matches(|c: char| c.is_whitespace() || c == '{')
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
                .collect();
            let function = target.rsplit("::").next().unwrap_or("").to_string();
            if function != "stub" && function != "unavailable_text" {
                built.append(&mut pending);
            }
            pending.clear();
            rest = after;
        } else {
            let mut chars = rest.chars();
            chars.next();
            rest = chars.as_str();
        }
    }
    let mut not_built: Vec<&String> = all.iter().filter(|n| !built.contains(n)).collect();
    not_built.sort();
    not_built.dedup();
    let mut out = String::from(
        "/// Functions whose body is still the stub (R59a).\npub const NOT_BUILT: &[&str] = &[\n",
    );
    for name in not_built {
        out.push_str(&format!("    {name:?},\n"));
    }
    out.push_str("];\n");
    out.push_str(
        "/// Every function the engine knows by name (R59a).\npub const KNOWN: &[&str] = &[\n",
    );
    for name in &all {
        out.push_str(&format!("    {name:?},\n"));
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("not_built.rs");
    std::fs::write(dest, out).unwrap();
}
