//! How many stored elements of a container sit at each depth, so the
//! container's depth (R22) stays exact when one element changes, without
//! looking at the others.

use crate::limits::MAX_DEPTH;

/// Counts of stored elements by their own depth. Plain values have depth 0
/// and never change a container's depth, so they aren't counted, and a
/// container holding only plain values allocates nothing. A slot that passed
/// `check_depth` has a depth below `MAX_DEPTH`, so every other one has a
/// place.
#[derive(Clone, Debug, Default)]
pub(crate) struct DepthCount {
    at: Option<Box<[usize; MAX_DEPTH]>>,
}

impl DepthCount {
    pub(crate) fn add(&mut self, depth: usize) {
        if depth > 0 {
            self.at.get_or_insert_with(|| Box::new([0; MAX_DEPTH]))[depth] += 1;
        }
    }

    pub(crate) fn remove(&mut self, depth: usize) {
        if let Some(at) = self.at.as_mut().filter(|_| depth > 0) {
            at[depth] -= 1;
        }
    }

    /// The container's depth: one more than its deepest element, and 1 when
    /// it holds none deeper than a plain value.
    pub(crate) fn depth(&self) -> usize {
        1 + self
            .at
            .as_ref()
            .and_then(|at| at.iter().rposition(|&count| count > 0))
            .unwrap_or(0)
    }
}
