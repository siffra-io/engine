//! Grouping filled formulas as they are filed (R135): at a rebuild, runs
//! down columns and then across rows; one at a time, joining the group next
//! to the cell or pairing with a lone neighbour.

use crate::address::{Address, Step};

use super::groups::{self, Group, MAX_STEP};
use super::{Dependent, Filing, Graph, Id, NONE, Neighbours, Source, grid_cell, groupable};

impl Graph {
    /// Files every reader of a document at once, grouping filled formulas:
    /// down columns first, then across rows for those left alone. Answers
    /// the ids in the order given.
    pub(crate) fn build(&mut self, readers: Vec<(Dependent, Source, Vec<Filing>)>) -> Vec<Id> {
        let mut ids = Vec::with_capacity(readers.len());
        let mut filings = Vec::with_capacity(readers.len());
        let mut cells = Vec::new();
        for (who, source, filed) in readers {
            let cell = groupable(&filed).then(|| grid_cell(&who)).flatten();
            let id = self.allocate(who, source);
            if let Some((grid, row, column)) = cell {
                cells.push((grid, row, column, ids.len()));
            }
            ids.push(id);
            filings.push(Some(filed));
        }
        self.group_cells(cells, &ids, &mut filings);
        for (k, filed) in filings.into_iter().enumerate() {
            if let Some(filed) = filed {
                self.file_plain(ids[k], &filed);
            }
        }
        ids
    }

    /// Groups the readers at `cells` (Grid, row, column, index into `ids`
    /// and `filings`): down columns first, then across rows for those left
    /// alone. A grouped reader's filings are taken; the rest stay for the
    /// caller to file plainly.
    pub(super) fn group_cells(
        &mut self,
        mut cells: Vec<(Address, u32, u32, usize)>,
        ids: &[Id],
        filings: &mut [Option<Vec<Filing>>],
    ) {
        // Down each column, then across each row for what is left.
        for down in [true, false] {
            if down {
                cells.sort_unstable_by(|a, b| (&a.0, a.2, a.1).cmp(&(&b.0, b.2, b.1)));
            } else {
                cells.retain(|c| filings[c.3].is_some());
                cells.sort_unstable_by(|a, b| (&a.0, a.1, a.2).cmp(&(&b.0, b.1, b.2)));
            }
            let pos = |c: &(Address, u32, u32, usize)| if down { (c.2, c.1) } else { (c.1, c.2) };
            let mut i = 0;
            while i < cells.len() {
                let mut j = i + 1;
                let mut found: Option<Vec<groups::Pattern>> = None;
                let mut step = 0;
                while j < cells.len() && cells[j].0 == cells[i].0 && pos(&cells[j]).0 == pos(&cells[i]).0 {
                    let (here, before) = (pos(&cells[j]).1, pos(&cells[j - 1]).1);
                    let distance = here - before;
                    let Some(next) = filings[cells[j].3].as_deref() else {
                        break;
                    };
                    match &found {
                        None => {
                            let first = filings[cells[i].3].as_deref().unwrap_or_default();
                            if distance > MAX_STEP {
                                break;
                            }
                            match groups::patterns(first, before, next, here, down) {
                                Some(p) => found = Some(p),
                                None => break,
                            }
                            step = distance;
                        }
                        Some(p) => {
                            if distance != step || !groups::fits(p, next, here, down) {
                                break;
                            }
                        }
                    }
                    j += 1;
                }
                if let Some(patterns) = found {
                    let members: Vec<Id> = cells[i..j].iter().map(|c| ids[c.3]).collect();
                    for c in &cells[i..j] {
                        filings[c.3] = None;
                    }
                    let first = &cells[i];
                    let group = Group {
                        grid: first.0.clone(),
                        down,
                        line: pos(first).0,
                        first: pos(first).1,
                        step,
                        live: members.len() as u32,
                        ids: members,
                        entries: vec![0; patterns.len()],
                        patterns,
                    };
                    self.add_group(group);
                }
                i = j;
            }
        }
    }

    /// The formulas next to a formula's Grid cell, up to `MAX_STEP` away in
    /// each direction, that it could join.
    pub(crate) fn near(&self, who: &Dependent) -> Option<[Option<(Id, u32)>; 4]> {
        let (grid, row, column) = grid_cell(who)?;
        let at = |row: u32, column: u32| {
            let mut at = grid.clone();
            at.path.push(Step::Cell(row, column));
            self.ids.get(&Dependent::Formula(at)).copied()
        };
        let mut found = [None; 4];
        for k in 1..=MAX_STEP {
            let probes = [
                row.checked_sub(k).map(|r| (r, column)),
                row.checked_add(k).map(|r| (r, column)),
                column.checked_sub(k).map(|c| (row, c)),
                column.checked_add(k).map(|c| (row, c)),
            ];
            for (slot, probe) in found.iter_mut().zip(probes) {
                if slot.is_none()
                    && let Some((r, c)) = probe
                    && let Some(id) = at(r, c)
                {
                    *slot = Some((id, k));
                }
            }
        }
        Some(found)
    }

    /// Files one reader under what it reads, joining a group next to it
    /// when it reads in the group's shape (`near`, with what lone
    /// neighbours read).
    pub(crate) fn file(&mut self, who: Dependent, source: Source, filings: Vec<Filing>, near: Neighbours) -> Id {
        debug_assert!(!self.ids.contains_key(&who), "filed twice");
        let cell = groupable(&filings).then(|| grid_cell(&who)).flatten();
        let id = self.allocate(who, source);
        if let Some((grid, row, column)) = cell
            && self.join(id, &grid, row, column, &filings, near)
        {
            return id;
        }
        self.file_plain(id, &filings);
        id
    }

