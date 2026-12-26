//! One column's row ranges (R81): sorted by first row, with a tree of the
//! largest last row on top, so a lookup visits only the ranges that can
//! meet the rows asked for. Each range is 12 bytes: first row, last row and
//! a 4-byte entry. New ranges wait in a short unsorted list and are merged
//! in batches; removed ones are marked and swept on the next merge.
//!
//! Taken from the graph harness's interval index (design E).

/// One range of rows, both ends included, and the entry filed under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Span {
    pub(crate) first: u32,
    pub(crate) last: u32,
    pub(crate) entry: u32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Column {
    items: Vec<Span>,
    /// The largest last row under each tree node; leaves are `items`.
    largest: Vec<u32>,
    size: usize,
    pending: Vec<Span>,
    /// One bit per item: removed, waiting to be swept.
    gone: Vec<u64>,
    dead: usize,
}

#[cfg(test)]
impl Column {
    /// The spans of readers filed alone.
    pub(crate) fn plain_entries(&self) -> usize {
        let kept = self.items.iter().enumerate().filter(|(i, _)| !self.is_gone(*i));
        let spans = kept.map(|(_, span)| span).chain(&self.pending);
        spans.filter(|span| span.entry & super::PLAIN != 0).count()
    }
}

impl Column {
    pub(crate) fn len(&self) -> usize {
        self.items.len() + self.pending.len() - self.dead
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn is_gone(&self, i: usize) -> bool {
        self.gone[i / 64] >> (i % 64) & 1 == 1
    }

    fn rebuild_tree(&mut self) {
        let count = self.items.len();
        self.size = count.next_power_of_two().max(1);
        self.largest.clear();
        self.largest.resize(2 * self.size, 0);
        for (i, span) in self.items.iter().enumerate() {
            self.largest[self.size + i] = span.last;
        }
        for i in (1..self.size).rev() {
            self.largest[i] = self.largest[2 * i].max(self.largest[2 * i + 1]);
        }
        self.gone.clear();
        self.gone.resize(count.div_ceil(64), 0);
    }

    fn merge(&mut self) {
        self.pending.sort_unstable();
        let mut out = Vec::with_capacity(self.items.len() - self.dead + self.pending.len());
        let (mut i, mut j) = (0, 0);
        while i < self.items.len() || j < self.pending.len() {
            if i < self.items.len() && self.is_gone(i) {
                i += 1;
            } else if j >= self.pending.len() || (i < self.items.len() && self.items[i] <= self.pending[j]) {
                out.push(self.items[i]);
                i += 1;
            } else {
                out.push(self.pending[j]);
                j += 1;
            }
        }
        self.items = out;
        self.pending.clear();
        self.dead = 0;
        self.rebuild_tree();
    }

    pub(crate) fn add(&mut self, span: Span) {
        self.pending.push(span);
        if self.pending.len() > 32 + self.items.len() / 16 {
            self.merge();
        }
    }

    /// Takes out one copy of a range (a formula can read the same range
    /// twice). Answers whether it was there.
    pub(crate) fn remove(&mut self, span: Span) -> bool {
        if let Some(i) = self.pending.iter().position(|p| *p == span) {
            self.pending.swap_remove(i);
            return true;
        }
        let mut i = self.items.partition_point(|x| *x < span);
        while i < self.items.len() && self.items[i] == span && self.is_gone(i) {
            i += 1;
        }
        if i < self.items.len() && self.items[i] == span {
            self.gone[i / 64] |= 1 << (i % 64);
            self.dead += 1;
            if self.dead * 2 > self.items.len() {
                self.merge();
            }
            return true;
        }
        false
    }

    /// Moves every range starting at or after `from` by `delta` rows. The
    /// ranges before `from` must end before the first moved one would start,
    /// so the order holds (a line change takes out what meets it first).
    pub(crate) fn translate(&mut self, from: u32, delta: i64) {
        if self.dead > 0 || !self.pending.is_empty() {
            self.merge();
        }
        let i = self.items.partition_point(|x| x.first < from);
        if i == self.items.len() {
            return;
        }
        for span in &mut self.items[i..] {
            span.first = (i64::from(span.first) + delta) as u32;
            span.last = (i64::from(span.last) + delta) as u32;
        }
        self.rebuild_tree();
    }

    /// Every entry whose rows meet `first..=last`.
    pub(crate) fn query(&self, first: u32, last: u32, out: &mut Vec<u32>) {
        for span in &self.pending {
            if span.first <= last && span.last >= first {
                out.push(span.entry);
            }
        }
        let below = self.items.partition_point(|x| x.first <= last);
        if below == 0 {
            return;
        }
        // Down the tree, skipping subtrees whose largest last row is above
        // `first`. No recursion: the stack is the tree's depth, at most 64.
        let mut stack = [(0u32, 0u32, 0u32); 64];
        let mut top = 1;
        stack[0] = (1, 0, self.size as u32);
        while top > 0 {
            top -= 1;
            let (node, from, to) = stack[top];
            if from as usize >= below || self.largest[node as usize] < first {
                continue;
            }
            if to - from == 1 {
                let i = from as usize;
                if self.items[i].last >= first && !self.is_gone(i) {
                    out.push(self.items[i].entry);
                }
                continue;
            }
            let middle = (from + to) / 2;
            stack[top] = (2 * node + 1, middle, to);
            stack[top + 1] = (2 * node, from, middle);
            top += 2;
        }
    }

    /// Every entry, for a change to the whole container.
    pub(crate) fn all(&self, out: &mut Vec<u32>) {
        out.extend(self.pending.iter().map(|s| s.entry));
        for (i, span) in self.items.iter().enumerate() {
            if !self.is_gone(i) {
                out.push(span.entry);
            }
        }
    }

    #[cfg(any(test, feature = "bench"))]
    pub(crate) fn bytes(&self) -> usize {
        (self.items.capacity() + self.pending.capacity()) * 12 + self.largest.capacity() * 4 + self.gone.capacity() * 8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_meets_and_forgets_what_goes() {
        let mut column = Column::default();
        for i in 0..200u32 {
            column.add(Span {
                first: i,
                last: i + 10,
                entry: i,
            });
        }
        let mut out = Vec::new();
        column.query(50, 50, &mut out);
        out.sort_unstable();
        assert_eq!(out, (40..=50).collect::<Vec<_>>());
        assert!(column.remove(Span {
            first: 45,
            last: 55,
            entry: 45
        }));
        assert!(!column.remove(Span {
            first: 45,
            last: 55,
            entry: 45
        }));
        out.clear();
        column.query(50, 50, &mut out);
        assert_eq!(out.len(), 10);
        assert_eq!(column.len(), 199);
    }
}
