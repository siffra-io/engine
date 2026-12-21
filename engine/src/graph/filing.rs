//! Intersection of resolved dependencies, including positions in nested values.

use crate::address::Address;

use super::{Filing, Lane, Rect, section};

impl Filing {
    /// Whether these dependencies cover any of the same stored positions.
    pub(crate) fn meets(&self, other: &Filing) -> bool {
        match (self, other) {
            (Filing::Name(_), _) | (_, Filing::Name(_)) => false,
            (Filing::Whole(a), Filing::Whole(b)) => a.covers(b) || b.covers(a),
            (Filing::Area(a, lane_a, area_a), Filing::Area(b, lane_b, area_b)) => {
                if a == b {
                    lane_a == lane_b && area_a.meets(area_b)
                } else {
                    contains(a, *lane_a, area_a, b) || contains(b, *lane_b, area_b, a)
                }
            }
            (Filing::Whole(at), Filing::Area(container, lane, area))
            | (Filing::Area(container, lane, area), Filing::Whole(at)) => {
                at.covers(container) || contains(container, *lane, area, at)
            }
        }
    }
}

fn contains(container: &Address, lane: Lane, area: &Rect, at: &Address) -> bool {
    container.covers(at)
        && at
            .path
            .get(container.path.len())
            .and_then(|step| section::position(*step))
            .is_some_and(|(kind, row, column)| kind == lane && area.contains(row, column))
}
