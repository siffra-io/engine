//! R107: the changed list, what the page reads again.

use std::collections::{BTreeMap, BTreeSet};

use crate::address::{Address, Root, Step};
use crate::calc::Spill;
use crate::document::{DATA, Document};
use crate::field_formulas::FieldFormulaEntry;
use crate::graph::Rect;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::lines::Axis;
use crate::names::Named;
use crate::record::{Changed, Entry};
use crate::table_rows::RowsEntry;

impl Document {
    /// R107: the changed list for the entries applied and what the
    /// recalculation after them did.
    pub(crate) fn changed_list(
        &self,
        entries: &[Entry],
        recalculated: &crate::calc::Recalculated,
        spills: &BTreeMap<Address, BTreeMap<(u32, u32), Spill>>,
    ) -> Changed {
        let mut changed = Changed {
            done: recalculated.done,
            held: recalculated.held.clone(),
            ..Changed::default()
        };
        let data = self.keys.id(DATA);
        let mut cells: BTreeSet<(Address, [u32; 4])> = BTreeSet::new();
        let slot = |at: &Address, changed: &mut Changed, cells: &mut BTreeSet<(Address, [u32; 4])>| {
            if let Root::Block(id) = at.root {
                changed.blocks.insert(id);
            }
            match (data, at.path.first(), at.path.get(1)) {
                (Some(data), Some(Step::Key(key)), Some(Step::Cell(row, column))) if *key == data => {
                    let grid = Address {
                        root: at.root,
                        path: vec![Step::Key(data)],
                    };
                    let anchor = (*row, *column);
                    cells.insert((grid.clone(), [*row, *row, *column, *column]));
                    // A spill drawn from this cell, before and after (R84).
                    for map in [spills, &self.calc.spills] {
                        if let Some(spill) = map.get(&grid).and_then(|spills| spills.get(&anchor)) {
                            cells.insert((
                                grid.clone(),
                                [
                                    spill.area.rows.0,
                                    spill.area.rows.1,
                                    spill.area.columns.0,
                                    spill.area.columns.1,
                                ],
                            ));
                        }
                    }
                }
                _ => {
                    changed.properties.insert(at.clone());
                }
            }
        };
        for entry in entries {
            match entry {
                Entry::Slot { at, .. }
                | Entry::Rows(RowsEntry { at, .. })
                | Entry::FieldFormula(FieldFormulaEntry { at, .. }) => slot(at, &mut changed, &mut cells),
                Entry::Block { id, .. } => {
                    changed.blocks.insert(*id);
                    changed.properties.insert(Address::block(*id));
                }
                Entry::Named { id, .. } => {
                    changed.properties.insert(Address::name(*id));
                }
                Entry::Sheet { id, .. } => {
                    changed.sheets.insert(*id);
                }
                Entry::Comment { id, .. } => {
                    changed.comments.insert(*id);
                }
                Entry::Settings { .. } => changed.settings = true,
                Entry::NamedStyle { .. } => changed.named_styles = true,
                Entry::Lines { block, axis, shift, .. } => {
                    changed.blocks.insert(*block);
                    if let Some(data) = data {
                        let grid = Address::block(*block).then(Step::Key(data));
                        let start = shift.start();
                        let area = match axis {
                            Axis::Rows => ((start, GRID_ROWS - 1), (0, GRID_COLUMNS - 1)),
                            Axis::Columns => ((0, GRID_ROWS - 1), (start, GRID_COLUMNS - 1)),
                        };
                        cells.insert((grid, [area.0.0, area.0.1, area.1.0, area.1.1]));
                    }
                }
                Entry::LineLook { block, axis, line, .. } | Entry::LineValidation { block, axis, line, .. } => {
                    changed.blocks.insert(*block);
                    if let Some(data) = data {
                        let grid = Address::block(*block).then(Step::Key(data));
                        let area = match axis {
                            Axis::Rows => [*line, *line, 0, GRID_COLUMNS - 1],
                            Axis::Columns => [0, GRID_ROWS - 1, *line, *line],
                        };
                        cells.insert((grid, area));
                    }
                }
                Entry::Look { .. } | Entry::Validation { .. } | Entry::Unresolved { .. } => {}
            }
        }
        for at in recalculated.formulas.iter().chain(&recalculated.checks) {
            slot(at, &mut changed, &mut cells);
        }
        self.named_results(&mut changed, &cells);
        changed.cells = cells
            .into_iter()
            .map(|(grid, [r0, r1, c0, c1])| {
                (
                    grid,
                    Rect {
                        rows: (r0, r1),
                        columns: (c0, c1),
                    },
                )
            })
            .collect();
        changed
    }
}

/// R107 (gate 8): a named reference's result is what it points at, so it
/// changes when that does.
impl Document {
    fn named_results(&self, changed: &mut Changed, cells: &BTreeSet<(Address, [u32; 4])>) {
        loop {
            let mut more = Vec::new();
            for (&id, item) in &self.names {
                let name = Address::name(id);
                let Named::Reference(reference) = &item.content else {
                    continue;
                };
                if changed.properties.contains(&name) {
                    continue;
                }
                let target = &reference.target;
                let hit = match (reference.range.is_some(), target.path.split_last()) {
                    // One cell: that cell. A range: anything in its Grid.
                    (false, Some((Step::Cell(row, column), grid))) => cells.iter().any(|(at, [r0, r1, c0, c1])| {
                        at.root == target.root
                            && at.path == grid
                            && (*r0..=*r1).contains(row)
                            && (*c0..=*c1).contains(column)
                    }),
                    (true, _) => cells
                        .iter()
                        .any(|(at, _)| at.root == target.root && target.path.starts_with(&at.path)),
                    _ => false,
                } || changed.properties.iter().any(|at| {
                    at.root == target.root && (target.path.starts_with(&at.path) || at.path.starts_with(&target.path))
                });
                if hit {
                    more.push(name);
                }
            }
            if more.is_empty() {
                return;
            }
            changed.properties.extend(more);
        }
    }
}
