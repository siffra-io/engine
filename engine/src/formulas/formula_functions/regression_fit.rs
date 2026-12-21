//! R213: column-pivoted orthogonal projections with the shared LU solve.
use super::pivoted_lu::{LuFailure, PivotedLu};
use super::regression_data::RegressionData;
use super::regression_precision::{RegressionCoordinates, RegressionWide, sum};

pub(super) struct RegressionFit {
    pub y: RegressionCoordinates,
    pub x: Vec<RegressionCoordinates>,
    pub beta: Vec<RegressionWide>,
    pub active: Vec<usize>,
    variances: Vec<f64>,
    intercept_leverage: f64,
    pub residual: f64,
    pub total: f64,
    pub df: usize,
    pub residual_resolved: bool,
}

fn dot(a: &[RegressionWide], b: &[RegressionWide]) -> RegressionWide {
    sum(a.iter().zip(b).map(|(a, b)| a.mul(*b)))
}

// Retain the pivot direction's length in the dot product so the projected
// triangular system has unit pivots.
fn project(values: &mut [RegressionWide], direction: &[RegressionWide], length: RegressionWide) -> RegressionWide {
    let weight = dot(values, direction).div(length);
    if weight.hi != 0.0 {
        for (value, direction) in values.iter_mut().zip(direction) {
            *value = value.sub(direction.mul(weight));
        }
    }
    weight
}

struct RegressionProjection {
    active: Vec<usize>,
    triangular: Vec<RegressionWide>,
    rhs: Vec<RegressionWide>,
    pivots: Vec<f64>,
}

fn projected_system(x: &[RegressionCoordinates], y: &RegressionCoordinates, constant: bool) -> RegressionProjection {
    let mut columns: Vec<_> = x.iter().map(|column| column.deviations.clone()).collect();
    let mut target = y.deviations.clone();
    let scales: Vec<_> = x.iter().map(|column| 2.0 * column.scale.ln()).collect();
    let mut lengths: Vec<_> = columns.iter().map(|values| dot(values, values)).collect();
    // Compare each residual with its own input's double-word rounding
    // bound, including centring. Independent small predictors still count.
    let noise = 64.0 * f64::EPSILON.powi(2) * (target.len() + x.len()) as f64;
    let floors: Vec<_> = lengths.iter().map(|length| length.hi * noise.powi(2)).collect();
    let score = |c: usize, length: RegressionWide| length.hi.ln() + scales[c];
    let mut scores: Vec<_> = lengths
        .iter()
        .enumerate()
        .map(|(c, &length)| score(c, length))
        .collect();
    let mut order: Vec<_> = (0..x.len()).collect();
    let mut active = Vec::new();
    let mut projections = Vec::new();
    let mut rhs = Vec::new();
    let mut pivots = Vec::new();

    // Column-pivoted modified Gram–Schmidt, selecting the largest residual
    // in original units with logarithmic scores to avoid overflow.
    let max_rank = target.len().saturating_sub(usize::from(constant)).min(x.len());
    for step in 0..max_rank {
        let Some(pivot) = (step..order.len())
            .filter(|&i| lengths[order[i]].hi > floors[order[i]])
            .max_by(|&i, &j| scores[order[i]].total_cmp(&scores[order[j]]))
        else {
            break;
        };
        order.swap(step, pivot);
        let column = order[step];
        let direction = std::mem::take(&mut columns[column]);
        let length = lengths[column];
        active.push(column);
        pivots.push(length.hi);
        rhs.push(project(&mut target, &direction, length));
        let mut row = vec![RegressionWide::default(); x.len()];
        row[column] = RegressionWide::from(1.0);
        for &c in &order[step + 1..] {
            row[c] = project(&mut columns[c], &direction, length);
            if row[c].hi != 0.0 {
                lengths[c] = dot(&columns[c], &columns[c]);
                scores[c] = score(c, lengths[c]);
            }
        }
        projections.push(row);
    }
    let triangular = projections
        .into_iter()
        .flat_map(|row| active.iter().map(move |&c| row[c]))
        .collect();
    RegressionProjection {
        active,
        triangular,
        rhs,
        pivots,
    }
}

fn variance_factors(lu: &PivotedLu, pivots: &[f64], offsets: &[RegressionWide]) -> (Vec<f64>, f64) {
    let rank = pivots.len();
    let mut diagonal = vec![0.0; rank];
    let mut intercept = 0.0;
    let mut rhs = vec![0.0; rank];
    let mut answer = vec![0.0; rank];
    // For X = QT, the covariance factor is T⁻¹ diag(1 / sqrt(dot(Qᵢ,Qᵢ))).
    // Its rows give marginal variances, and x=0 gives intercept leverage.
    for (column, pivot) in pivots.iter().enumerate() {
        rhs[column] = (1.0 / pivot).sqrt();
        lu.solve(&rhs, &mut answer);
        rhs[column] = 0.0;
        for (variance, weight) in diagonal.iter_mut().zip(&answer) {
            *variance += weight.powi(2);
        }
        let at_zero = sum(offsets
            .iter()
            .zip(&answer)
            .map(|(offset, weight)| offset.mul(RegressionWide::from(*weight))));
        intercept += at_zero.hi.powi(2);
    }
    (diagonal, intercept)
}

