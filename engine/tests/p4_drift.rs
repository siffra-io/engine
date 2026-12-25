//! P4: nothing undeclared. The kinds and commands in the code must match
//! `SPEC.md`, in the rule that lists them.

mod common;

use std::collections::BTreeSet;
use std::fs;

use common::{Token, crate_dir, files, lex};

use siffra_engine::*;

const MODEL: &str = include_str!("../SPEC.md");

/// The text of one rule: from `**R<n>.**` up to the next rule or heading.
fn rule(number: u32) -> &'static str {
    let start = MODEL
        .find(&format!("**R{number}.**"))
        .unwrap_or_else(|| panic!("R{number} missing"));
    let rest = &MODEL[start + 4..];
    let end = [rest.find("\n- **"), rest.find("\n## ")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(rest.len());
    &rest[..end]
}

/// The text of one `## ` section, if SPEC.md has it.
fn section(heading: &str) -> &'static str {
    let Some(start) = MODEL.find(&format!("\n## {heading}\n")) else {
        return "";
    };
    let rest = &MODEL[start + 4..];
    &rest[..rest.find("\n## ").unwrap_or(rest.len())]
}

/// The words in backticks in some text.
fn backticked(text: &str) -> BTreeSet<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

#[test]
fn p4_value_kinds_match_r20() {
    let model: BTreeSet<&str> = rule(20)
        .lines()
        .filter_map(|line| line.trim().strip_prefix('|'))
        .filter_map(|row| row.split('|').next())
        .map(str::trim)
        .filter(|cell| !cell.is_empty() && *cell != "Kind" && !cell.starts_with('-'))
        .collect();
    let code: BTreeSet<&str> = ValueKind::ALL.iter().map(|kind| kind.model_name()).collect();
    assert_eq!(code, model);
}

#[test]
fn p4_literal_kinds_match_r20() {
    let row = rule(20).lines().find(|line| line.contains("| Literal |")).unwrap();
    let list = row.split('|').nth(2).unwrap().trim().trim_end_matches('.');
    let model: BTreeSet<String> = list
        .replace(" or ", ", ")
        .split(", ")
        .map(|word| word.trim().to_lowercase())
        .collect();
    let code: BTreeSet<String> = LiteralKind::ALL
        .iter()
        .map(|kind| kind.model_name().to_string())
        .collect();
    assert_eq!(code, model);
}

#[test]
fn p4_error_kinds_match_r89() {
    let model: BTreeSet<&str> = backticked(rule(89))
        .into_iter()
        .filter(|word| word.starts_with('#'))
        .collect();
    let code: BTreeSet<&str> = ErrorKind::ALL.iter().map(|kind| kind.model_name()).collect();
    assert_eq!(code, model);
}

/// Engine error kinds a later rule adds to R89's list, which is locked:
/// each is written "adds the engine error kind `name`", where the words may
/// wrap onto the next line.
fn added_engine_error_kinds() -> BTreeSet<String> {
    const MARK: &str = "adds the engine error kind `";
    let flat = MODEL.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.match_indices(MARK)
        .filter_map(|(at, _)| {
            let rest = &flat[at + MARK.len()..];
            rest.find('`').map(|end| rest[..end].to_string())
        })
        .collect()
}

#[test]
fn p4_engine_error_kinds_match_r89() {
    let mut model: BTreeSet<String> = backticked(rule(89))
        .into_iter()
        .filter(|word| !word.starts_with('#'))
        .map(str::to_string)
        .collect();
    model.extend(added_engine_error_kinds());
    let code: BTreeSet<String> = EngineErrorKind::ALL
        .iter()
        .map(|kind| kind.model_name().to_string())
        .collect();
    assert_eq!(code, model);
}

#[test]
fn p4_commands_match_model() {
    // MODEL.md lists every command under "## Commands" (step 8).
    let model = backticked(section("Commands"));
    let code: BTreeSet<&str> = CommandKind::ALL.iter().map(|kind| kind.model_name()).collect();
    assert_eq!(code, model);
}

