//! The import report: what was rewritten, what was left out and why, what
//! the engine refused, and which formulas give a different answer from the
//! one Excel saved. As text for people, and as one JSON line for the
//! scoreboard.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::read::Plain;
use crate::wire::Drawn;

/// How many examples a tally keeps per reason.
const EXAMPLES: usize = 5;

/// Counts by reason, with a few examples of each.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub reasons: BTreeMap<String, (usize, Vec<String>)>,
}

impl Tally {
    pub fn add(&mut self, reason: &str, example: String) {
        self.add_many(reason, 1, example);
    }

    pub fn add_many(&mut self, reason: &str, count: usize, example: String) {
        let entry = self.reasons.entry(reason.to_string()).or_default();
        entry.0 += count;
        if entry.1.len() < EXAMPLES {
            entry.1.push(example);
        }
    }

    pub fn total(&self) -> usize {
        self.reasons.values().map(|(n, _)| n).sum()
    }

    pub fn count(&self, reason: &str) -> usize {
        self.reasons.get(reason).map_or(0, |(n, _)| *n)
    }

    fn text(&self, out: &mut String, title: &str) {
        let _ = writeln!(out, "\n{title}: {}", self.total());
        for (reason, (count, examples)) in &self.reasons {
            let _ = writeln!(out, "  {count:>8}  {reason}");
            for example in examples {
                let _ = writeln!(out, "            {}", clip(example));
            }
        }
    }

    fn json(&self) -> String {
        let parts: Vec<String> = self
            .reasons
            .iter()
            .map(|(reason, (n, _))| format!("{}:{n}", json(reason)))
            .collect();
        format!("{{{}}}", parts.join(","))
    }
}

/// Milliseconds per stage.
#[derive(Clone, Debug, Default)]
pub struct Times {
    pub read: f64,
    pub cut: f64,
    /// Sheets, blocks and values.
    pub values: f64,
    /// Formulas compiled and calculated.
    pub formulas: f64,
    pub compare: f64,
    /// Looks, validation and comments.
    pub looks: f64,
    pub save: f64,
    pub total: f64,
}

/// Looks, sizes, validation and comments (step 5).
#[derive(Clone, Debug, Default)]
pub struct Looks {
    /// Styled cells in a block, and of those: every part exact, every part
    /// there but some only close, and some part left out.
    pub styled: usize,
    pub exact: usize,
    pub close: usize,
    pub partly: usize,
    /// Styled empty cells outside every block, with no cell to go on.
    pub outside: usize,
    /// Columns and rows with a size of their own.
    pub sized: (usize, usize),
    /// Grids that got frozen rows, and those that got frozen columns.
    pub frozen: (usize, usize),
    /// Validated cells in a block, and those that got the rule.
    pub validated: (usize, usize),
    /// Comments, and those brought across.
    pub comments: (usize, usize),
    /// What came only close, by reason (styled cells).
    pub near: Tally,
    /// What was left out, by reason.
    pub left: Tally,
}

impl Looks {
    /// Styled cells whose every part came across, exact or close.
    pub fn across(&self) -> usize {
        self.exact + self.close
    }
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub file: String,
    pub sheets: usize,
    pub blocks: usize,
    pub blocks_per_sheet: Vec<usize>,
    pub cells: usize,
    /// Formula cells in the workbook.
    pub formulas: usize,
    /// Formulas the engine took.
    pub converted: usize,
    /// Formulas the engine took that have a saved Excel result to compare.
    pub compared: usize,
    pub same: usize,
    /// References written, and those pointing at another block.
    pub references: (usize, usize),
    /// Defined names brought across as workbook Names.
    pub names: usize,
    /// Rewrites done on the way.
    pub rewritten: Tally,
    /// Formulas the importer left out: the cell keeps its last value.
    pub left_out: Tally,
    /// What the engine refused: a formula refused keeps its last value.
    pub refused: Tally,
    /// Formulas whose result differs from Excel's, by cause.
    pub differs: Tally,
    /// Parts of the workbook not brought across yet.
    pub not_imported: Tally,
    pub looks: Looks,
    pub grid_bytes: usize,
    pub times: Times,
}

fn clip(text: &str) -> String {
    let one_line = text.replace('\n', " ");
    if one_line.chars().count() > 160 {
        one_line.chars().take(157).collect::<String>() + "..."
    } else {
        one_line
    }
}

pub fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A saved Excel value as the report shows it.
pub fn show_plain(value: Option<&Plain>) -> String {
    match value {
        None => "(nothing)".into(),
        Some(Plain::Number(n)) => format!("{n}"),
        Some(Plain::Serial(n)) => format!("{n} (date)"),
        Some(Plain::Duration(n)) => format!("{n} (duration)"),
        Some(Plain::Text(t)) => format!("{t:?}"),
        Some(Plain::Boolean(b)) => if *b { "TRUE" } else { "FALSE" }.into(),
        Some(Plain::Error(e)) => e.clone(),
    }
}

