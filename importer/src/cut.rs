//! Cuts each sheet into blocks and rewrites each formula for its block.
//!
//! Step 1 keeps the old cut from `tools/xlsx-blocks`: filled cells joined
//! to their eight neighbours, merged wherever one reference reads across
//! more than one area. Step 3 replaces it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use crate::read::{Book, Plain};
use crate::refs::{self, Area, Piece};
use crate::regions::{Box2, Regions};
use crate::shape;
use crate::split;

/// One block to make: the sheet it comes from, its name, and the sheet
/// rectangle it covers.
#[derive(Clone, Debug)]
pub struct Planned {
    pub sheet: usize,
    pub name: String,
    pub area: Box2,
}

/// Where a formula's text came from, and what it became.
#[derive(Clone, Debug)]
pub enum Rewritten {
    /// Grid formula text, starting with `=`.
    Text(String),
    /// Left out, with the reason; the cell keeps its last value.
    LeftOut(&'static str),
}

/// The blocks of a workbook, and each sheet's regions for finding a cell's
/// block.
pub struct Cut {
    pub blocks: Vec<Planned>,
    /// Per sheet, the index of its first block in `blocks`.
    first: Vec<usize>,
    regions: Vec<Regions>,
    names: Vec<Vec<String>>,
    /// Each sheet's filled area after the cut.
    bounds: Vec<Box2>,
    /// Every name given out, in lower case: block names and workbook Names
    /// share one dictionary.
    pub taken: BTreeSet<String>,
    /// Text cells that became a block's name.
    pub used_as_names: HashSet<(usize, u32, u32)>,
    /// Cells glued into an Inputs block: sheet and place, to the place
    /// they take on the sheet instead.
    moved: HashMap<(usize, u32, u32), (u32, u32)>,
    /// Ranges written with Excel's text cells left out.
    pub text_left_out: std::cell::Cell<usize>,
}

/// Rows, and the runs of columns each of them keeps.
type Band = ((u32, u32), Vec<(u32, u32)>);

/// What the new cut did, for the report.
#[derive(Clone, Debug, Default)]
pub struct CutStats {
    /// Excel tables made blocks.
    pub tables: usize,
    /// Islands split into stacked tables.
    pub splits: usize,
    /// Titles and labels that became block names.
    pub titles: usize,
    /// Blocks joined because a range read across them.
    pub merged: usize,
    /// Label and value pairs glued into Inputs blocks.
    pub glued: usize,
    /// Each sheet's blocks before references joined any (pass 5).
    pub before_reads: Vec<Vec<Box2>>,
}

/// Every rectangle formulas and names read, per sheet, and whether the read
/// may be written in parts, one per block (`split`).
fn read_rects(
    book: &Book,
    formulas: &[Vec<Option<refs::Formula>>],
    names: &[refs::Formula],
    used: &[Box2],
) -> Vec<Vec<(Box2, bool)>> {
    let mut reads: Vec<Vec<(Box2, bool)>> = vec![Vec::new(); book.sheets.len()];
    let own = formulas
        .iter()
        .enumerate()
        .flat_map(|(index, sheet)| sheet.iter().flatten().flatten().map(move |p| (index, p)));
    let named = names.iter().flatten().map(|p| (0, p));
    for (index, pieces) in own.chain(named) {
        let split = split::splittable(pieces);
        for (piece, split) in pieces.iter().zip(split) {
            if let Piece::Ref(found) = piece
                && let Some(target) = sheet_index(book, index, &found.sheet)
            {
                reads[target].push((rect_of(&found.area, &used[target]), split.is_some()));
            }
        }
    }
    reads
}

/// The sheet a reference names, by index, without case as Excel compares.
pub fn sheet_index(book: &Book, own: usize, name: &Option<String>) -> Option<usize> {
    match name {
        None => Some(own),
        Some(name) => book
            .sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name)),
    }
}

