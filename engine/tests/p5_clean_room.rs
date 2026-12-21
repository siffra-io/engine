//! P5: `engine/` reaches nothing in the old engine or the app.
//! R131: no global state.
//!
//! The Rust checks read tokens (`common::lex`), not lines, so spacing, bracket
//! style, comments and strings can't hide anything. Each check is a function
//! over text, and `p5_checks_catch_planted_violations` feeds every known way
//! around it through that function.

mod common;

use std::fs;
use std::path::{Component, Path, PathBuf};

use common::{Token, crate_dir, files, lex, sources};

/// Mentions the old engine crate by its package or crate name, but not this
/// crate's own name. The needles are built from parts so this file doesn't
/// match itself.
fn mentions_old_crate(text: &str) -> bool {
    let needles = [["grid", "_engine"].concat(), ["grid", "-engine"].concat()];
    needles.iter().any(|needle| {
        text.match_indices(needle.as_str())
            .any(|(at, _)| !text[at + needle.len()..].starts_with('2'))
    })
}

// --- The manifest ---------------------------------------------------------

/// Keys that point a dependency, or the crate itself, somewhere else: a path, a
/// git repository, the workspace's copy, a renamed package, or (in a Cargo
/// config) path overrides.
const BANNED_KEYS: [&str; 5] = ["path", "git", "workspace", "package", "paths"];

/// One TOML token: a bare word, a quoted string, or punctuation.
#[derive(Debug, PartialEq)]
enum TomlToken {
    Word(String),
    Quoted(String),
    Punct(char),
}

fn lex_toml_line(line: &str) -> Vec<TomlToken> {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c == '#' {
            break;
        } else if c == '"' || c == '\'' {
            let mut end = at + 1;
            let mut text = String::new();
            while end < chars.len() && chars[end] != c {
                // An escape is kept as written, so an escaped key is refused
                // rather than decoded (`"p\u0061th"`).
                if c == '"' && chars[end] == '\\' {
                    text.push('\\');
                    end += 1;
                }
                text.extend(chars.get(end));
                end += 1;
            }
            tokens.push(TomlToken::Quoted(text));
            at = end + 1;
        } else if c.is_alphanumeric() || c == '_' || c == '-' {
            let start = at;
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_' || chars[at] == '-') {
                at += 1;
            }
            tokens.push(TomlToken::Word(chars[start..at].iter().collect()));
        } else {
            if !c.is_whitespace() {
                tokens.push(TomlToken::Punct(c));
            }
            at += 1;
        }
    }
    tokens
}

/// What's wrong with a TOML file, if anything: a banned key anywhere a key can
/// be (`path = …`, `old.path = …`, `"path" = …`, `{ path = … }`, a table
/// header `[x.path]`), a `..`, or the old engine named.
fn manifest_violation(manifest: &str) -> Option<String> {
    if mentions_old_crate(manifest) {
        return Some("names the old engine".into());
    }
    for line in manifest.lines() {
        let tokens = lex_toml_line(line);
        let in_header = tokens.first() == Some(&TomlToken::Punct('['));
        // A key is the run of words and quoted strings joined by dots right
        // before an `=`. In a header every segment is a key.
        let mut segments: Vec<&str> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            match token {
                TomlToken::Word(word) | TomlToken::Quoted(word) => {
                    let joined = index > 0 && tokens[index - 1] == TomlToken::Punct('.');
                    if !joined {
                        segments.clear();
                    }
                    segments.push(word);
                }
                TomlToken::Punct('=') | TomlToken::Punct(']') if in_header || *token == TomlToken::Punct('=') => {
                    if segments.iter().any(|segment| segment.contains('\\')) {
                        return Some(format!("escaped key: {line}"));
                    }
                    // `[package]` is the crate's own header, not a dependency key.
                    let own_header = in_header && segments == ["package"];
                    if !own_header && let Some(key) = segments.iter().find(|s| BANNED_KEYS.contains(s)) {
                        return Some(format!("key `{key}`: {line}"));
                    }
                    segments.clear();
                }
                TomlToken::Punct('.') => {}
                TomlToken::Punct(_) => segments.clear(),
            }
        }
        let code = line.split('#').next().unwrap_or("");
        if code.contains("..") {
            return Some(format!("`..`: {line}"));
        }
    }
    None
}

#[test]
fn p5_manifest_names_no_outside_crate() {
    // Every TOML file, and a Cargo config with no extension.
    let mut manifests = files(&crate_dir(), &["toml"]);
    manifests.extend(files(&crate_dir(), &[""]).into_iter().filter(|path| {
        path.file_name().is_some_and(|name| name == "config")
            && path
                .parent()
                .and_then(|dir| dir.file_name())
                .is_some_and(|dir| dir == ".cargo")
    }));
    for path in manifests {
        let text = fs::read_to_string(&path).unwrap();
        if let Some(problem) = manifest_violation(&text) {
            panic!("{}: {problem}", path.display());
        }
    }
}