#[test]
fn p4_messages_match_model() {
    // Step 7: every request kind is a command, or `ask` (R112), and the
    // questions are the ones R112 and R147 name.
    let commands: BTreeSet<&str> = CommandKind::ALL.iter().map(|kind| kind.model_name()).collect();
    for kind in wire::codes::MessageKind::ALL {
        let name = kind.model_name();
        assert!(
            name == "ask" || commands.contains(name),
            "message `{name}` is not a command"
        );
    }
    let questions: BTreeSet<&str> = wire::codes::QuestionKind::ALL
        .iter()
        .map(|kind| kind.model_name())
        .collect();
    // R112 names six; R147 adds `uses`, the first word it backticks.
    let mut model = backticked(rule(112).split("\n\n").next().unwrap());
    let added = rule(147);
    let added = added.split('`').nth(1).expect("R147 names its question");
    model.insert(added);
    // R227 adds `named_style_uses`, the first word it backticks too.
    let named = rule(227);
    model.insert(named.split('`').nth(1).expect("R227 names its question"));
    assert_eq!(questions, model);
}

/// The types that are commands: `CommandKind` names them, a `Transaction`
/// carries them, and each `Operation` is one (step 8).
const COMMANDS: &[&str] = &["CommandKind", "Transaction", "Operation", "MessageKind", "Request"];

