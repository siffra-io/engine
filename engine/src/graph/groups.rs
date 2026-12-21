//! Groups of formulas in a Grid that read in the same shape (TACO, VLDB
//! 2023): a fill down a column, or across a row, with a step between members
//! (1 for a plain fill, 2 for every other row, up to `MAX_STEP`).
//!
//! Each reference of the group's formulas is one pattern. Along the group's
//! direction (rows for a fill down, columns for a fill right) each end of a
//! range is either fixed, or a fixed distance from the formula's own line:
//! running totals (FR), sliding windows (RR), RF, FF and chains (each member
//! reads the one before, RR with a distance of one). Across the direction the
//! range is the same for every member. A reference to a whole value, or to a
//! List, is the same for every member too.
//!
//! A pattern is filed once, under the rows (or columns) the whole group
//! reads. A lookup turns a hit back into the members that read the rows asked
//! for, by arithmetic on the distances: B2 gives C2:C4 of a C1:C4 group, not
//! all four.

use crate::address::Address;

use super::{Filing, Id, Lane, NONE, Rect};

/// The largest distance between two members of one group.
pub(crate) const MAX_STEP: u32 = 8;

/// One end of a range along the group's direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Fixed(u32),
    /// A distance from the member's own line.
    Relative(i64),
}

impl End {
    fn at(self, line: u32) -> i64 {
        match self {
            End::Fixed(v) => i64::from(v),
            End::Relative(d) => i64::from(line) + d,
        }
    }

    fn of(a: u32, a_line: u32, b: u32, b_line: u32) -> Option<End> {
        if a == b {
            Some(End::Fixed(a))
        } else if i64::from(a) - i64::from(a_line) == i64::from(b) - i64::from(b_line) {
            Some(End::Relative(i64::from(a) - i64::from(a_line)))
        } else {
            None
        }
    }
}

/// What one reference of a group's formulas reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pattern {
    /// The same whole value for every member.
    Whole(Address),
    /// A range of the container: its ends along the direction, and the
    /// lines it covers across it.
    Area {
        container: Address,
        lane: Lane,
        along: (End, End),
        across: (u32, u32),
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Group {
    /// The Grid the members are cells of.
    pub(crate) grid: Address,
    /// Down a column (rows vary), or across a row (columns vary).
    pub(crate) down: bool,
    /// The column (down) or row (across) every member is in.
    pub(crate) line: u32,
    /// The first member's row (down) or column (across).
    pub(crate) first: u32,
    pub(crate) step: u32,
    /// The members in order, `NONE` where one left.
    pub(crate) ids: Vec<Id>,
    pub(crate) live: u32,
    pub(crate) patterns: Vec<Pattern>,
    /// The entry each pattern is filed under.
    pub(crate) entries: Vec<u32>,
}

/// Along and across a rectangle, for a group's direction.
fn split(rect: &Rect, down: bool) -> ((u32, u32), (u32, u32)) {
    if down {
        (rect.rows, rect.columns)
    } else {
        (rect.columns, rect.rows)
    }
}

fn join(along: (u32, u32), across: (u32, u32), down: bool) -> Rect {
    if down {
        Rect {
            rows: along,
            columns: across,
        }
    } else {
        Rect {
            rows: across,
            columns: along,
        }
    }
}

fn clamp(v: i64) -> u32 {
    v.clamp(0, i64::from(u32::MAX)) as u32
}

/// The patterns two formulas share, `a` at line `a_line` and `b` at
/// `b_line`, or `None` when they don't read in one shape.
pub(crate) fn patterns(a: &[Filing], a_line: u32, b: &[Filing], b_line: u32, down: bool) -> Option<Vec<Pattern>> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    a.iter()
        .zip(b)
        .map(|pair| match pair {
            (Filing::Whole(x), Filing::Whole(y)) if x == y => Some(Pattern::Whole(x.clone())),
            (Filing::Area(x, lane, r), Filing::Area(y, other_lane, s)) if x == y && lane == other_lane => {
                let ((ra, rb), across) = split(r, down);
                let ((sa, sb), other) = split(s, down);
                if across != other {
                    return None;
                }
                Some(Pattern::Area {
                    container: x.clone(),
                    lane: *lane,
                    along: (End::of(ra, a_line, sa, b_line)?, End::of(rb, a_line, sb, b_line)?),
                    across,
                })
            }
            _ => None,
        })
        .collect()
}

