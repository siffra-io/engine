//! R205: one typed grouping hierarchy, independent of aggregation.
use super::group_data::{GroupData, GroupKey, key};
use super::lookup::fail;
use crate::sort::{SortKey, compare};
use crate::{Call, Value};
use std::collections::HashMap;

pub(super) struct GroupNode {
    pub(super) label: Value,
    pub(super) level: usize,
    pub(super) members: Vec<usize>,
    pub(super) parent: usize,
    pub(super) children: Vec<usize>,
}

pub(super) struct GroupAxis {
    pub(super) width: usize,
    pub(super) nodes: Vec<GroupNode>,
    pub(super) depth: i32,
    pub(super) sort: Vec<i32>,
    pub(super) table: bool,
    /// Each source row's deepest node, or `NONE` for a row the filter dropped.
    leaf: Vec<usize>,
}

const NONE: usize = usize::MAX;

impl GroupAxis {
    pub(super) fn new(
        call: &Call<'_, '_>,
        data: &GroupData,
        rows: &[usize],
        argument: usize,
        depth: i32,
        sort: Vec<i32>,
        table: bool,
    ) -> Result<Self, Value> {
        if data.columns == 0 {
            return Err(fail(call, argument, "missing_group_fields"));
        }
        let mut nodes = vec![GroupNode {
            label: Value::Empty,
            level: 0,
            members: rows.to_vec(),
            parent: 0,
            children: Vec::new(),
        }];
        let mut found = HashMap::<(usize, GroupKey), usize>::new();
        let mut leaf = vec![NONE; data.rows];
        for &r in rows {
            let mut parent = 0;
            for c in 0..data.columns {
                let value = data.get(r, c);
                let key = (parent, key(call, value, argument)?);
                let id = if let Some(&id) = found.get(&key) {
                    id
                } else {
                    let id = nodes.len();
                    nodes.push(GroupNode {
                        label: value.clone(),
                        level: c + 1,
                        members: Vec::new(),
                        parent,
                        children: Vec::new(),
                    });
                    nodes[parent].children.push(id);
                    found.insert(key, id);
                    id
                };
                nodes[id].members.push(r);
                parent = id;
            }
            leaf[r] = parent;
        }
        Ok(GroupAxis {
            width: data.columns,
            nodes,
            depth,
            sort,
            table,
            leaf,
        })
    }

    /// GROUPBY's column axis: one total node holding every kept row.
    pub(super) fn total(source_rows: usize, rows: Vec<usize>) -> Self {
        let mut leaf = vec![NONE; source_rows];
        for &r in &rows {
            leaf[r] = 0;
        }
        GroupAxis {
            width: 0,
            nodes: vec![GroupNode {
                label: Value::Empty,
                level: 0,
                members: rows,
                parent: 0,
                children: Vec::new(),
            }],
            depth: 0,
            sort: Vec::new(),
            table: false,
            leaf,
        }
    }

    /// Whether a source row belongs to a node: walks up from the row's leaf, at most `width` steps.
    pub(super) fn contains(&self, node: usize, row: usize) -> bool {
        let mut at = self.leaf[row];
        if at == NONE {
            return false;
        }
        let level = self.nodes[node].level;
        while self.nodes[at].level > level {
            at = self.nodes[at].parent;
        }
        at == node
    }

    /// Stable R73 order within each level; a Table relationship sorts leaves independently.
    pub(super) fn ordered(&self, scores: impl Fn(usize, usize) -> Value) -> Vec<usize> {
        let compare_nodes = |a: &usize, b: &usize| {
            for &order in &self.sort {
                let index = order.unsigned_abs() as usize - 1;
                let (x, y) = if index < self.width {
                    let (Some(x), Some(y)) = (self.value(*a, index), self.value(*b, index)) else {
                        continue;
                    };
                    (x.clone(), y.clone())
                } else {
                    (scores(*a, index - self.width), scores(*b, index - self.width))
                };
                let compared = compare(&SortKey::of(&x), &SortKey::of(&y), order < 0);
                if !compared.is_eq() {
                    return compared;
                }
            }
            for column in 0..self.nodes[*a].level.min(self.nodes[*b].level) {
                let (Some(a), Some(b)) = (self.value(*a, column), self.value(*b, column)) else {
                    continue;
                };
                let compared = compare(&SortKey::of(a), &SortKey::of(b), false);
                if !compared.is_eq() {
                    return compared;
                }
            }
            std::cmp::Ordering::Equal
        };
        if self.table {
            let mut leaves: Vec<_> = self
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.level == self.width)
                .map(|(id, _)| id)
                .collect();
            leaves.sort_by(compare_nodes);
            if self.depth < 0 {
                leaves.insert(0, 0);
            } else if self.depth > 0 {
                leaves.push(0);
            }
            return leaves;
        }
        let mut sorted: Vec<_> = self.nodes.iter().map(|node| node.children.clone()).collect();
        for children in &mut sorted {
            children.sort_by(&compare_nodes);
        }
        let mut result = Vec::new();
        let mut stack = vec![(0, false)];
        while let Some((id, visited)) = stack.pop() {
            let level = self.nodes[id].level;
            let leaf = level == self.width;
            let total = self.depth != 0 && level < self.depth.unsigned_abs() as usize && !leaf;
            if leaf || (total && (visited || self.depth < 0)) {
                result.push(id);
            }
            if !visited && !leaf {
                if total && self.depth > 0 {
                    stack.push((id, true));
                }
                stack.extend(sorted[id].iter().rev().map(|&id| (id, false)));
            }
        }
        result
    }

    pub(super) fn label(&self, node: usize, column: usize) -> Value {
        if let Some(value) = self.value(node, column) {
            value.clone()
        } else if node == 0 && column == 0 {
            Value::text(if self.depth.abs() > 1 { "Grand Total" } else { "Total" })
        } else {
            Value::text("")
        }
    }

    fn value(&self, mut node: usize, column: usize) -> Option<&Value> {
        if self.nodes[node].level <= column {
            return None;
        }
        while self.nodes[node].level > column + 1 {
            node = self.nodes[node].parent;
        }
        Some(&self.nodes[node].label)
    }
}

/// The rows in both a row node and a column node, ascending. Walks only the smaller member
/// list and tests the other axis per row, so a total node never costs a pass over every row.
pub(super) fn crossed(row: &GroupAxis, r: usize, col: &GroupAxis, c: usize) -> Vec<usize> {
    let (a, b) = (&row.nodes[r].members, &col.nodes[c].members);
    if a.len() <= b.len() {
        a.iter().copied().filter(|&x| col.contains(c, x)).collect()
    } else {
        b.iter().copied().filter(|&x| row.contains(r, x)).collect()
    }
}