/// Every type the crate declares that is not a command. A command type would
/// escape the command check under any name (`Edit`, `Change`), so every type
/// is classified instead: a new type fails this check until it is either added
/// here, or is a command and goes into `CommandKind` and MODEL.md (P4).
const NOT_COMMANDS: &[&str] = &[
    // R221: who is asking, a setting of the session.
    "Access",
    "NamedStyle",
    "NamedStyleId",
    "NamedStyleIn",
    "OutlineNamedStyle",
    // An Array's or List's elements counted by depth.
    "DepthCount",
    // R211: compiled patterns shared within one recalculation run.
    "RegexCache",
    "Compiled",
    // R215: transient mathematical pair with an optional Text suffix.
    "Complex",
    "ComplexCoefficient",
    // A running complex sum or product kept past intermediate overflow.
    "ComplexTotal",
    // A grouping result laid out before it is stored.
    "Cells",
    // R210: the steps of the nested-total walks over a formula tree, and
    // the trees one call has already classified.
    "TotalStep",
    "TargetStep",
    "TotalTrees",
    // An ordering's stand-ins for readers of a shared range.
    "StandIns",
    // A conditional aggregate's range, read in place or as a value, and what
    // it adds up.
    "Ranged",
    "Tally",
    // R186, R187: a run in slices, a formula paused halfway, the meter and
    // the guard.
    "Paused",
    "HalfwayFormula",
    "Halfway",
    "NodeSpot",
    "KeptScope",
    "Scopes",
    // `Scopes` indexes like a Vec (`std::ops::Index::Output`).
    "Output",
    "PausedTrees",
    "Meter",
    "Stop",
    "Worked",
    "SliceEnd",
    "Settled",
    // Local names, function values and the data the helpers go
    // through (R180–R183).
    "Lambda",
    "LambdaParam",
    "Env",
    "Frame",
    "Function",
    "Callable",
    "Given",
    // R209: transient references and their read discovery, never commands.
    "Bound",
    "EvalAnswer",
    "ReferenceView",
    "ReferenceReads",
    // R210: transient filtered data and its one existing-statistic call.
    "TotalData",
    "Statistic",
    "Locals",
    "MetadataStep",
    "Reads",
    "Walked",
    // EXPERIMENT: the own call stack.
    "Task",
    "Drive",
    "Next",
    "Tell",
    "Ran",
    "Spare",
    "Machine",
    "Each",
    "Carry",
    // Ephemeral typed grouping inputs, hierarchies and calls (R205).
    "GroupData",
    "GroupKey",
    "GroupNode",
    "GroupAxis",
    "GroupSettings",
    "GroupFunction",
    "GroupFunctions",
    "GroupJob",
    "Grouping",
    // Temporary bounded text and grapheme pattern tokens.
    "TextBuffer",
    // Regular-expression matching and replacement internals.
    "RegexBudget",
    "RegexExtent",
    "RegexMatches",
    "RegexMode",
    "RegexPattern",
    "RegexReplacement",
    "RegexReplacementPart",
    // R208: temporary explicit numeric-Text separators, not document values.
    "NumberSeparators",
    "TextPart",
    "LuFailure",
    "PivotedLu",
    "DatedSchedule",
    "RateSample",
    // R214: temporary coupon schedules and cash-flow arithmetic, not edits.
    "Schedule",
    "Coupon",
    "CashFlows",
    "CashAmount",
    // Temporary normalized numeric data, never a document command.
    "Centered",
    // Positional reads and the shared lookup search.
    "Positional",
    "Held",
    "Stored",
    "Track",
    "Matching",
    "Order",
    "Found",
    "Key",
    "IndexKey",
    "Hashed",
    "Index",
    "Indexes",
    "OwnIndex",
    "OwnMade",
    // Typed conditional aggregate criteria and wildcard tokens.
    "Criterion",
    "DatabaseData",
    "DatabaseFilter",
    "WildcardPart",
    // IFS and SWITCH item selection
    "Choice",
    "Choices",
    // the scaling runner (`bench` feature only)
    "Measured",
    "Spot",
    "Seeded",
    "CellContent",
    "BookBlock",
    "Book",
    "LoadedBook",
    // kinds.rs
    "ValueKind",
    "LiteralKind",
    "ErrorKind",
    "EngineErrorKind",
    // values
    "Value",
    "Literal",
    "ErrorValue",
    "Reason",
    "Object",
    "List",
    "Array",
    "Table",
    "Field",
    "FieldId",
    "Grid",
    "Shared",
    "Text",
    // slots
    "Slot",
    "Input",
    "Formula",
    "StyleId",
    "ValidationId",
    // the document
    "Document",
    "Block",
    "BlockId",
    "Sheet",
    "SheetId",
    "Namespace",
    "Owner",
    "NameId",
    "NamedItem",
    "Named",
    // addresses
    "Address",
    "Root",
    "Step",
    "KeyId",
    "Keys",
    "Reached",
    "At",
    "Reader",
    // grids, lines and sorting (step 3)
    "Axis",
    "LineShift",
    "Shifted",
    "Lines",
    "Removed",
    // line shifts a Grid's formulas haven't had yet (R42, `grid_lag.rs`)
    "Lag",
    "Waiting",
    "Leads",
    "Shape",
    "Slice",
    "SliceCells",
    // the associated type of `SliceCells`' Iterator impl
    "Item",
    "TableRow",
    "SortKey",
    "UniquePart",
    "Reference",
    // styles, validations and comments (step 4)
    "PartKind",
    "PartId",
    "FormatId",
    "Look",
    "LookParts",
    "Styles",
    "Dictionary",
    "Validations",
    "CommentId",
    "Comment",
    // the states of the number format scanner
    "In",
    // formulas (step 5)
    "Node",
    "Prefix",
    "Infix",
    "FormulaRef",
    "Target",
    "RefStep",
    "Bracket",
    "CellRef",
    "Coord",
    "Extent",
    "RangePart",
    "FunctionId",
    "FunctionEntry",
    "Functions",
    "Trees",
    "WeakShared",
    "SpanShifted",
    // the formula reader's and printer's own types
    "Compiler",
    "Printer",
    "GridToken",
    "Seen",
    "Inner",
    "Token",
    "Part",
    "Along",
    // recalculation (step 6)
    "Takes",
    "Timing",
    "Param",
    "Body",
    "Definition",
    "Call",
    "Fail",
    "Conditions",
    "Items",
    "Evaluator",
    "Evaluated",
    "Run",
    "Numbers",
    "Summary",
    "Summarized",
    "Here",
    "Place",
    "Context",
    "RangeSize",
    "Dependent",
    "Rect",
    "Filing",
    "Source",
    "Near",
    "Level",
    "Lane",
    "Positions",
    "Line",
    "Uses",
    "Inspected",
    "Inspecting",
    "Copied",
    "DataKind",
    "RuleHolder",
    "RuleMeasure",
    "RuleGroup",
    "RuleSplit",
    "RuleWalk",
    "CellMove",
    "MoveSeat",
    "Rename",
    "MoveFate",
    "CellPlace",
    "MoveSpan",
    // R155
    "FilterOp",
    "RowFilter",
    "Column",
    "Span",
    "Group",
    "Pattern",
    "End",
    "Marks",
    "Id",
    "Neighbours",
    "Visits",
    "Graph",
    "Calc",
    "Spill",
    "Budget",
    "RecalcContext",
    "Computed",
    "Checked",
    "Recalculated",
    "Validation",
    // a line insert or delete done to the graph in place (R135), and the
    // hasher of the results map
    "Shifting",
    "LostSpill",
    "Split",
    "Moves",
    "MovedLists",
    "Move",
    "Plan",
    "Fx",
    "FastMap",
    // The regression arithmetic and forecast state, all internal.
    "ForecastSeries",
    "EtsModel",
    "EtsInitial",
    "RegressionData",
    "RegressionFit",
    "RegressionProjection",
    "RegressionCoordinates",
    "RegressionWide",
    // how far PREVIOUS or NEXT looks, and its first argument read (R241)
    "Away",
    "HereField",
    // edits and undo records (step 8)
    "Record",
    "Entry",
    "RowsEntry",
    "FieldFormulaEntry",
    "HeldCells",
    "RowsChange",
    // what a field holds in the Table rows benchmark (R239)
    "Total",
    // the digest of a Table's rows in their order (R240)
    "Mix",
    "Digest",
    "Changed",
    "OwnMade",
    "Applied",
    // "new #k" ids (R108)
    "NewId",
    "Before",
    // errors
    "EngineError",
    "Question",
    // the engine's language (step 7): reading questions and answers, bytes
    "Engine",
    "ByteWriter",
    "KeyTable",
    "SlotChange",
    "AxesShape",
    "Pieces",
    "Carried",
    "ByteReader",
    "Header",
    "QuestionKind",
    "Asked",
    "WindowAsk",
    "FindAsk",
    "Reply",
    "Changes",
    "Answer",
    "Outline",
    "OutlineBlock",
    "OutlineName",
    "OutlineSheet",
    "OutlineStyle",
    "CellInfo",
    "Evaluation",
    "Spanned",
    "ErrorDetail",
    "Resolved",
    "Match",
    "Located",
    "Window",
    "Drawn",
    "Seat",
    "Sealer",
    "Unsealer",
    "Opened",
    "RefSpan",
    // The workbook file (R192–R202): byte lanes, chunks, what is read and
    // written, and what `open` and `save` answer.
    "KeptFile",
    "FileReader",
    "FileWriter",
    "Fnv",
    "Chunk",
    "Chunks",
    "Framed",
    "UpgradeStep",
    "Lanes",
    "LanesIn",
    "CellIn",
    "BlockCells",
    "NamedIn",
    "Parts",
    "Read",
    "Texts",
    "Used",
    "Writer",
    "Written",
    "OpenInfo",
    "Saved",
    // R203: one block of a `copy_blocks`, part of that operation.
    "BlockCopy",
    // R204: a fill's direction and mode, and how a series goes on.
    "FillTo",
    "FillMode",
    // R238: what the engine asks its host's formatter, and the formatter.
    "FormatValue",
    "FormatAsk",
    "Formatter",
    "Series",
    "SeriesKind",
    "Family",
    "Trend",
    "Course",
    "Case",
    "ListName",
    "Counted",
];