/// Whether a formula at `line` reads in the group's shape.
pub(crate) fn fits(patterns: &[Pattern], filings: &[Filing], line: u32, down: bool) -> bool {
    patterns.len() == filings.len()
        && patterns.iter().zip(filings).all(|pair| match pair {
            (Pattern::Whole(x), Filing::Whole(y)) => x == y,
            (
                Pattern::Area {
                    container,
                    lane,
                    along,
                    across,
                },
                Filing::Area(y, other_lane, rect),
            ) => {
                let ((a, b), other) = split(rect, down);
                container == y
                    && lane == other_lane
                    && *across == other
                    && along.0.at(line) == i64::from(a)
                    && along.1.at(line) == i64::from(b)
            }
            _ => false,
        })
}

impl Group {
    pub(crate) fn line_of(&self, index: usize) -> u32 {
        self.first + index as u32 * self.step
    }

    pub(crate) fn last(&self) -> u32 {
        self.line_of(self.ids.len() - 1)
    }

    /// The member index at a line, if one of the group's lines is there.
    pub(crate) fn index_at(&self, line: u32) -> Option<usize> {
        if line < self.first || !(line - self.first).is_multiple_of(self.step) {
            return None;
        }
        let index = ((line - self.first) / self.step) as usize;
        (index < self.ids.len()).then_some(index)
    }

    /// What the pattern is filed under: the whole value, or the range every
    /// member's reads cover together.
    pub(crate) fn filed(&self, pattern: usize) -> Filing {
        match &self.patterns[pattern] {
            Pattern::Whole(at) => Filing::Whole(at.clone()),
            Pattern::Area {
                container,
                lane,
                along,
                across,
            } => {
                let (first, last) = (self.first, self.last());
                let low = along.0.at(first).min(along.0.at(last));
                let high = along.1.at(first).max(along.1.at(last));
                Filing::Area(
                    container.clone(),
                    *lane,
                    join((clamp(low), clamp(high)), *across, self.down),
                )
            }
        }
    }

    /// What one member reads, as a plain formula would be filed.
    pub(crate) fn filings_at(&self, index: usize) -> Vec<Filing> {
        let line = self.line_of(index);
        self.patterns
            .iter()
            .map(|pattern| match pattern {
                Pattern::Whole(at) => Filing::Whole(at.clone()),
                Pattern::Area {
                    container,
                    lane,
                    along,
                    across,
                } => Filing::Area(
                    container.clone(),
                    *lane,
                    join((clamp(along.0.at(line)), clamp(along.1.at(line))), *across, self.down),
                ),
            })
            .collect()
    }

    /// Whether every member reads the same positions for `pattern`: a
    /// whole value, or a range fixed at both ends along the direction.
    pub(crate) fn fixed(&self, pattern: usize) -> bool {
        match &self.patterns[pattern] {
            Pattern::Whole(_) => true,
            Pattern::Area { along, .. } => matches!(along, (End::Fixed(_), End::Fixed(_))),
        }
    }

    /// The members whose read of `pattern` meets `area`, or all of them.
    pub(crate) fn readers(&self, pattern: usize, area: Option<&Rect>, out: &mut Vec<Id>) {
        let count = self.ids.len() as i64;
        let (mut from, mut to) = (0i64, count - 1);
        if let (Some(area), Pattern::Area { along, across, .. }) = (area, &self.patterns[pattern]) {
            let ((low, high), (a, b)) = split(area, self.down);
            if across.0 > b || across.1 < a {
                return;
            }
            // Lines y with top(y) <= high and bottom(y) >= low.
            let (first, step) = (i64::from(self.first), i64::from(self.step));
            let mut most = i64::MAX;
            let mut least = i64::MIN;
            match along.0 {
                End::Fixed(v) if v > high => return,
                End::Fixed(_) => {}
                End::Relative(d) => most = i64::from(high) - d,
            }
            match along.1 {
                End::Fixed(v) if v < low => return,
                End::Fixed(_) => {}
                End::Relative(d) => least = i64::from(low) - d,
            }
            if least != i64::MIN {
                from = from.max((least - first + step - 1).div_euclid(step));
            }
            if most != i64::MAX {
                to = to.min((most - first).div_euclid(step));
            }
        }
        if from > to {
            return;
        }
        let members = &self.ids[from as usize..=to as usize];
        if self.live as usize == self.ids.len() {
            out.extend_from_slice(members);
        } else {
            out.extend(members.iter().copied().filter(|&id| id != NONE));
        }
    }
}