/// An engine value as the report shows it.
pub fn show_drawn(value: &Drawn) -> String {
    match value {
        Drawn::Empty => "(empty)".into(),
        Drawn::Number(n) => format!("{n}"),
        Drawn::Text(t) => format!("{t:?}"),
        Drawn::Boolean(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Drawn::Date(d) => format!("date {d}"),
        Drawn::Time(t) => format!("time {t} ms"),
        Drawn::DateTime(t) => format!("datetime {t} ms"),
        Drawn::Duration(t) => format!("duration {t} ms"),
        Drawn::Error(e) => crate::compare::error_text(*e).into(),
        Drawn::Container(k) => format!("a container (kind {k})"),
    }
}

fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        "-".into()
    } else {
        format!("{:.1}%", 100.0 * part as f64 / whole as f64)
    }
}

impl Report {
    /// The report as text, for the person who imported the file.
    pub fn text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "Import report: {}", self.file);
        let _ = writeln!(
            out,
            "\n{} sheets, {} blocks, {} cells, {} formulas.",
            self.sheets, self.blocks, self.cells, self.formulas
        );
        let _ = writeln!(
            out,
            "Converted: {} of {} formulas ({}).",
            self.converted,
            self.formulas,
            share(self.converted, self.formulas)
        );
        let _ = writeln!(
            out,
            "Same answers: {} of {} compared ({}).",
            self.same,
            self.compared,
            share(self.same, self.compared)
        );
        let _ = writeln!(
            out,
            "References: {} written, {} to another block. Names: {}.",
            self.references.0, self.references.1, self.names
        );
        let _ = writeln!(
            out,
            "Time: {:.0} ms (read {:.0}, cut {:.0}, values {:.0}, formulas {:.0}, compare {:.0}, save {:.0}). File: {} bytes.",
            self.times.total,
            self.times.read,
            self.times.cut,
            self.times.values,
            self.times.formulas,
            self.times.compare,
            self.times.save,
            self.grid_bytes
        );
        self.rewritten.text(&mut out, "Rewritten");
        self.left_out
            .text(&mut out, "Left out (the cell keeps its last value)");
        self.refused.text(
            &mut out,
            "Refused by the engine (the cell keeps its last value)",
        );
        self.differs
            .text(&mut out, "Different answer from Excel, by cause");
        self.not_imported.text(&mut out, "Not brought across yet");
        let l = &self.looks;
        let _ = writeln!(
            out,
            "\nLooks: {} of {} styled cells came across ({}): {} exact, {} close, {} with a part left out. {} styled empty cells outside every block.",
            l.across(),
            l.styled,
            share(l.across(), l.styled),
            l.exact,
            l.close,
            l.partly,
            l.outside
        );
        let _ = writeln!(
            out,
            "Sizes: {} columns and {} rows with their own size. Validation: {} of {} cells. Comments: {} of {}.",
            l.sized.0, l.sized.1, l.validated.1, l.validated.0, l.comments.1, l.comments.0
        );
        let _ = writeln!(
            out,
            "Frozen: rows in {} Grids, columns in {}.",
            l.frozen.0, l.frozen.1
        );
        l.near
            .text(&mut out, "Looks that came close (styled cells)");
        l.left.text(&mut out, "Looks left out");
        out
    }

    /// One JSON line, for the scoreboard.
    pub fn json(&self) -> String {
        let blocks: Vec<String> = self.blocks_per_sheet.iter().map(usize::to_string).collect();
        format!(
            concat!(
                "{{\"file\":{},\"sheets\":{},\"blocks\":{},\"blocks_per_sheet\":[{}],\"cells\":{},",
                "\"formulas\":{},\"converted\":{},\"compared\":{},\"same\":{},",
                "\"references\":{},\"cross_block\":{},\"names\":{},\"rewritten\":{},\"left_out\":{},",
                "\"refused\":{},\"differs\":{},\"not_imported\":{},\"grid_bytes\":{},",
                "\"looks\":{{\"styled\":{},\"exact\":{},\"close\":{},\"partly\":{},\"outside\":{},",
                "\"sized_columns\":{},\"sized_rows\":{},\"frozen_rows\":{},\"frozen_columns\":{},\"validated\":{},\"validated_across\":{},",
                "\"comments\":{},\"comments_across\":{},\"near\":{},\"left\":{}}},",
                "\"ms\":{{\"total\":{:.1},\"read\":{:.1},\"cut\":{:.1},\"values\":{:.1},",
                "\"formulas\":{:.1},\"compare\":{:.1},\"save\":{:.1}}}}}"
            ),
            json(&self.file),
            self.sheets,
            self.blocks,
            blocks.join(","),
            self.cells,
            self.formulas,
            self.converted,
            self.compared,
            self.same,
            self.references.0,
            self.references.1,
            self.names,
            self.rewritten.json(),
            self.left_out.json(),
            self.refused.json(),
            self.differs.json(),
            self.not_imported.json(),
            self.grid_bytes,
            self.looks.styled,
            self.looks.exact,
            self.looks.close,
            self.looks.partly,
            self.looks.outside,
            self.looks.sized.0,
            self.looks.sized.1,
            self.looks.frozen.0,
            self.looks.frozen.1,
            self.looks.validated.0,
            self.looks.validated.1,
            self.looks.comments.0,
            self.looks.comments.1,
            self.looks.near.json(),
            self.looks.left.json(),
            self.times.total,
            self.times.read,
            self.times.cut,
            self.times.values,
            self.times.formulas,
            self.times.compare,
            self.times.save,
        )
    }
}