/// The types declared in one source: every `enum`, `struct`, `union`, `trait`
/// and `type`. P4 allows no `macro_rules!`, so a macro can't declare one out of
/// sight; `p4_no_macro_rules` refuses them.
fn declared_types(source: &str) -> Vec<String> {
    let tokens = lex(source);
    let mut declared = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        let Token::Ident(keyword) = token else { continue };
        if !matches!(keyword.as_str(), "enum" | "struct" | "union" | "trait" | "type") {
            continue;
        }
        match tokens.get(at + 1) {
            Some(Token::Ident(name)) => declared.push(name.clone()),
            other => panic!("`{keyword}` without a name: {other:?}"),
        }
    }
    declared
}

/// The crate's sources outside `src/tests/`, which may hold test types only
/// and is left out of these checks (P4).
fn crate_sources() -> Vec<(std::path::PathBuf, String)> {
    let tests = crate_dir().join("src").join("tests");
    files(&crate_dir().join("src"), &["rs"])
        .into_iter()
        .filter(|path| !path.starts_with(&tests))
        .map(|path| (path.clone(), fs::read_to_string(path).unwrap()))
        .collect()
}

fn uses_macro_rules(source: &str) -> bool {
    lex(source)
        .iter()
        .any(|token| *token == Token::Ident("macro_rules".into()))
}

#[test]
fn p4_no_macro_rules() {
    // Checked in all of `src/`, tests included.
    for path in files(&crate_dir().join("src"), &["rs"]) {
        let source = fs::read_to_string(&path).unwrap();
        assert!(
            !uses_macro_rules(&source),
            "{}: macro_rules! is not allowed (P4)",
            path.display()
        );
    }
}