impl RegressionFit {
    pub(super) fn new(data: &RegressionData, constant: bool, stats: bool) -> Result<Self, LuFailure> {
        let y = RegressionCoordinates::new(&data.y, constant);
        let x: Vec<_> = (0..data.columns)
            .map(|c| RegressionCoordinates::new(&data.x.iter().map(|row| row[c]).collect::<Vec<_>>(), constant))
            .collect();
        let RegressionProjection {
            active,
            triangular,
            rhs,
            pivots,
        } = projected_system(&x, &y, constant);
        let rank = active.len();
        let mut beta = vec![RegressionWide::default(); data.columns];
        let mut variances = Vec::new();
        let mut intercept_leverage = 1.0 / data.y.len() as f64;
        if rank != 0 {
            let lu = PivotedLu::factor(triangular.iter().map(|value| value.hi).collect(), rank)?;
            let mut solution = vec![RegressionWide::default(); rank];
            let mut residual: Vec<_> = rhs.iter().map(|value| value.hi).collect();
            let mut correction = vec![0.0; rank];
            // Recover the low words using compensated backward residuals
            // of the same projected system.
            for _ in 0..3 {
                lu.solve(&residual, &mut correction);
                for (coefficient, correction) in solution.iter_mut().zip(&correction) {
                    *coefficient = coefficient.add(RegressionWide::from(*correction));
                }
                for (r, row) in triangular.chunks_exact(rank).enumerate() {
                    residual[r] = rhs[r].sub(dot(row, &solution)).hi;
                }
            }
            for (&column, coefficient) in active.iter().zip(solution) {
                beta[column] = coefficient;
            }
            if stats {
                let offsets: Vec<_> = active.iter().map(|&column| x[column].offset(0.0)).collect();
                let (diagonal, leverage) = variance_factors(&lu, &pivots, &offsets);
                variances = diagonal;
                intercept_leverage += leverage;
            }
        }
        if beta.iter().any(|n| !n.hi.is_finite()) {
            return Err(LuFailure::NonFinite);
        }
        let mut residual_resolved = false;
        let residual = (0..data.y.len())
            .map(|r| {
                let fitted = sum(beta.iter().zip(&x).map(|(b, x)| b.mul(x.deviations[r])));
                let residual = y.deviations[r].sub(fitted).hi;
                let magnitudes = y.deviations[r].hi.abs()
                    + beta
                        .iter()
                        .zip(&x)
                        .map(|(b, x)| b.hi.abs() * x.deviations[r].hi.abs())
                        .sum::<f64>();
                // Bound the local double-word dot/centering rounding terms.
                // No residual is clamped. An unresolved denominator is refused
                // only in F, rather than printing a noise-derived huge ratio.
                let noise = 64.0 * f64::EPSILON.powi(2) * (data.y.len() + rank + 1) as f64 * magnitudes;
                residual_resolved |= residual.abs() > noise;
                residual.powi(2)
            })
            .sum();
        let total = sum(y.deviations.iter().map(|v| v.mul(*v))).hi;
        let constant_columns = x
            .iter()
            .filter(|x| x.deviations.iter().all(|v| v.hi == 0.0 && v.lo == 0.0))
            .count();
        let df = data
            .y
            .len()
            .saturating_sub(rank + constant_columns + usize::from(constant));
        Ok(Self {
            y,
            x,
            beta,
            active,
            variances,
            intercept_leverage,
            residual,
            total,
            df,
            residual_resolved,
        })
    }

    pub(super) fn coefficient(&self, column: usize) -> f64 {
        let beta = self.beta[column].hi;
        let ratio = self.y.scale / self.x[column].scale;
        if ratio.is_finite() && ratio != 0.0 {
            beta * ratio
        } else {
            (beta * self.y.scale) / self.x[column].scale
        }
    }

    pub(super) fn prediction(&self, query: &[f64]) -> f64 {
        let prediction = self.y.value(
            self.beta
                .iter()
                .zip(&self.x)
                .zip(query)
                .map(|((b, x), q)| b.mul(x.offset(*q)))
                .fold(RegressionWide::default(), RegressionWide::add),
        );
        if prediction.is_finite() {
            return prediction;
        }
        // Far extrapolation may overflow normalized x even for y=x. Use
        // original coefficients with a scaled dot product in that case.
        let intercept = self.y.value(sum(self
            .beta
            .iter()
            .zip(&self.x)
            .map(|(b, x)| RegressionWide::default().sub(b.mul(x.offset(0.0))))));
        let scale = query.iter().map(|q| q.abs()).fold(intercept.abs(), f64::max);
        let scale = if scale == 0.0 { 1.0 } else { scale };
        let normalized = sum(query
            .iter()
            .enumerate()
            .map(|(c, q)| RegressionWide::from(self.coefficient(c)).mul(RegressionWide::from(*q / scale))))
        .add(RegressionWide::from(intercept / scale));
        normalized.mul(RegressionWide::from(scale)).hi
    }

    pub(super) fn standard_error(&self, column: Option<usize>) -> f64 {
        if self.df == 0 {
            return 0.0;
        }
        let variance = self.residual / self.df as f64;
        match column {
            Some(column) => self.active.iter().position(|&c| c == column).map_or(0.0, |i| {
                let sigma = (variance * self.variances[i]).sqrt();
                let ratio = self.y.scale / self.x[column].scale;
                if ratio.is_finite() && ratio != 0.0 {
                    sigma * ratio
                } else {
                    (sigma * self.y.scale) / self.x[column].scale
                }
            }),
            None => (variance * self.intercept_leverage).sqrt() * self.y.scale,
        }
    }
}
