//! Splits one sheet into regions: rectangles of connected filled cells,
//! merged where they overlap and where one reference reads across more than
//! one, so that every reference lands inside one region.

use std::collections::{HashMap, HashSet};

/// A rectangle of sheet positions, both ends included: rows, then columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Box2 {
    pub rows: (u32, u32),
    pub columns: (u32, u32),
}

impl Box2 {
    pub fn origin(&self) -> (u32, u32) {
        (self.rows.0, self.columns.0)
    }
    pub fn meets(&self, o: &Box2) -> bool {
        self.rows.0 <= o.rows.1
            && o.rows.0 <= self.rows.1
            && self.columns.0 <= o.columns.1
            && o.columns.0 <= self.columns.1
    }
    pub fn holds(&self, o: &Box2) -> bool {
        self.rows.0 <= o.rows.0
            && o.rows.1 <= self.rows.1
            && self.columns.0 <= o.columns.0
            && o.columns.1 <= self.columns.1
    }
    pub fn join(&self, o: &Box2) -> Box2 {
        Box2 {
            rows: (self.rows.0.min(o.rows.0), self.rows.1.max(o.rows.1)),
            columns: (
                self.columns.0.min(o.columns.0),
                self.columns.1.max(o.columns.1),
            ),
        }
    }
}

/// The regions of one sheet, sorted by first row, never overlapping.
pub struct Regions {
    pub boxes: Vec<Box2>,
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

impl Regions {
    /// Filled cells joined to their eight neighbours.
    pub fn of_cells(cells: impl Iterator<Item = (u32, u32)>) -> Regions {
        let cells: Vec<(u32, u32)> = cells.collect();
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
        let mut boxes: HashMap<usize, Box2> = HashMap::new();
        for (i, &(r, c)) in cells.iter().enumerate() {
            let at = Box2 {
                rows: (r, r),
                columns: (c, c),
            };
            let k = root(&mut parent, i);
            boxes
                .entry(k)
                .and_modify(|b| *b = b.join(&at))
                .or_insert(at);
        }
        let mut regions = Regions {
            boxes: boxes.into_values().collect(),
        };
        regions.settle();
        regions
    }

    /// Boxes made elsewhere, merged where they overlap.
    pub fn of_boxes(boxes: Vec<Box2>) -> Regions {
        let mut regions = Regions { boxes };
        regions.settle();
        regions
    }

    /// Everything filled, or one cell for an empty sheet.
    pub fn bounds(&self) -> Box2 {
        self.boxes
            .iter()
            .copied()
            .reduce(|a, b| a.join(&b))
            .unwrap_or(Box2 {
                rows: (0, 0),
                columns: (0, 0),
            })
    }

    /// Merges overlapping boxes until none overlap, then sorts them.
    fn settle(&mut self) {
        loop {
            self.boxes.sort_by_key(|b| (b.rows.0, b.columns.0));
            let mut merged = false;
            let mut out: Vec<Box2> = Vec::with_capacity(self.boxes.len());
            for b in self.boxes.drain(..) {
                let mut b = b;
                let mut i = 0;
                while i < out.len() {
                    if out[i].meets(&b) {
                        b = b.join(&out.swap_remove(i));
                        merged = true;
                        i = 0;
                    } else {
                        i += 1;
                    }
                }
                out.push(b);
            }
            self.boxes = out;
            if !merged {
                break;
            }
        }
    }

    /// Makes every read rectangle land inside one box: a rectangle that
    /// meets several boxes joins them, and one that meets none is a box of
    /// its own (an empty area some formula reads).
    pub fn merge_reads(&mut self, reads: Vec<Box2>) {
        let unique: HashSet<Box2> = reads.into_iter().collect();
        let mut reads: Vec<Box2> = unique.into_iter().collect();
        reads.sort_by_key(|b| (b.rows.0, b.columns.0, b.rows.1, b.columns.1));
        loop {
            let mut changed = false;
            for read in &reads {
                if self.boxes.iter().any(|b| b.holds(read)) {
                    continue;
                }
                let mut joined = *read;
                self.boxes.retain(|b| {
                    if b.meets(read) {
                        joined = joined.join(b);
                        false
                    } else {
                        true
                    }
                });
                self.boxes.push(joined);
                changed = true;
            }
            self.settle();
            if !changed {
                break;
            }
        }
    }

    /// The box holding a cell.
    pub fn find(&self, row: u32, column: u32) -> Option<usize> {
        self.find_box(&Box2 {
            rows: (row, row),
            columns: (column, column),
        })
    }

    /// The box holding a whole rectangle.
    pub fn find_box(&self, rect: &Box2) -> Option<usize> {
        let end = self.boxes.partition_point(|b| b.rows.0 <= rect.rows.0);
        self.boxes[..end].iter().rposition(|b| b.holds(rect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_merges() {
        let cells = [(0, 0), (1, 1), (5, 5), (5, 6), (9, 0)];
        let mut r = Regions::of_cells(cells.into_iter());
        assert_eq!(r.boxes.len(), 3);
        r.merge_reads(vec![Box2 {
            rows: (0, 5),
            columns: (0, 5),
        }]);
        // The read joins the first two; (9, 0) stays on its own.
        assert_eq!(r.boxes.len(), 2);
        assert!(r.find(1, 1).is_some());
        assert_eq!(r.find(0, 0), r.find(5, 6));
    }
}