/// The rectangle a reference covers, with whole columns and rows clipped to
/// the sheet's filled area.
pub fn rect_of(area: &Area, used: &Box2) -> Box2 {
    match area {
        Area::Cells { rows, columns } => Box2 {
            rows: (rows.0.at, rows.1.at),
            columns: (columns.0.at, columns.1.at),
        },
        Area::Columns(a, b) => Box2 {
            rows: used.rows,
            columns: (a.at, b.at),
        },
        Area::Rows(a, b) => Box2 {
            rows: (a.at, b.at),
            columns: used.columns,
        },
    }
}

/// A block name R13 takes: letters, digits and spaces, not all capitals, not
/// a cell, a number, TRUE or FALSE; unique without case.
pub fn block_name(sheet: &str, part: Option<usize>, taken: &mut BTreeSet<String>) -> String {
    let mut base: String = sheet
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) {
        base = format!("Sheet {base}").trim().to_string();
    }
    if !base.chars().any(char::is_lowercase) {
        // All capitals (or no letters): capitals only at word starts.
        base = base
            .split(' ')
            .map(|w| {
                let mut cs = w.chars();
                match cs.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + &cs.as_str().to_lowercase(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !base.chars().any(char::is_lowercase) {
            base = format!("Sheet {base}");
        }
    }
    let mut name = match part {
        Some(n) => format!("{base} {n}"),
        None => base.clone(),
    };
    let mut extra = 2;
    while !taken.insert(name.to_lowercase()) {
        name = match part {
            Some(n) => format!("{base} {n} {extra}"),
            None => format!("{base} {extra}"),
        };
        extra += 1;
    }
    name
}

fn quoted(name: &str) -> String {
    if name.contains(' ') {
        format!("'{}'", name.replace('\'', "''"))
    } else {
        name.to_string()
    }
}

fn end_text(end: refs::End, column: bool, origin: u32) -> String {
    let at = end.at - origin;
    let body = if column {
        refs::letters(at)
    } else {
        (at + 1).to_string()
    };
    if end.fixed { format!("${body}") } else { body }
}

fn area_text(area: &Area, origin: (u32, u32)) -> String {
    let cell = |row: refs::End, column: refs::End| {
        format!(
            "{}{}",
            end_text(column, true, origin.1),
            end_text(row, false, origin.0)
        )
    };
    match area {
        Area::Cells { rows, columns } if rows.0 == rows.1 && columns.0 == columns.1 => {
            cell(rows.0, columns.0)
        }
        Area::Cells { rows, columns } => {
            format!("{}:{}", cell(rows.0, columns.0), cell(rows.1, columns.1))
        }
        Area::Columns(a, b) => format!(
            "{}:{}",
            end_text(*a, true, origin.1),
            end_text(*b, true, origin.1)
        ),
        Area::Rows(a, b) => format!(
            "{}:{}",
            end_text(*a, false, origin.0),
            end_text(*b, false, origin.0)
        ),
    }
}

impl Cut {
    /// The old cut: islands of touching cells, merged across every read.
    /// The old cut: islands of touching cells, merged across every read.
    /// `names` are the defined names' formulas: what they read is kept in
    /// one block too.
    pub fn islands(
        book: &Book,
        formulas: &[Vec<Option<refs::Formula>>],
        names: &[refs::Formula],
    ) -> Cut {
        let regions: Vec<Regions> = book
            .sheets
            .iter()
            .map(|s| Regions::of_cells(s.cells.iter().map(|c| (c.row, c.column))))
            .collect();
        let titles = vec![Vec::new(); book.sheets.len()];
        Cut::build_moved(
            book,
            formulas,
            names,
            regions,
            titles,
            Vec::new(),
            &HashMap::new(),
        )
        .0
    }

    /// The new cut (step 3): Excel tables, islands, the shape inside each,
    /// crumbs, then references. Answers the cut and what it did.
    pub fn shaped(
        book: &Book,
        formulas: &[Vec<Option<refs::Formula>>],
        names: &[refs::Formula],
    ) -> (Cut, CutStats) {
        let used: Vec<Box2> = book
            .sheets
            .iter()
            .map(|s| Regions::of_cells(s.cells.iter().map(|c| (c.row, c.column))).bounds())
            .collect();
        let reads = shape::Reads::new(
            read_rects(book, formulas, names, &used)
                .into_iter()
                .map(|list| list.into_iter().map(|(r, _)| r).collect())
                .collect(),
        );
        let mut regions = Vec::new();
        let mut titles = Vec::new();
        let mut used_as_names = Vec::new();
        let mut moved = HashMap::new();
        let mut stats = CutStats::default();
        for (index, sheet) in book.sheets.iter().enumerate() {
            let tables: Vec<Box2> = book
                .tables
                .iter()
                .filter(|(sheet, _)| *sheet == index)
                .map(|(_, t)| t.area)
                .collect();
            stats.tables += tables.len();
            let mut shaped =
                shape::shape(sheet, &tables, &|r, c| reads.reads(index, r, c), &|r, c| {
                    reads.in_range(index, r, c)
                });
            // Pass 4: label and value pairs glued into one Inputs Grid, to
            // the right of everything on the sheet. One pair stays put.
            let pairs = std::mem::take(&mut shaped.pairs);
            if pairs.len() >= 2 {
                let right = used[index].columns.1 + 2;
                let top = pairs[0].0.0;
                for (i, (label, value)) in pairs.iter().enumerate() {
                    let row = top + i as u32;
                    moved.insert((index, label.0, label.1), (row, right));
                    moved.insert((index, value.0, value.1), (row, right + 1));
                }
                shaped
                    .titles
                    .insert(shaped.boxes.len(), "Inputs".to_string());
                shaped.boxes.push(Box2 {
                    rows: (top, top + pairs.len() as u32 - 1),
                    columns: (right, right + 1),
                });
                stats.glued += pairs.len();
            } else {
                for (label, value) in pairs {
                    shaped.boxes.push(Box2 {
                        rows: (label.0, label.0),
                        columns: (label.1, value.1),
                    });
                }
            }
            stats.splits += shaped.splits;
            stats.titles += shaped.titles.len();
            used_as_names.extend(shaped.used_as_names.iter().map(|&(r, c)| (index, r, c)));
            let mut named: Vec<(Box2, String)> = shaped
                .titles
                .iter()
                .map(|(&i, t)| (shaped.boxes[i], t.clone()))
                .collect();
            named.sort_by_key(|(b, _)| (b.rows.0, b.columns.0));
            titles.push(named);
            let region = Regions::of_boxes(shaped.boxes);
            stats.before_reads.push(region.boxes.clone());
            regions.push(region);
        }
        let (mut cut, merged) = Cut::build_moved(
            book,
            formulas,
            names,
            regions,
            titles,
            used_as_names,
            &moved,
        );
        cut.moved = moved;
        stats.merged = merged;
        (cut, stats)
    }

    /// Pass 5 and the blocks. `moved` cells were glued elsewhere: a read of
    /// one alone doesn't join anything.
    fn build_moved(
        book: &Book,
        formulas: &[Vec<Option<refs::Formula>>],
        names: &[refs::Formula],
        mut regions: Vec<Regions>,
        titles: Vec<Vec<(Box2, String)>>,
        used_as_names: Vec<(usize, u32, u32)>,
        moved: &HashMap<(usize, u32, u32), (u32, u32)>,
    ) -> (Cut, usize) {
        let used: Vec<Box2> = regions.iter().map(Regions::bounds).collect();
        let mut reads: Vec<Vec<Box2>> = read_rects(book, formulas, names, &used)
            .into_iter()
            .enumerate()
            .map(|(index, list)| {
                list.into_iter()
                    // A read in parts joins nothing, unless it meets no
                    // block at all: then it makes one, as any read does.
                    .filter(|(r, split)| !split || !regions[index].boxes.iter().any(|b| b.meets(r)))
                    .map(|(r, _)| r)
                    .collect()
            })
            .collect();
        for (index, list) in reads.iter_mut().enumerate() {
            list.retain(|r| {
                !(r.rows.0 == r.rows.1
                    && r.columns.0 == r.columns.1
                    && moved.contains_key(&(index, r.rows.0, r.columns.0)))
            });
        }
        let mut merged = 0;
        for (index, list) in reads.into_iter().enumerate() {
            let before = regions[index].boxes.len();
            regions[index].merge_reads(list);
            merged += before.saturating_sub(regions[index].boxes.len());
        }
        let mut taken = BTreeSet::new();
        let mut blocks = Vec::new();
        let mut first = Vec::new();
        let mut names = Vec::new();
        for (index, (sheet, r)) in book.sheets.iter().zip(&regions).enumerate() {
            first.push(blocks.len());
            let many = r.boxes.len() > 1;
            let mut sheet_names = Vec::new();
            for (i, area) in r.boxes.iter().enumerate() {
                let title = titles[index]
                    .iter()
                    .find(|(b, _)| area.holds(b))
                    .map(|(_, t)| t);
                let name = match title {
                    Some(t) => block_name(t, None, &mut taken),
                    None => block_name(&sheet.name, many.then_some(i + 1), &mut taken),
                };
                sheet_names.push(name.clone());
                blocks.push(Planned {
                    sheet: index,
                    name,
                    area: *area,
                });
            }
            names.push(sheet_names);
        }
        let bounds = regions.iter().map(Regions::bounds).collect();
        (
            Cut {
                blocks,
                first,
                regions,
                names,
                bounds,
                taken,
                used_as_names: used_as_names.into_iter().collect(),
                moved: HashMap::new(),
                text_left_out: Default::default(),
            },
            merged,
        )
    }

    /// A sheet's filled area: whole columns and rows are clipped to it.
    pub fn used(&self, sheet: usize) -> Box2 {
        self.bounds[sheet]
    }

    /// The block holding a sheet cell, and the cell's place in it.
    pub fn place(&self, sheet: usize, row: u32, column: u32) -> Option<(usize, u32, u32)> {
        let (row, column) = self
            .moved
            .get(&(sheet, row, column))
            .copied()
            .unwrap_or((row, column));
        let own = self.regions[sheet].find(row, column)?;
        let origin = self.regions[sheet].boxes[own].origin();
        Some((self.first[sheet] + own, row - origin.0, column - origin.1))
    }

    /// A range with Excel's text and TRUE/FALSE cells left out, as the
    /// ranges between them (at most 16), when it holds any and every one is
    /// typed in (not a formula's answer). `None` when it holds none or can't.
    fn without_text(
        &self,
        book: &Book,
        target: usize,
        found: &refs::Found,
    ) -> Option<Vec<refs::Found>> {
        let rect = rect_of(&found.area, &self.bounds[target]);
        if rect.rows.0 == rect.rows.1 && rect.columns.0 == rect.columns.1 {
            return None;
        }
        let cells = &book.sheets[target].cells;
        let start = cells.partition_point(|c| c.row < rect.rows.0);
        let end = cells.partition_point(|c| c.row <= rect.rows.1);
        let mut holes: BTreeSet<(u32, u32)> = BTreeSet::new();
        for c in &cells[start..end] {
            if c.column < rect.columns.0 || c.column > rect.columns.1 {
                continue;
            }
            match (&c.value, &c.formula) {
                (Some(Plain::Text(_) | Plain::Boolean(_)), None) => {
                    holes.insert((c.row, c.column));
                }
                (Some(Plain::Text(_) | Plain::Boolean(_)), Some(_)) => return None,
                _ => {}
            }
        }
        if holes.is_empty() {
            return None;
        }
        // Each row's runs of columns without a hole; rows with the same runs
        // go together.
        let runs = |row: u32| {
            let mut out = Vec::new();
            let mut from = rect.columns.0;
            for &(_, c) in holes.range((row, rect.columns.0)..=(row, rect.columns.1)) {
                if c > from {
                    out.push((from, c - 1));
                }
                from = c + 1;
            }
            if from <= rect.columns.1 {
                out.push((from, rect.columns.1));
            }
            out
        };
        let mut bands: Vec<Band> = Vec::new();
        let mut row = rect.rows.0;
        while row <= rect.rows.1 {
            // Rows with no hole share one band without a look at each.
            let next_hole = holes.range((row, 0)..).next().map(|&(r, _)| r);
            let (to, these) = match next_hole {
                Some(r) if r == row => (row, runs(row)),
                Some(r) if r <= rect.rows.1 => (r - 1, vec![rect.columns]),
                _ => (rect.rows.1, vec![rect.columns]),
            };
            match bands.last_mut() {
                Some((rows, last)) if *last == these && rows.1 + 1 == row => rows.1 = to,
                _ => bands.push(((row, to), these)),
            }
            row = to + 1;
        }
        let parts: Vec<refs::Found> = bands
            .iter()
            .flat_map(|(rows, runs)| {
                runs.iter().map(move |columns| refs::Found {
                    sheet: found.sheet.clone(),
                    area: Area::Cells {
                        rows: (
                            refs::End {
                                at: rows.0,
                                fixed: true,
                            },
                            refs::End {
                                at: rows.1,
                                fixed: true,
                            },
                        ),
                        columns: (
                            refs::End {
                                at: columns.0,
                                fixed: true,
                            },
                            refs::End {
                                at: columns.1,
                                fixed: true,
                            },
                        ),
                    },
                })
            })
            .collect();
        // A part of blank cells only, between blocks, adds nothing.
        let parts: Vec<refs::Found> = parts
            .into_iter()
            .filter(|p| {
                let r = rect_of(&p.area, &self.bounds[target]);
                self.regions[target].boxes.iter().any(|b| b.meets(&r))
            })
            .collect();
        (!parts.is_empty() && parts.len() <= 16).then_some(parts)
    }

    /// A range across blocks as one piece per block it meets, for a
    /// function that may take it in parts (`split`). The cells between the
    /// blocks are blank. `None` when it meets no block.
    fn split_text(
        &self,
        target: usize,
        own_block: usize,
        rect: &Box2,
        counts: &mut (usize, usize),
    ) -> Option<String> {
        let mut parts = Vec::new();
        for (block, b) in self.regions[target].boxes.iter().enumerate() {
            if !b.meets(rect) {
                continue;
            }
            let end = |at| refs::End { at, fixed: true };
            let area = Area::Cells {
                rows: (
                    end(b.rows.0.max(rect.rows.0)),
                    end(b.rows.1.min(rect.rows.1)),
                ),
                columns: (
                    end(b.columns.0.max(rect.columns.0)),
                    end(b.columns.1.min(rect.columns.1)),
                ),
            };
            let body = area_text(&area, b.origin());
            counts.0 += 1;
            if self.first[target] + block == own_block {
                parts.push(body);
            } else {
                counts.1 += 1;
                parts.push(format!("{}!{body}", quoted(&self.names[target][block])));
            }
        }
        // Cells glued into Inputs are read where they went.
        let mut moved: Vec<(u32, u32)> = self
            .moved
            .iter()
            .filter(|((sheet, r, c), _)| {
                *sheet == target
                    && rect.holds(&Box2 {
                        rows: (*r, *r),
                        columns: (*c, *c),
                    })
            })
            .map(|(_, &to)| to)
            .collect();
        moved.sort_unstable();
        for (r, c) in moved {
            // Already in, when the range reaches where it went.
            if rect.holds(&Box2 {
                rows: (r, r),
                columns: (c, c),
            }) {
                continue;
            }
            let block = self.regions[target].find(r, c)?;
            let origin = self.regions[target].boxes[block].origin();
            let end = |at| refs::End { at, fixed: true };
            let body = area_text(
                &Area::Cells {
                    rows: (end(r), end(r)),
                    columns: (end(c), end(c)),
                },
                origin,
            );
            counts.0 += 1;
            if self.first[target] + block == own_block {
                parts.push(body);
            } else {
                counts.1 += 1;
                parts.push(format!("{}!{body}", quoted(&self.names[target][block])));
            }
        }
        (!parts.is_empty()).then(|| parts.join(","))
    }

    /// A formula's Grid text, written for the block it sits in. Counts the
    /// references it writes, and those that point at another block.
    pub fn rewrite(
        &self,
        book: &Book,
        pieces: &[Piece],
        own_sheet: usize,
        own_block: usize,
        counts: &mut (usize, usize),
    ) -> Rewritten {
        let mut text = String::from("=");
        let split = split::splittable(pieces);
        let mut expanded: Vec<(Piece, bool)> = Vec::with_capacity(pieces.len());
        for (piece, function) in pieces.iter().zip(split) {
            match (piece, function) {
                (Piece::Ref(found), Some(f)) if split::SKIP_TEXT.contains(&f) => {
                    let parts = sheet_index(book, own_sheet, &found.sheet)
                        .and_then(|target| self.without_text(book, target, found));
                    match parts {
                        Some(parts) => {
                            self.text_left_out.set(self.text_left_out.get() + 1);
                            for (n, part) in parts.into_iter().enumerate() {
                                if n > 0 {
                                    expanded.push((Piece::Text(",".into()), false));
                                }
                                expanded.push((Piece::Ref(part), true));
                            }
                        }
                        None => expanded.push((piece.clone(), true)),
                    }
                }
                _ => expanded.push((piece.clone(), function.is_some())),
            }
        }
        for (piece, split) in &expanded {
            let split = *split;
            match piece {
                Piece::Text(t) => text.push_str(t),
                Piece::Ref(found) => {
                    let Some(target) = sheet_index(book, own_sheet, &found.sheet) else {
                        return Rewritten::LeftOut("reference to a missing sheet");
                    };
                    // A cell glued into Inputs is read where it went.
                    let moved;
                    let found = match found.area {
                        Area::Cells { rows, columns }
                            if rows.0.at == rows.1.at && columns.0.at == columns.1.at =>
                        {
                            match self.moved.get(&(target, rows.0.at, columns.0.at)) {
                                Some(&(r, c)) => {
                                    let at = |e: refs::End, at| refs::End { at, fixed: e.fixed };
                                    moved = refs::Found {
                                        sheet: found.sheet.clone(),
                                        area: Area::Cells {
                                            rows: (at(rows.0, r), at(rows.1, r)),
                                            columns: (at(columns.0, c), at(columns.1, c)),
                                        },
                                    };
                                    &moved
                                }
                                None => found,
                            }
                        }
                        _ => found,
                    };
                    let rect = rect_of(&found.area, &self.bounds[target]);
                    let Some(block) = self.regions[target].find_box(&rect) else {
                        if split
                            && let Some(parts) = self.split_text(target, own_block, &rect, counts)
                        {
                            text.push_str(&parts);
                            continue;
                        }
                        return Rewritten::LeftOut("reference outside every block");
                    };
                    let origin = self.regions[target].boxes[block].origin();
                    let body = area_text(&found.area, origin);
                    counts.0 += 1;
                    if self.first[target] + block == own_block {
                        text.push_str(&body);
                    } else {
                        counts.1 += 1;
                        let _ = write!(text, "{}!{body}", quoted(&self.names[target][block]));
                    }
                }
            }
        }
        Rewritten::Text(text)
    }
}