#[test]
fn p4_every_type_is_a_command_or_listed_as_not_one() {
    for (path, source) in crate_sources() {
        for name in declared_types(&source) {
            let classified = COMMANDS.contains(&name.as_str()) || NOT_COMMANDS.contains(&name.as_str());
            assert!(
                classified,
                "{}: type `{name}` is not classified. A command goes into CommandKind and MODEL.md; \
                 anything else goes into NOT_COMMANDS",
                path.display()
            );
        }
    }
}

#[test]
fn p4_type_names_are_unique() {
    let mut seen = BTreeSet::new();
    for (path, source) in crate_sources() {
        for name in declared_types(&source) {
            assert!(
                seen.insert(name.clone()),
                "{}: a second type named `{name}`",
                path.display()
            );
        }
    }
}

#[test]
fn p4_type_check_catches_planted_commands() {
    for source in [
        "pub enum Edit { SetCell }",
        "pub(crate) struct Change;",
        "pub type Patch = u8;",
        "pub enum CommandList {}",
        "const Q: char = '\\''; pub enum Edit {}",
    ] {
        let declared = declared_types(source);
        assert!(
            declared.iter().any(|name| !NOT_COMMANDS.contains(&name.as_str())),
            "missed: {source} ({declared:?})"
        );
    }
    assert!(uses_macro_rules(
        "macro_rules! make { ($n:ident) => { pub enum $n {} }; }"
    ));
    // Text in comments and strings declares nothing.
    assert!(declared_types("// enum Edit {}\nconst S: &str = \"struct Change\";").is_empty());
    assert!(!uses_macro_rules(
        "// macro_rules! x {}\nconst S: &str = \"macro_rules!\";"
    ));
}

#[test]
fn p4_every_unspecified_answer_points_at_an_open_question() {
    let open = section("Open questions");
    for question in Question::ALL {
        let number = question.number();
        assert!(
            open.lines().any(|line| line.starts_with(&format!("{number}. "))),
            "question {number} is not listed"
        );
    }
}

/// The public methods of `impl Document` blocks that take `&mut self`, with
/// the ones only the `bench` feature builds left out.
fn public_mutators(source: &str) -> Vec<String> {
    let tokens = lex(source);
    let mut found = Vec::new();
    let mut depth = 0usize;
    // The brace depth just inside an `impl Document` block, while in one.
    let mut inside: Option<usize> = None;
    let mut bench = false;
    let mut at = 0;
    while at < tokens.len() {
        match &tokens[at] {
            Token::Punct('{') => {
                depth += 1;
                let opens_impl = at >= 2
                    && tokens[at - 2] == Token::Ident("impl".into())
                    && tokens[at - 1] == Token::Ident("Document".into());
                if opens_impl && inside.is_none() {
                    inside = Some(depth);
                }
            }
            Token::Punct('}') => {
                if inside == Some(depth) {
                    inside = None;
                }
                depth = depth.saturating_sub(1);
            }
            Token::Punct('#') if tokens.get(at + 1) == Some(&Token::Punct('[')) => {
                let end = (at..tokens.len())
                    .find(|&i| tokens[i] == Token::Punct(']'))
                    .unwrap_or(tokens.len());
                if tokens[at..end].contains(&Token::Ident("cfg".into()))
                    && tokens[at..end].contains(&Token::Str("bench".into()))
                {
                    bench = true;
                }
                at = end;
            }
            Token::Ident(word) if word == "fn" => {
                let public = at >= 1 && tokens[at - 1] == Token::Ident("pub".into());
                if let (Some(d), true, false, Some(Token::Ident(name))) = (inside, public, bench, tokens.get(at + 1))
                    && d == depth
                {
                    let open = (at..tokens.len()).find(|&i| tokens[i] == Token::Punct('('));
                    let takes_mut_self = open.is_some_and(|open| {
                        tokens.get(open + 1) == Some(&Token::Punct('&'))
                            && tokens.get(open + 2) == Some(&Token::Ident("mut".into()))
                            && tokens.get(open + 3) == Some(&Token::Ident("self".into()))
                    });
                    if takes_mut_self {
                        found.push(name.clone());
                    }
                }
                bench = false;
            }
            _ => {}
        }
        at += 1;
    }
    found
}

