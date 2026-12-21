//! Scheduled aggregation calls and the values they return (R185/R205).
use super::group_axis::{GroupAxis, crossed};
use super::group_data::GroupData;
use super::group_functions::GroupFunctions;
use super::group_settings::GroupSettings;
use super::lambda_common::list_of;
use crate::eval::{Drive, Next, Tell};
use crate::{EngineError, ErrorKind, Literal, Value};
use std::collections::{HashMap, HashSet};

pub(super) type GroupJob = (usize, usize, usize, usize);

pub(super) struct Grouping {
    pub(super) row: GroupAxis,
    pub(super) col: GroupAxis,
    pub(super) row_data: GroupData,
    pub(super) col_data: GroupData,
    pub(super) values: GroupData,
    pub(super) functions: GroupFunctions,
    pub(super) settings: GroupSettings,
    pub(super) pivot: bool,
    pub(super) answers: HashMap<GroupJob, Value>,
    /// A two-argument callback's denominator list, by (row node, column node, value field).
    denominators: HashMap<(usize, usize, usize), Value>,
    /// What a built-in PERCENTOF is given as its denominator, by the same
    /// key: a one-item List holding the denominator's SUM when that is a
    /// finite Number (PERCENTOF adds up its second argument the same way,
    /// so the answer is the same), else the whole list.
    totals: HashMap<(usize, usize, usize), Value>,
    /// The denominator whose SUM was just asked for.
    summing: Option<(usize, usize, usize)>,
    jobs: Vec<GroupJob>,
    next: usize,
    tell: Tell,
}

impl Grouping {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        tell: Tell,
        row: GroupAxis,
        col: GroupAxis,
        row_data: GroupData,
        col_data: GroupData,
        values: GroupData,
        functions: GroupFunctions,
        settings: GroupSettings,
        pivot: bool,
    ) -> Result<Self, EngineError> {
        let mut run = Grouping {
            row,
            col,
            row_data,
            col_data,
            values,
            functions,
            settings,
            pivot,
            answers: HashMap::new(),
            denominators: HashMap::new(),
            totals: HashMap::new(),
            summing: None,
            jobs: Vec::new(),
            next: 0,
            tell,
        };
        let rows = run.row.ordered(|_, _| Value::Empty);
        let cols = if pivot {
            run.col.ordered(|_, _| Value::Empty)
        } else {
            vec![0]
        };
        // Validate the output shape before scheduling callbacks or allocating their answers.
        run.check_shape(rows.len(), cols.len())?;
        let mut found = HashSet::new();
        for r in rows {
            for &c in &cols {
                for v in 0..run.used_values() {
                    for f in 0..run.functions.functions.len() {
                        found.insert((r, c, v, f));
                    }
                }
            }
        }
        for (axis, is_row) in [(&run.row, true), (&run.col, false)] {
            for &order in &axis.sort {
                let index = order.unsigned_abs() as usize - 1;
                if index >= axis.width {
                    for id in 0..axis.nodes.len() {
                        let (v, f) = run.measure(index - axis.width);
                        found.insert(if is_row { (id, 0, v, f) } else { (0, id, v, f) });
                    }
                }
            }
        }
        run.jobs = found.into_iter().collect();
        run.jobs.sort_unstable();
        Ok(run)
    }

    pub(super) fn answer(&self, r: usize, c: usize, v: usize, f: usize) -> Value {
        self.answers
            .get(&(r, c, v, f))
            .cloned()
            .unwrap_or_else(|| Value::text(""))
    }

    pub(super) fn teller(&self) -> &Tell {
        &self.tell
    }

    pub(super) fn measure(&self, index: usize) -> (usize, usize) {
        if self.functions.functions.len() > 1 {
            (0, index)
        } else {
            (index, 0)
        }
    }

    fn data(&self, rows: &[usize], column: usize) -> Result<Value, EngineError> {
        list_of(rows.iter().map(|&row| self.values.get(row, column).clone()).collect())
    }

    /// A two-argument callback's denominator list, made once per key.
    fn denominator_list(&mut self, key: (usize, usize, usize)) -> Result<Value, EngineError> {
        if let Some(list) = self.denominators.get(&key) {
            return Ok(list.clone());
        }
        let (dr, dc, v) = key;
        let list = self.data(&crossed(&self.row, dr, &self.col, dc), v)?;
        self.denominators.insert(key, list.clone());
        Ok(list)
    }

    /// The row and column nodes whose shared rows a two-argument callback divides by.
    fn denominator(&self, row: usize, col: usize) -> (usize, usize) {
        match self.settings.relative {
            0 => (0, col),
            1 => (row, 0),
            3 => (row, self.col.nodes[col].parent),
            4 => (self.row.nodes[row].parent, col),
            _ => (0, 0),
        }
    }
}

impl Drive for Grouping {
    fn step(&mut self, answer: Option<Value>) -> Result<Next, EngineError> {
        if let Some(answer) = answer {
            if let Some(key) = self.summing.take() {
                let total = match answer {
                    Value::Literal(Literal::Number(n)) if n.is_finite() => list_of(vec![Value::number(n)])?,
                    _ => self.denominator_list(key)?,
                };
                self.totals.insert(key, total);
            } else {
                let answer = match answer {
                    Value::Function(_) => self.tell.fail(ErrorKind::Calc, "uncalled_function").into(),
                    Value::List(_) | Value::Array(_) | Value::Object(_) | Value::Table(_) | Value::Grid(_) => self
                        .tell
                        .fail(ErrorKind::Value, "expected_scalar_aggregation")
                        .received(&answer)
                        .into(),
                    plain => plain,
                };
                self.answers.insert(self.jobs[self.next - 1], answer);
            }
        }
        while let Some(&(r, c, v, f)) = self.jobs.get(self.next) {
            let members = crossed(&self.row, r, &self.col, c);
            if members.is_empty() {
                self.next += 1;
                // No matching observation is an empty pivot position, not a fabricated zero.
                self.answers.insert((r, c, v, f), Value::text(""));
                continue;
            }
            let mut given = vec![(self.data(&members, v)?, false)];
            if self.functions.functions[f].two {
                let (dr, dc) = self.denominator(r, c);
                let key = (dr, dc, v);
                let list = if self.functions.functions[f].name == "PERCENTOF"
                    && let Some(sum) = self.functions.sum.clone()
                {
                    match self.totals.get(&key) {
                        Some(total) => total.clone(),
                        None => {
                            // Add the denominator up once, then come back to this job.
                            self.summing = Some(key);
                            let list = self.denominator_list(key)?;
                            return Ok(Next::Call(sum, vec![(list, false)]));
                        }
                    }
                } else {
                    self.denominator_list(key)?
                };
                given.push((list, false));
            }
            self.next += 1;
            return Ok(Next::Call(self.functions.functions[f].function.clone(), given));
        }
        Ok(Next::Done(self.output()?))
    }
}