    /// Joins a group next to the cell, or makes one with a lone neighbour.
    pub(super) fn join(
        &mut self,
        id: Id,
        grid: &Address,
        row: u32,
        column: u32,
        filings: &[Filing],
        near: Neighbours,
    ) -> bool {
        for (side, near) in near.into_iter().enumerate() {
            let Some(near) = near else { continue };
            let down = side < 2;
            let (line, at) = if down { (column, row) } else { (row, column) };
            let before = side % 2 == 0;
            let group = self.of[near.id as usize];
            if group != NONE {
                let g = self.groups[group as usize].as_ref().expect("a live group");
                if g.down != down || g.line != line || g.grid != *grid || !groups::fits(&g.patterns, filings, at, down)
                {
                    continue;
                }
                let (first, last, step) = (g.first, g.last(), g.step);
                if let Some(index) = g.index_at(at) {
                    if g.ids[index] == NONE {
                        self.change_group(group, |g| {
                            g.ids[index] = id;
                            g.live += 1;
                        });
                        self.of[id as usize] = group;
                        return true;
                    }
                } else if before && step == near.distance && last + step == at {
                    self.change_group(group, |g| {
                        g.ids.push(id);
                        g.live += 1;
                    });
                    self.of[id as usize] = group;
                    return true;
                } else if !before && step == near.distance && first == at + step {
                    self.change_group(group, |g| {
                        g.ids.insert(0, id);
                        g.first = at;
                        g.live += 1;
                    });
                    self.of[id as usize] = group;
                    return true;
                }
                continue;
            }
            let Some(theirs) = &near.filings else { continue };
            let their_line = if before { at - near.distance } else { at + near.distance };
            let pair = if before {
                groups::patterns(theirs, their_line, filings, at, down)
            } else {
                groups::patterns(filings, at, theirs, their_line, down)
            };
            let Some(patterns) = pair else { continue };
            self.unfile_plain(near.id, theirs);
            let ids = if before { vec![near.id, id] } else { vec![id, near.id] };
            let group = Group {
                grid: grid.clone(),
                down,
                line,
                first: at.min(their_line),
                step: near.distance,
                live: 2,
                ids,
                entries: vec![0; patterns.len()],
                patterns,
            };
            self.add_group(group);
            return true;
        }
        false
    }

    pub(super) fn leave(&mut self, group: u32, id: Id) {
        let g = self.groups[group as usize].as_ref().expect("a live group");
        let line = match grid_cell(self.who[id as usize].as_ref().expect("a reader")) {
            Some((_, row, _)) if g.down => row,
            Some((_, _, column)) => column,
            None => return,
        };
        let Some(index) = g.index_at(line) else { return };
        if g.live <= 2 {
            // What is left is a lone formula: filed plainly.
            let g = self.take_group(group);
            for (i, &other) in g.ids.iter().enumerate() {
                if other != NONE && other != id {
                    self.of[other as usize] = NONE;
                    let filings = g.filings_at(i);
                    self.file_plain(other, &filings);
                }
            }
            return;
        }
        let last = g.ids.len() - 1;
        if index != 0 && index != last {
            // A hole: the group's entries stay as they are (over-filing).
            let g = self.groups[group as usize].as_mut().expect("a live group");
            g.ids[index] = NONE;
            g.live -= 1;
            return;
        }
        self.change_group(group, |g| {
            g.ids[index] = NONE;
            g.live -= 1;
            while g.ids.last() == Some(&NONE) {
                g.ids.pop();
            }
            let lead = g.ids.iter().take_while(|&&x| x == NONE).count();
            g.ids.drain(..lead);
            g.first += lead as u32 * g.step;
        });
    }

    pub(super) fn add_group(&mut self, group: Group) -> u32 {
        let index = match self.free_groups.pop() {
            Some(i) => i,
            None => {
                self.groups.push(None);
                self.groups.len() as u32 - 1
            }
        };
        for &member in &group.ids {
            if member != NONE {
                self.of[member as usize] = index;
            }
        }
        self.groups[index as usize] = Some(group);
        self.file_group(index);
        index
    }

    pub(super) fn take_group(&mut self, index: u32) -> Group {
        self.unfile_group(index);
        self.free_groups.push(index);
        self.groups[index as usize].take().expect("a live group")
    }

    /// Changes a group, filing its patterns again under what it now covers.
    pub(super) fn change_group(&mut self, index: u32, change: impl FnOnce(&mut Group)) {
        self.unfile_group(index);
        change(self.groups[index as usize].as_mut().expect("a live group"));
        self.file_group(index);
    }

    pub(super) fn file_group(&mut self, index: u32) {
        let g = self.groups[index as usize].as_ref().expect("a live group");
        let reader = g.grid.root;
        let filed: Vec<_> = (0..g.patterns.len()).map(|p| g.filed(p)).collect();
        let mut entries = Vec::with_capacity(filed.len());
        for (p, spot) in filed.iter().enumerate() {
            let entry = match self.free_entries.pop() {
                Some(e) => {
                    self.entries[e as usize] = (index, p as u32);
                    e
                }
                None => {
                    self.entries.push((index, p as u32));
                    self.entries.len() as u32 - 1
                }
            };
            self.put(spot, reader, entry, true);
            entries.push(entry);
        }
        self.groups[index as usize].as_mut().expect("a live group").entries = entries;
    }

    pub(super) fn unfile_group(&mut self, index: u32) {
        let g = self.groups[index as usize].as_ref().expect("a live group");
        let reader = g.grid.root;
        let filed: Vec<_> = (0..g.patterns.len()).map(|p| (g.filed(p), g.entries[p])).collect();
        for (spot, entry) in filed {
            self.put(&spot, reader, entry, false);
            self.free_entries.push(entry);
        }
    }
}