#[test]
fn p4_the_only_public_changes_are_commands() {
    // Gate 8: outside `apply` and the settings, nothing public changes the
    // document. Benchmark entry points exist only with the `bench` feature.
    let commands: BTreeSet<&str> = CommandKind::ALL.iter().map(|kind| kind.model_name()).collect();
    for (path, source) in crate_sources() {
        for name in public_mutators(&source) {
            assert!(
                commands.contains(name.as_str()),
                "{}: `Document::{name}` is public and changes the document; make it pub(crate), \
                 or a command (P4)",
                path.display()
            );
        }
    }
}

#[test]
fn p4_mutator_check_catches_planted_methods() {
    assert_eq!(
        public_mutators(
            "impl Document { pub fn poke(&mut self) {} pub(crate) fn ok(&mut self) {} pub fn read(&self) {} }"
        ),
        vec!["poke".to_string()]
    );
    assert!(public_mutators("impl Document { #[cfg(feature = \"bench\")] pub fn poke(&mut self) {} }").is_empty());
    assert!(public_mutators("impl Grid { pub fn set(&mut self) {} }").is_empty());
    assert_eq!(
        public_mutators("impl Document { fn a() { { } } pub fn poke(&mut self) {} }"),
        vec!["poke".to_string()]
    );
}

/// Public exports nothing in `tests/`, `benches/` or `tools/wire-fixtures`
/// names, each with its reason.
const PUBLIC_WITHOUT_OUTSIDE_USE: &[&str] = &[
    // What `Grid::shift_for_bench` hands back.
    "Removed",
    // What `Reply::Open` and `Reply::Save` carry (R199); the app reads them
    // through the wire codec.
    "OpenInfo", "Saved", // What a `fill` operation carries (R204); the app writes them as bytes.
    "FillTo", "FillMode",
];

/// What a module file makes public: each `pub mod` and the last name of each
/// `pub use` path. `pub(crate)` and narrower are left out.
fn public_exports(source: &str) -> Vec<String> {
    let tokens = lex(source);
    let mut found = Vec::new();
    let mut at = 0;
    while at + 1 < tokens.len() {
        let public = tokens[at] == Token::Ident("pub".into());
        match (&tokens[at + 1], tokens.get(at + 2)) {
            (Token::Ident(word), Some(Token::Ident(name))) if public && word == "mod" => {
                found.push(name.clone());
            }
            (Token::Ident(word), _) if public && word == "use" => {
                let end = (at..tokens.len())
                    .find(|&i| tokens[i] == Token::Punct(';'))
                    .unwrap_or(tokens.len());
                for i in at + 2..end {
                    if let Token::Ident(name) = &tokens[i]
                        && matches!(tokens.get(i + 1), Some(Token::Punct(',' | '}' | ';')))
                    {
                        found.push(name.clone());
                    }
                }
                at = end;
            }
            _ => {}
        }
        at += 1;
    }
    found
}

#[test]
fn p4_every_public_export_is_used_outside() {
    // Modules are private and items `pub(crate)` unless the entry, `tests/`,
    // `benches/`, the wire fixtures tool or `tools/grid-dump` need them (cleanup).
    let mut outside = BTreeSet::new();
    let tools = crate_dir().join("..").join("tools");
    let fixtures = tools.join("wire-fixtures").join("src");
    let dump = tools.join("grid-dump").join("src");
    for dir in [crate_dir().join("tests"), crate_dir().join("benches"), fixtures, dump] {
        for path in files(&dir, &["rs"]) {
            for token in lex(&fs::read_to_string(&path).unwrap()) {
                if let Token::Ident(name) = token {
                    outside.insert(name);
                }
            }
        }
    }
    let src = crate_dir().join("src");
    for path in [src.join("lib.rs"), src.join("wire").join("mod.rs")] {
        for name in public_exports(&fs::read_to_string(&path).unwrap()) {
            assert!(
                outside.contains(&name) || PUBLIC_WITHOUT_OUTSIDE_USE.contains(&name.as_str()),
                "{}: `{name}` is public but nothing in tests/, benches/, tools/wire-fixtures or tools/grid-dump uses it; make it pub(crate) (P4)",
                path.display()
            );
        }
    }
}

#[test]
fn p4_export_check_catches_planted_exports() {
    assert_eq!(
        public_exports("pub mod a; mod b; pub(crate) mod c; pub use x::{Y, z::W}; pub(crate) use q::R; pub use s::T;"),
        ["a", "Y", "W", "T"]
    );
}