// --- Rust sources ---------------------------------------------------------

/// The macros that read another file into the crate.
const INCLUDES: [&str; 3] = ["include", "include_str", "include_bytes"];

/// What reaches outside the crate in one source file, if anything: a `#[path]`
/// attribute (also inside `cfg_attr`), or an include whose argument is not a
/// plain string literal inside `engine/`. An include macro named anywhere
/// but a direct call (`use std::include_str as read;`) is refused too, so it
/// can't be renamed out of sight.
fn reach_violation(file: &Path, source: &str) -> Option<String> {
    let tokens = lex(source);
    let mut attribute_depth: Option<usize> = None;
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token {
            Token::Punct('#') => {
                let mut next = index + 1;
                if tokens.get(next) == Some(&Token::Punct('!')) {
                    next += 1;
                }
                if tokens.get(next) == Some(&Token::Punct('[')) && attribute_depth.is_none() {
                    attribute_depth = Some(depth + 1);
                }
            }
            Token::Punct('[' | '(' | '{') => depth += 1,
            Token::Punct(']' | ')' | '}') => {
                if attribute_depth == Some(depth) {
                    attribute_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            Token::Ident(word)
                if word == "path" && attribute_depth.is_some() && tokens.get(index + 1) == Some(&Token::Punct('=')) =>
            {
                return Some("a `path` attribute".into());
            }
            Token::Ident(word) if INCLUDES.contains(&word.as_str()) => {
                let call = tokens.get(index + 1) == Some(&Token::Punct('!'))
                    && matches!(tokens.get(index + 2), Some(Token::Punct('(' | '[' | '{')));
                if !call {
                    return Some(format!("`{word}` used other than as a direct call"));
                }
                let Some(Token::Str(literal)) = tokens.get(index + 3) else {
                    return Some(format!("`{word}!` without a plain string path"));
                };
                if !matches!(tokens.get(index + 4), Some(Token::Punct(')' | ']' | '}'))) {
                    return Some(format!("`{word}!` without a plain string path"));
                }
                let target = normalize(&file.parent().unwrap().join(literal));
                if !target.starts_with(crate_dir()) {
                    return Some(format!("`{word}!` reaches {}", target.display()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Resolves `.` and `..` without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[test]
fn p5_sources_never_name_the_old_crate() {
    for (path, source) in sources() {
        assert!(!mentions_old_crate(&source), "{} names the old engine", path.display());
    }
}

#[test]
fn p5_sources_reach_nothing_outside_the_crate() {
    for (path, source) in sources() {
        if let Some(problem) = reach_violation(&path, &source) {
            panic!("{}: {problem}", path.display());
        }
    }
}

// --- R131 -----------------------------------------------------------------

/// Names that make global state. `static` is a keyword token only where it is
/// the keyword: the `'static` lifetime lexes as a lifetime.
const GLOBAL_STATE: [&str; 7] = [
    "static",
    "thread_local",
    "lazy_static",
    "OnceLock",
    "OnceCell",
    "LazyLock",
    "LazyCell",
];

fn global_state_violation(source: &str) -> Option<String> {
    lex(source).into_iter().find_map(|token| match token {
        Token::Ident(word) if GLOBAL_STATE.contains(&word.as_str()) => Some(word),
        _ => None,
    })
}

#[test]
fn r131_no_global_state() {
    let tests_dir = crate_dir().join("tests");
    for (path, source) in sources() {
        if path.starts_with(&tests_dir) {
            continue;
        }
        if let Some(word) = global_state_violation(&source) {
            panic!("{}: `{word}`", path.display());
        }
    }
}

// --- The checks themselves ------------------------------------------------

#[test]
fn p5_checks_catch_planted_violations() {
    let old = ["grid", "_engine"].concat();
    let file = crate_dir().join("src").join("planted.rs");
    let reach = |source: &str| reach_violation(&file, source);

    // Includes, whatever their spacing or brackets, and wherever they sit.
    for source in [
        r#"const A: &str = include_str!("../../app/src/lib.rs");"#,
        r#"const A: &str = include_str! ("../../app/src/lib.rs");"#,
        r#"const A: &str = include_str !("../../app/src/lib.rs");"#,
        r#"const A: &[u8] = include_bytes!["../../app/src/lib.rs"];"#,
        r#"const A: &[u8] = include_bytes!{"../../app/src/lib.rs"};"#,
        r#"include!("../../app/src/lib.rs");"#,
        r#"const S: &str = "//"; const A: &str = include_str!("../../app/src/lib.rs");"#,
        r#"const S: &str = r"/*"; const A: &str = include_str!("../../app/src/lib.rs");"#,
        r#"const Q: char = '\''; const A: &str = include_str!("../../app/src/lib.rs");"#,
        r#"const A: &str = std::include_str!(concat!("../../", "app/src/lib.rs"));"#,
        r#"use std::include_str as read; const A: &str = read!("../../app/src/lib.rs");"#,
        r#"#[path = "../../app/src/lib.rs"] mod old;"#,
        r#"#[ path= "../../app/src/lib.rs"] mod old;"#,
        r#"#[cfg_attr(all(), path = "../../app/src/lib.rs")] mod old;"#,
        r#"const S: &str = "//"; #[path = "../../app/src/lib.rs"] mod old;"#,
    ] {
        assert!(reach(source).is_some(), "missed: {source}");
    }
    // An include inside the crate, and lookalikes in comments and strings, pass.
    for source in [
        r#"const M: &str = include_str!("../MODEL.md");"#,
        r#"// include_str!("../../app/src/lib.rs")"#,
        r#"/* #[path = "../x.rs"] */ const S: &str = "include_str!(\"../../x\")";"#,
        r#"fn f() { let path = 1; let _ = path; }"#,
    ] {
        assert_eq!(reach(source), None, "{source}");
    }

    // Statics, however they are written; the `'static` lifetime passes.
    for source in [
        "static A: u8 = 0;",
        "pub(crate) static A: u8 = 0;",
        "#[used] static A: u8 = 0;",
        "static mut A: u8 = 0;",
        "const S: &str = \"//\"; static A: u8 = 0;",
        "const S: &str = \"/*\"; static A: u8 = 0; // */",
        "const Q: char = '\\''; static A: u8 = 0;",
        "const Q: u8 = b'\\''; static A: u8 = 0;",
        "thread_local! { static A: u8 = 0; }",
        "use std::sync::OnceLock;",
    ] {
        assert!(global_state_violation(source).is_some(), "missed: {source}");
    }
    for source in [
        "fn f(x: &'static str) {}",
        "// static A: u8 = 0;",
        "const S: &str = \"static\";",
    ] {
        assert_eq!(global_state_violation(source), None, "{source}");
    }

    // Manifest keys, plain, dotted, quoted, inline, or in a header.
    for manifest in [
        "[dependencies]\nold = { path = \"../engine\" }".to_string(),
        "[dependencies]\nold = { version = \"1\", path= \"x\" }".to_string(),
        "[dependencies.old]\npath = \"x\"".to_string(),
        "[dependencies]\nold.path = \"x\"".to_string(),
        "[dependencies]\nold . git = \"https://example.com/x\"".to_string(),
        "[dependencies]\nold.workspace = true".to_string(),
        "[dependencies]\n\"old\".\"path\" = \"x\"".to_string(),
        "[dependencies]\nold = { package = \"other\" }".to_string(),
        "[dependencies]\nold.package = \"other\"".to_string(),
        "[dependencies]\nold.\"p\\u0061th\" = \"x\"".to_string(),
        "[dependencies]\nold = { \"p\\u0061th\" = \"x\" }".to_string(),
        "[dependencies.old.path]".to_string(),
        "paths = [\"x\"]".to_string(),
        "[dependencies]\nold = \"../x\"".to_string(),
        format!("[dependencies]\n{old} = \"1\""),
    ] {
        assert!(manifest_violation(&manifest).is_some(), "missed: {manifest}");
    }
    for manifest in [
        "[package]\nname = \"siffra-engine\"\nedition = \"2024\"",
        "[dependencies]\n# old = { path = \"../engine\" }",
        "[features]\nthread-safe = []",
    ] {
        assert_eq!(manifest_violation(manifest), None, "{manifest}");
    }
}

// --- Isolation ------------------------------------------------------------

/// P5 by isolation: `engine/` copied alone into an empty directory still
/// builds, tests included. Anything reached outside it, by a path dependency,
/// an include or a `#[path]`, fails to build there. Dependencies come from the
/// local registry cache, as in the normal build.
#[test]
fn p5_the_crate_builds_alone() {
    let root = std::env::temp_dir().join(format!("siffra-engine-isolation-{}", std::process::id()));
    let copy = root.join("engine");
    let _ = fs::remove_dir_all(&root);
    copy_tree(&crate_dir(), &copy);
    let target = crate_dir().join("target").join("p5-isolation");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args(["check", "--all-targets", "--offline", "--quiet"])
        .current_dir(&copy)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&root);
    assert!(
        output.status.success(),
        "the engine alone doesn't build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Copies a directory, leaving out `target/`.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap();
        if path.is_dir() {
            if name != "target" {
                copy_tree(&path, &to.join(name));
            }
        } else {
            fs::copy(&path, to.join(name)).unwrap();
        }
    }
}
