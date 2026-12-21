//! Dense LU with partial row pivoting, shared by determinant and inverse.

pub(super) enum LuFailure {
    Singular,
    NonFinite,
}

pub(super) struct PivotedLu {
    size: usize,
    factors: Vec<f64>,
    permutation: Vec<usize>,
    sign: f64,
}

impl PivotedLu {
    pub(super) fn factor(mut factors: Vec<f64>, size: usize) -> Result<Self, LuFailure> {
        let mut permutation: Vec<_> = (0..size).collect();
        let mut sign = 1.0;
        for col in 0..size {
            let pivot_row = (col..size)
                .max_by(|&a, &b| factors[a * size + col].abs().total_cmp(&factors[b * size + col].abs()))
                .unwrap();
            let pivot = factors[pivot_row * size + col];
            if !pivot.is_finite() {
                return Err(LuFailure::NonFinite);
            }
            // Estimate rounding noise from the updates that formed this
            // pivot. A small untouched diagonal entry has a zero bound.
            let noise = (0..col)
                .map(|k| (factors[pivot_row * size + k] * factors[k * size + col]).abs() * f64::EPSILON)
                .sum::<f64>();
            if pivot == 0.0 || pivot.abs() < noise {
                return Err(if factors.iter().all(|n| n.is_finite()) {
                    LuFailure::Singular
                } else {
                    LuFailure::NonFinite
                });
            }
            if pivot_row != col {
                for k in 0..size {
                    factors.swap(col * size + k, pivot_row * size + k);
                }
                permutation.swap(col, pivot_row);
                sign = -sign;
            }
            let (upper, below) = factors.split_at_mut((col + 1) * size);
            let pivot_line = &upper[col * size..];
            for row in below.chunks_exact_mut(size) {
                row[col] /= pivot;
                let multiplier = row[col];
                if multiplier != 0.0 {
                    for (cell, &value) in row[col + 1..].iter_mut().zip(&pivot_line[col + 1..]) {
                        *cell -= multiplier * value;
                    }
                }
            }
        }
        if factors.iter().any(|n| !n.is_finite()) {
            return Err(LuFailure::NonFinite);
        }
        Ok(Self {
            size,
            factors,
            permutation,
            sign,
        })
    }

    pub(super) fn determinant(&self) -> f64 {
        let mut diagonal: Vec<_> = (0..self.size).map(|i| self.factors[i * self.size + i]).collect();
        diagonal.sort_unstable_by(|a, b| a.abs().total_cmp(&b.abs()));
        let (mut low, mut high) = (0, diagonal.len());
        let mut determinant = self.sign;
        // Alternate factors from the two ends to avoid overflowing or
        // underflowing on a prefix when the full determinant is representable.
        while low < high {
            if determinant.abs() > 1.0 {
                determinant *= diagonal[low];
                low += 1;
            } else {
                high -= 1;
                determinant *= diagonal[high];
            }
        }
        determinant
    }

    pub(super) fn solve(&self, rhs: &[f64], solution: &mut [f64]) {
        let n = self.size;
        for row in 0..n {
            let start = row * n;
            let correction: f64 = self.factors[start..start + row]
                .iter()
                .zip(&solution[..row])
                .map(|(a, b)| a * b)
                .sum();
            solution[row] = rhs[self.permutation[row]] - correction;
        }
        for row in (0..n).rev() {
            let start = row * n;
            let correction: f64 = self.factors[start + row + 1..start + n]
                .iter()
                .zip(&solution[row + 1..])
                .map(|(a, b)| a * b)
                .sum();
            solution[row] = (solution[row] - correction) / self.factors[start + row];
        }
    }
}
