//! The new cut (step 3), passes 2 to 4: islands, the shape inside each
//! island, and crumbs. Pass 1 (Excel tables) comes in as boxes already
//! made; pass 5 (references) is `Regions::merge_reads`.
//!
//! - **Islands**: filled cells joined to their eight neighbours.
//! - **Shape**: a title line on top (one text cell over a wider island)
//!   is taken off and becomes the block's name; an island holding two tables
//!   one under the other (a header row of text right after rows of numbers)
//!   is split there.
//! - **Crumbs**: a lone text cell just above a block names it.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::read::{Cell, Plain, Sheet};
use crate::regions::Box2;

/// What a row holds: filled cells, text cells, number or formula cells.
#[derive(Clone, Copy, Debug, Default)]
struct Row {
    filled: usize,
    text: usize,
    numbers: usize,
}

/// One sheet cut into boxes, with the names its titles give.
#[derive(Clone, Debug, Default)]
pub struct Shaped {
    pub boxes: Vec<Box2>,
    /// Title text by box (index into `boxes`).
    pub titles: HashMap<usize, String>,
    /// Text cells used as a block's name: not written as cells.
    pub used_as_names: Vec<(u32, u32)>,
    /// How many islands were split into stacked tables.
    pub splits: usize,
    /// Label and value pairs standing alone, for one Inputs block: the
    /// label's place, then the value's. Not in `boxes`.
    pub pairs: Vec<((u32, u32), (u32, u32))>,
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Filled cells joined to their eight neighbours: each island's cells.
fn islands(cells: &[(u32, u32)]) -> Vec<Vec<(u32, u32)>> {
    let index: HashMap<(u32, u32), usize> =
        cells.iter().enumerate().map(|(i, &c)| (c, i)).collect();
    let mut parent: Vec<usize> = (0..cells.len()).collect();
    for (i, &(r, c)) in cells.iter().enumerate() {
        for (dr, dc) in [(-1i64, -1i64), (-1, 0), (-1, 1), (0, -1)] {
            let (nr, nc) = (i64::from(r) + dr, i64::from(c) + dc);
            if nr < 0 || nc < 0 {
                continue;
            }
            if let Some(&j) = index.get(&(nr as u32, nc as u32)) {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[a] = b;
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
    for (i, &c) in cells.iter().enumerate() {
        let k = root(&mut parent, i);
        groups.entry(k).or_default().push(c);
    }
    groups.into_values().collect()
}

fn bounds(cells: &[(u32, u32)]) -> Box2 {
    let mut b = Box2 {
        rows: (u32::MAX, 0),
        columns: (u32::MAX, 0),
    };
    for &(r, c) in cells {
        b.rows = (b.rows.0.min(r), b.rows.1.max(r));
        b.columns = (b.columns.0.min(c), b.columns.1.max(c));
    }
    b
}

/// A column or two along the right edge that runs on where the rest of an
/// island stops (a running formula beside report pages, say) glues tables
/// stacked with blank rows between them. When two rows running hold only
/// those columns, they come off as their own island and the rest is cut
/// again.
fn strip_edges(list: Vec<Vec<(u32, u32)>>) -> Vec<Vec<(u32, u32)>> {
    let mut out = Vec::with_capacity(list.len());
    for island in list {
        let b = bounds(&island);
        if b.columns.1 - b.columns.0 < 5 {
            out.push(island);
            continue;
        }
        let mut split = None;
        for wide in [1, 2] {
            let edge = b.columns.1 + 1 - wide;
            let mut rows: HashMap<u32, (bool, bool)> = HashMap::new();
            for &(r, c) in &island {
                let row = rows.entry(r).or_default();
                if c >= edge {
                    row.0 = true;
                } else {
                    row.1 = true;
                }
            }
            // Two rows in a row hold only the edge: a blank band beside it.
            let band = rows.iter().any(|(&r, &(e, rest))| {
                e && !rest && rows.get(&(r + 1)).is_some_and(|&(e, rest)| e && !rest)
            });
            if band {
                split = Some(edge);
                break;
            }
        }
        let Some(edge) = split else {
            out.push(island);
            continue;
        };
        let (strip, rest): (Vec<_>, Vec<_>) = island.into_iter().partition(|&(_, c)| c >= edge);
        out.push(strip);
        out.extend(islands(&rest));
    }
    out
}

/// Sheet places, row then column.
type Cells = Vec<(u32, u32)>;

/// Cells sticking out of a table: a top row of one cell over a row of more
/// (a title or a note), a bottom row of one text cell under a row of more (a
/// footnote), and a first or last column of one cell. Only from an island
/// three columns wide and four rows tall or more. Answers the rest, and
/// what came off, in order.
fn peel(
    mut island: Vec<(u32, u32)>,
    by_place: &HashMap<(u32, u32), &Cell>,
) -> (Vec<(u32, u32)>, Cells) {
    let mut off = Vec::new();
    loop {
        let b = bounds(&island);
        if b.columns.1 - b.columns.0 < 2 || b.rows.1 - b.rows.0 < 3 {
            break;
        }
        let in_row = |r: u32| island.iter().filter(|c| c.0 == r).count();
        let in_column = |k: u32| island.iter().filter(|c| c.1 == k).count();
        let first_in_row = |r: u32| island.iter().copied().find(|c| c.0 == r);
        let first_in_column = |k: u32| island.iter().copied().find(|c| c.1 == k);
        let text = |c: (u32, u32)| by_place.get(&c).is_some_and(|cell| is_text(cell));
        let cut = if in_row(b.rows.0) == 1 && in_row(b.rows.0 + 1) >= 2 {
            first_in_row(b.rows.0)
        } else if in_row(b.rows.1) == 1
            && in_row(b.rows.1 - 1) >= 2
            && first_in_row(b.rows.1).is_some_and(text)
        {
            first_in_row(b.rows.1)
        } else if in_column(b.columns.0) == 1 {
            first_in_column(b.columns.0)
        } else if in_column(b.columns.1) == 1 {
            first_in_column(b.columns.1)
        } else {
            None
        };
        let Some(cell) = cut else { break };
        island.retain(|&c| c != cell);
        off.push(cell);
    }
    off.sort_unstable();
    (island, off)
}

/// Tables side by side with no gap: when the columns' kinds repeat (text,
/// number, number, text, number, number), each repeat is a table.
fn side_by_side(
    part: Vec<(u32, u32)>,
    by_place: &HashMap<(u32, u32), &Cell>,
) -> Vec<Vec<(u32, u32)>> {
    let b = bounds(&part);
    let width = (b.columns.1 - b.columns.0 + 1) as usize;
    if width < 4 || b.rows.1 - b.rows.0 < 2 {
        return vec![part];
    }
    // Each column's kind: mostly text, mostly numbers, or empty.
    let mut tally = vec![(0usize, 0usize); width];
    for at in &part {
        let i = (at.1 - b.columns.0) as usize;
        match by_place.get(at) {
            Some(cell) if numeric(cell) => tally[i].1 += 1,
            Some(_) => tally[i].0 += 1,
            None => {}
        }
    }
    let kinds: Vec<u8> = tally
        .iter()
        .map(|&(t, n)| match (t, n) {
            (0, 0) => 0,
            (t, n) if t >= n => 1,
            _ => 2,
        })
        .collect();
    let period = (2..=width / 2)
        .filter(|p| width.is_multiple_of(*p))
        .find(|&p| {
            let first = &kinds[..p];
            first.contains(&1) && first.contains(&2) && kinds.chunks(p).all(|chunk| chunk == first)
        });
    let Some(p) = period else { return vec![part] };
    let mut pieces = vec![Vec::new(); width / p];
    for at in part {
        pieces[(at.1 - b.columns.0) as usize / p].push(at);
    }
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

/// Whether a cell holds a number, a date, a TRUE/FALSE or a formula.
fn numeric(cell: &Cell) -> bool {
    cell.formula.is_some()
        || matches!(
            cell.value,
            Some(Plain::Number(_) | Plain::Serial(_) | Plain::Duration(_) | Plain::Boolean(_))
        )
}

/// A table with a blank row or column inside: the parts on either side of
/// a gap of one or two lines join when they line up. Above and below: the
/// same columns (within one) and the same kinds facing each other across
/// the gap, and the lower part doesn't start with a row of headers. Side by
/// side: mostly the same rows, and one side is a narrow column of labels.
fn join_gaps(
    list: Vec<Vec<(u32, u32)>>,
    by_place: &HashMap<(u32, u32), &Cell>,
) -> Vec<Vec<(u32, u32)>> {
    let boxes: Vec<Box2> = list.iter().map(|c| bounds(c)).collect();
    let mut parent: Vec<usize> = (0..list.len()).collect();
    let mut by_top: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut by_left: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, b) in boxes.iter().enumerate() {
        by_top.entry(b.rows.0).or_default().push(i);
        by_left.entry(b.columns.0).or_default().push(i);
    }
    let kind = |r: u32, c: u32| by_place.get(&(r, c)).map(|cell| numeric(cell));
    let near = |a: u32, b: u32, by: u32| a.abs_diff(b) <= by;
    for (i, a) in boxes.iter().enumerate() {
        // Below.
        for (_, list_below) in by_top.range(a.rows.1 + 2..=a.rows.1 + 3) {
            for &j in list_below {
                let b = &boxes[j];
                // Two lone label and value pairs stay apart: they go to Inputs.
                if list[i].len() == 2
                    && list[j].len() == 2
                    && a.rows.0 == a.rows.1
                    && b.rows.0 == b.rows.1
                {
                    continue;
                }
                if !(near(a.columns.0, b.columns.0, 1) && near(a.columns.1, b.columns.1, 1)) {
                    continue;
                }
                let (mut agree, mut seen) = (0, 0);
                let mut header = 0;
                let mut first_row = 0;
                for c in b.columns.0.max(a.columns.0)..=b.columns.1.min(a.columns.1) {
                    let above = (a.rows.0..=a.rows.1).rev().take(3).find_map(|r| kind(r, c));
                    let below = kind(b.rows.0, c);
                    if let Some(k) = below {
                        first_row += 1;
                        header += usize::from(!k);
                    }
                    if let (Some(x), Some(y)) = (above, below) {
                        seen += 1;
                        agree += usize::from(x == y);
                    }
                }
                // A row of text only (two cells or more) in the first two
                // rows below the gap starts a new table: its title or
                // field names.
                let text_row = |r: u32| {
                    let (mut filled, mut text) = (0, 0);
                    for c in b.columns.0..=b.columns.1 {
                        if let Some(k) = kind(r, c) {
                            filled += 1;
                            text += usize::from(!k);
                        }
                    }
                    filled >= 2 && text == filled
                };
                let starts_with_headers = (first_row >= 2 && header == first_row)
                    || (b.rows.1 > b.rows.0 && text_row(b.rows.0 + 1));
                if seen > 0 && agree * 5 >= seen * 3 && !starts_with_headers {
                    let (x, y) = (root(&mut parent, i), root(&mut parent, j));
                    parent[x] = y;
                }
            }
        }
        // To the right.
        for (_, list_right) in by_left.range(a.columns.1 + 2..=a.columns.1 + 3) {
            for &j in list_right {
                let b = &boxes[j];
                // A narrow side (labels) joins across the gap; two wide
                // tables side by side stay apart.
                let width = |x: &Box2| x.columns.1 - x.columns.0 + 1;
                let height = |x: &Box2| x.rows.1 - x.rows.0 + 1;
                let shared = (a.rows.1.min(b.rows.1) + 1).saturating_sub(a.rows.0.max(b.rows.0));
                let lined = shared * 10 >= height(a).min(height(b)) * 7
                    && shared * 2 >= height(a).max(height(b));
                let tight = near(a.rows.0, b.rows.0, 1) && near(a.rows.1, b.rows.1, 1);
                let kinds = |x: &Box2| {
                    (x.columns.0..=x.columns.1)
                        .map(|c| {
                            let (mut t, mut n) = (0, 0);
                            for r in x.rows.0..=x.rows.1 {
                                match kind(r, c) {
                                    Some(true) => n += 1,
                                    Some(false) => t += 1,
                                    None => {}
                                }
                            }
                            (t > 0, n > t)
                        })
                        .collect::<Vec<_>>()
                };
                let repeat = width(a) == width(b) && kinds(a) == kinds(b);
                if (lined && width(a) <= 2) || (tight && width(b) >= 2 && !repeat) {
                    let (x, y) = (root(&mut parent, i), root(&mut parent, j));
                    parent[x] = y;
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
    for (i, cells) in list.into_iter().enumerate() {
        let k = root(&mut parent, i);
        groups.entry(k).or_default().extend(cells);
    }
    groups.into_values().collect()
}

/// A header with a blank row or two under it, then its data: Excel users
/// often leave that gap. An island of text rows only (at most three, the
/// last with two cells or more) joins the island right under it when their
/// columns overlap.
fn join_headers(
    mut list: Vec<Vec<(u32, u32)>>,
    by_place: &HashMap<(u32, u32), &Cell>,
) -> Vec<Vec<(u32, u32)>> {
    list.sort_by_key(|cells| bounds(cells).rows.0);
    let header = |cells: &[(u32, u32)]| {
        let b = bounds(cells);
        let last = cells.iter().filter(|&&(r, _)| r == b.rows.1).count();
        b.rows.1 - b.rows.0 < 3
            && last >= 2
            && cells
                .iter()
                .all(|at| by_place.get(at).is_some_and(|c| is_text(c)))
    };
    let mut i = 0;
    while i < list.len() {
        if header(&list[i]) {
            let top = bounds(&list[i]);
            let below = (0..list.len()).filter(|&j| j != i).find(|&j| {
                let b = bounds(&list[j]);
                let gap = b.rows.0.saturating_sub(top.rows.1 + 1);
                let shared = top.columns.1.min(b.columns.1) as i64
                    - top.columns.0.max(b.columns.0) as i64
                    + 1;
                let narrow =
                    (top.columns.1 - top.columns.0 + 1).min(b.columns.1 - b.columns.0 + 1) as i64;
                b.rows.0 > top.rows.1 && (1..=2).contains(&gap) && shared * 2 > narrow
            });
            if let Some(j) = below {
                let moved = list.remove(j);
                let i = if j < i { i - 1 } else { i };
                list[i].extend(moved);
                continue;
            }
        }
        i += 1;
    }
    list
}

/// Whether a cell is plain text (not a formula).
fn is_text(cell: &Cell) -> bool {
    cell.formula.is_none() && matches!(cell.value, Some(Plain::Text(_)))
}

/// Cuts one sheet. `tables` are pass 1's boxes; `read` says whether any
/// formula reads a cell.
pub fn shape(
    sheet: &Sheet,
    tables: &[Box2],
    read: &dyn Fn(u32, u32) -> bool,
    in_range: &dyn Fn(u32, u32) -> bool,
) -> Shaped {
    let by_place: HashMap<(u32, u32), &Cell> =
        sheet.cells.iter().map(|c| ((c.row, c.column), c)).collect();
    let in_table = |r: u32, c: u32| {
        tables.iter().any(|t| {
            t.holds(&Box2 {
                rows: (r, r),
                columns: (c, c),
            })
        })
    };
    let free: Vec<(u32, u32)> = sheet
        .cells
        .iter()
        .map(|c| (c.row, c.column))
        .filter(|&(r, c)| !in_table(r, c))
        .collect();
    let mut out = Shaped {
        boxes: tables.to_vec(),
        ..Shaped::default()
    };
    let mut crumbs: Vec<(u32, u32)> = Vec::new();
    for island in join_gaps(
        join_headers(strip_edges(islands(&free)), &by_place),
        &by_place,
    ) {
        if island.len() == 1
            && by_place.get(&island[0]).is_some_and(|c| is_text(c))
            && !read(island[0].0, island[0].1)
        {
            crumbs.push(island[0]);
            continue;
        }
        // A label and its value, alone: glued into Inputs later.
        if let [a, b] = island[..] {
            let (label, value) = if a.1 < b.1 { (a, b) } else { (b, a) };
            let valued = by_place.get(&value).is_some_and(|c| {
                c.formula.is_some()
                    || matches!(
                        c.value,
                        Some(
                            Plain::Number(_)
                                | Plain::Serial(_)
                                | Plain::Boolean(_)
                                | Plain::Duration(_)
                        )
                    )
            });
            if label.0 == value.0
                && label.1 + 1 == value.1
                && by_place.get(&label).is_some_and(|c| is_text(c))
                && valued
                && !read(label.0, label.1)
                && !in_range(value.0, value.1)
            {
                out.pairs.push((label, value));
                continue;
            }
        }
        let mut title = None;
        let (island, sticking) = peel(island, &by_place);
        for cell in sticking {
            if title.is_none()
                && cell.0 < bounds(&island).rows.0
                && !read(cell.0, cell.1)
                && let Some(Plain::Text(t)) = &by_place[&cell].value
            {
                title = Some(t.trim().to_string());
                out.used_as_names.push(cell);
            } else {
                out.boxes.push(Box2 {
                    rows: (cell.0, cell.0),
                    columns: (cell.1, cell.1),
                });
            }
        }
        let b = bounds(&island);
        let top = b.rows.0;
        let mut rows: BTreeMap<u32, Row> = BTreeMap::new();
        for &(r, c) in &island {
            let row = rows.entry(r).or_default();
            row.filled += 1;
            match by_place.get(&(r, c)) {
                Some(cell) if is_text(cell) => row.text += 1,
                Some(cell) if numeric(cell) => row.numbers += 1,
                _ => {}
            }
        }
        // Stacked tables: a row of text headers right after a row with
        // numbers starts a new part, when each part keeps two rows.
        let mut starts = vec![top];
        for (&r, row) in rows.range(top + 2..) {
            let above = rows.get(&(r - 1)).copied().unwrap_or_default();
            if row.filled >= 2
                && row.text == row.filled
                && above.numbers > 0
                && r < b.rows.1
                && r >= starts[starts.len() - 1] + 2
            {
                starts.push(r);
            }
        }
        if starts.len() > 1 {
            out.splits += 1;
        }
        for (i, &start) in starts.iter().enumerate() {
            let end = starts.get(i + 1).map_or(b.rows.1, |next| next - 1);
            let part: Vec<(u32, u32)> = island
                .iter()
                .copied()
                .filter(|&(r, _)| r >= start && r <= end)
                .collect();
            if part.is_empty() {
                continue;
            }
            for (k, piece) in side_by_side(part, &by_place).into_iter().enumerate() {
                if i == 0
                    && k == 0
                    && let Some(t) = title.take()
                {
                    out.titles.insert(out.boxes.len(), t);
                }
                out.boxes.push(bounds(&piece));
            }
        }
    }
    // Crumbs: a lone text cell up to two rows above a block, over its
    // columns, names that block when it has no name yet.
    for (r, c) in crumbs {
        let below = out.boxes.iter().enumerate().find(|(i, b)| {
            b.rows.0 > r
                && b.rows.0 <= r + 2
                && b.columns.0 <= c
                && c <= b.columns.1
                && !out.titles.contains_key(i)
        });
        match below {
            Some((i, _)) => {
                if let Some(Plain::Text(t)) = &by_place[&(r, c)].value {
                    out.titles.insert(i, t.trim().to_string());
                    out.used_as_names.push((r, c));
                }
            }
            None => out.boxes.push(Box2 {
                rows: (r, r),
                columns: (c, c),
            }),
        }
    }
    out
}

/// The cells formulas read, per sheet, for asking whether one is read.
pub struct Reads {
    rects: Vec<Vec<Box2>>,
}

impl Reads {
    pub fn new(rects: Vec<Vec<Box2>>) -> Reads {
        let rects = rects
            .into_iter()
            .map(|list| {
                let unique: HashSet<Box2> = list.into_iter().collect();
                unique.into_iter().collect()
            })
            .collect();
        Reads { rects }
    }

    pub fn reads(&self, sheet: usize, row: u32, column: u32) -> bool {
        let at = Box2 {
            rows: (row, row),
            columns: (column, column),
        };
        self.rects[sheet].iter().any(|r| r.holds(&at))
    }

    /// Whether a range of more than one cell holds the cell.
    pub fn in_range(&self, sheet: usize, row: u32, column: u32) -> bool {
        let at = Box2 {
            rows: (row, row),
            columns: (column, column),
        };
        self.rects[sheet]
            .iter()
            .any(|r| (r.rows.0 != r.rows.1 || r.columns.0 != r.columns.1) && r.holds(&at))
    }
}

/// Text cells used as names, as a set, for leaving them out.
pub fn names_set(shaped: &[Shaped]) -> HashSet<(usize, u32, u32)> {
    shaped
        .iter()
        .enumerate()
        .flat_map(|(s, sh)| sh.used_as_names.iter().map(move |&(r, c)| (s, r, c)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(rows: &[&[Option<&str>]]) -> Sheet {
        let mut cells = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                let Some(v) = v else { continue };
                let (value, formula) = if let Some(f) = v.strip_prefix('=') {
                    (Some(Plain::Number(0.0)), Some(f.to_string()))
                } else if let Ok(n) = v.parse::<f64>() {
                    (Some(Plain::Number(n)), None)
                } else {
                    (Some(Plain::Text(v.to_string())), None)
                };
                cells.push(Cell {
                    row: r as u32,
                    column: c as u32,
                    value,
                    formula,
                });
            }
        }
        Sheet {
            name: "S".into(),
            cells,
            styled: Vec::new(),
            parts: Default::default(),
        }
    }

    fn b(r0: u32, r1: u32, c0: u32, c1: u32) -> Box2 {
        Box2 {
            rows: (r0, r1),
            columns: (c0, c1),
        }
    }

    #[test]
    fn a_title_names_its_table_and_stacked_tables_split() {
        let s = sheet(&[
            &[Some("Sales 2001"), None, None],
            &[Some("Item"), Some("Q1"), Some("Q2")],
            &[Some("Pens"), Some("1"), Some("2")],
            &[Some("Ink"), Some("3"), Some("=B3+1")],
            &[Some("Region"), Some("Q1"), Some("Q2")],
            &[Some("West"), Some("5"), Some("6")],
            &[Some("East"), Some("7"), Some("8")],
        ]);
        let shaped = shape(&s, &[], &|_, _| false, &|_, _| false);
        assert_eq!(shaped.boxes, vec![b(1, 3, 0, 2), b(4, 6, 0, 2)]);
        assert_eq!(
            shaped.titles.get(&0).map(String::as_str),
            Some("Sales 2001")
        );
        assert_eq!(shaped.used_as_names, vec![(0, 0)]);
        assert_eq!(shaped.splits, 1);
    }

    #[test]
    fn a_lone_label_above_names_the_block() {
        let s = sheet(&[
            &[None, Some("Rates"), None],
            &[None, None, None],
            &[Some("Tax"), Some("0.2"), None],
            &[Some("Fee"), Some("5"), None],
            &[None, None, None],
            &[None, None, Some("loose")],
        ]);
        let shaped = shape(&s, &[], &|_, _| false, &|_, _| false);
        assert_eq!(shaped.boxes, vec![b(2, 3, 0, 1), b(5, 5, 2, 2)]);
        assert_eq!(shaped.titles.get(&0).map(String::as_str), Some("Rates"));
        // A read title stays a cell.
        let kept = shape(&s, &[], &|r, c| (r, c) == (0, 1), &|_, _| false);
        assert!(kept.titles.is_empty());
        assert_eq!(kept.boxes.len(), 3);
    }
}
