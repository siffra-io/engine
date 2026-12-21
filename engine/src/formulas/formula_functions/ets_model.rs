//! Original ETS(A,A,A) innovations equations, Hyndman & Athanasopoulos, FPP3 §8.5.
//! <https://otexts.com/fpp3/ets.html> ; no third-party implementation is used.
//! Deterministic initial states use a detrended seasonal decomposition. Smoothing
//! gains minimize squared one-step innovations within the traditional region.

pub(super) struct EtsModel {
    pub gains: [f64; 3],
    level: f64,
    trend: f64,
    seasons: Vec<f64>,
    pub errors: Vec<f64>,
    pub scale: f64,
    pub length: usize,
}

struct EtsInitial {
    level: f64,
    trend: f64,
    seasons: Vec<f64>,
}

impl EtsInitial {
    fn new(values: &[f64], period: usize) -> Self {
        let n = values.len() as f64;
        let center = (n - 1.0) / 2.0;
        let mean = values.iter().sum::<f64>() / n;
        let xx: f64 = (0..values.len()).map(|i| (i as f64 - center).powi(2)).sum();
        let mut trend = values
            .iter()
            .enumerate()
            .map(|(i, y)| (i as f64 - center) * (y - mean))
            .sum::<f64>()
            / xx;
        let mut seasons = vec![0.0; period];
        if period == 0 {
            return Self {
                level: mean - trend * (center + 1.0),
                trend,
                seasons,
            };
        }
        // Eliminate phase intercepts analytically before estimating the slope.
        // This is the seasonal-dummy least-squares initialization, not an
        // iterative detrending heuristic, and retains exact seasonal trends.
        let mut counts = vec![0.0; period];
        let mut times = vec![0.0; period];
        for (i, y) in values.iter().enumerate() {
            let j = i % period;
            counts[j] += 1.0;
            times[j] += i as f64;
            seasons[j] += y;
        }
        for i in 0..period {
            times[i] /= counts[i];
            seasons[i] /= counts[i];
        }
        let mut cross = 0.0;
        let mut squares = 0.0;
        for (i, y) in values.iter().enumerate() {
            let j = i % period;
            let delta = i as f64 - times[j];
            cross += delta * (y - seasons[j]);
            squares += delta * delta;
        }
        trend = cross / squares;
        for i in 0..period {
            seasons[i] -= trend * times[i];
        }
        let level = seasons.iter().sum::<f64>() / period as f64;
        for s in &mut seasons {
            *s -= level;
        }
        Self {
            level: level - trend,
            trend,
            seasons,
        }
    }
}

fn run(values: &[f64], initial: &EtsInitial, gains: [f64; 3]) -> (f64, f64, Vec<f64>, Vec<f64>) {
    let (mut level, mut trend) = (initial.level, initial.trend);
    let mut seasons = initial.seasons.clone();
    let mut errors = Vec::with_capacity(values.len());
    for (i, y) in values.iter().enumerate() {
        let season = if seasons.is_empty() {
            0.0
        } else {
            seasons[i % seasons.len()]
        };
        let error = y - (level + trend + season);
        level += trend + gains[0] * error;
        trend += gains[1] * error;
        if !seasons.is_empty() {
            let j = i % seasons.len();
            seasons[j] += gains[2] * error;
        }
        errors.push(error);
    }
    (level, trend, seasons, errors)
}

fn cost(values: &[f64], initial: &EtsInitial, gains: [f64; 3]) -> f64 {
    run(values, initial, gains).3.iter().map(|e| e * e).sum()
}

fn scaled_product<const N: usize>(mut factors: [f64; N]) -> f64 {
    if factors.contains(&0.0) {
        return 0.0;
    }
    factors.sort_unstable_by(f64::total_cmp);
    let (mut low, mut high) = (0, N);
    let mut product = 1.0;
    while low < high {
        if product >= 1.0 {
            product *= factors[low];
            low += 1;
        } else {
            high -= 1;
            product *= factors[high];
        }
    }
    product
}

pub(super) fn detect(values: &[f64]) -> usize {
    if values.len() < 4 {
        return 0;
    }
    let scale = values
        .iter()
        .map(|y| y.abs())
        .fold(0.0, f64::max)
        .max(f64::MIN_POSITIVE);
    let values: Vec<_> = values.iter().map(|y| y / scale).collect();
    let initial = EtsInitial::new(&values, 0);
    let residual: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(i, y)| y - initial.level - initial.trend * (i + 1) as f64)
        .collect();
    let total: f64 = residual.iter().map(|e| e * e).sum();
    if total <= f64::EPSILON.powi(2) * values.len() as f64 {
        return 0;
    }
    let mut best = (0.0, 0);
    // Detrended autocorrelation, with at least two complete cycles. Prefer
    // the shortest peak, so multiples of the true period are not selected.
    for lag in 2..=(values.len() / 2).min(8760) {
        let stride = ((residual.len() - lag) / 4096).max(1);
        let pairs = residual[lag..]
            .iter()
            .zip(&residual[..residual.len() - lag])
            .step_by(stride);
        let (mut xy, mut xx, mut yy) = (0.0, 0.0, 0.0);
        for (a, b) in pairs {
            xy += a * b;
            xx += a * a;
            yy += b * b;
        }
        let correlation = xy / (xx * yy).sqrt();
        if correlation > best.0 + 1e-6 {
            best = (correlation, lag);
        }
    }
    // The standard approximate white-noise significance band rejects weak
    // accidental peaks; this is an explicit published-method approximation.
    if best.0 > 1.96 / (values.len() as f64).sqrt() {
        best.1
    } else {
        0
    }
}

impl EtsModel {
    pub(super) fn fit(values: &[f64], period: usize) -> Self {
        let scale = values.iter().map(|y| y.abs()).fold(0.0, f64::max);
        let scale = if scale == 0.0 { 1.0 } else { scale };
        let normalized: Vec<_> = values.iter().map(|y| y / scale).collect();
        let initial = EtsInitial::new(&normalized, period);
        let mut gains = [0.0; 3];
        let mut best = cost(&normalized, &initial, gains);
        // A small deterministic global grid avoids the boundary trap where
        // beta cannot move before alpha. Refine the best seed below.
        for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
            for beta in [0.0, 0.5, 1.0] {
                for gamma in [0.0, 0.5, 1.0] {
                    if period == 0 && gamma != 0.0 {
                        continue;
                    }
                    let candidate = [alpha, alpha * beta, (1.0 - alpha) * gamma];
                    let error = cost(&normalized, &initial, candidate);
                    let noise = 64.0 * f64::EPSILON.powi(2) * values.len() as f64;
                    if error + noise < best {
                        gains = candidate;
                        best = error;
                    }
                }
            }
        }
        // Refine alpha,beta*,gamma*, whose independent unit bounds enforce
        // beta=alpha*beta* and gamma=(1-alpha)*gamma*. This parameterization
        // can follow a beta=alpha boundary without a clipped-coordinate trap.
        let mut parameters = [
            gains[0],
            if gains[0] == 0.0 { 0.0 } else { gains[1] / gains[0] },
            if gains[0] == 1.0 {
                0.0
            } else {
                gains[2] / (1.0 - gains[0])
            },
        ];
        let mut step = 0.25;
        for _ in 0..36 {
            let mut improved = false;
            for axis in 0..if period == 0 { 2 } else { 3 } {
                for sign in [-1.0, 1.0] {
                    let mut candidate = parameters;
                    candidate[axis] = (candidate[axis] + sign * step).clamp(0.0, 1.0);
                    let proposed = [
                        candidate[0],
                        candidate[0] * candidate[1],
                        (1.0 - candidate[0]) * candidate[2],
                    ];
                    let error = cost(&normalized, &initial, proposed);
                    // Gains of an exact model are unidentifiable. Retain the
                    // minimum-gain solution when an apparent improvement is
                    // smaller than squared binary64 observation roundoff.
                    let noise = 64.0 * f64::EPSILON.powi(2) * values.len() as f64;
                    if error + noise < best {
                        parameters = candidate;
                        gains = proposed;
                        best = error;
                        improved = true;
                    }
                }
            }
            if !improved {
                step *= 0.5;
                if step < 1e-8 {
                    break;
                }
            }
        }
        let (level, trend, seasons, errors) = run(&normalized, &initial, gains);
        Self {
            gains,
            level,
            trend,
            seasons,
            errors,
            scale,
            length: values.len(),
        }
    }

    pub(super) fn forecast(&self, horizon: f64) -> f64 {
        let season = if self.seasons.is_empty() {
            0.0
        } else {
            let position = self.length as f64 + horizon - 1.0;
            let left = position.floor().rem_euclid(self.seasons.len() as f64) as usize;
            let right = (left + 1) % self.seasons.len();
            self.seasons[left] * (1.0 - position.fract()) + self.seasons[right] * position.fract()
        };
        (self.level + horizon * self.trend + season) * self.scale
    }

    pub(super) fn margin(&self, horizon: f64, critical: f64) -> f64 {
        // FPP3, forecast variance for additive trend and seasonality.
        let error = self.errors.iter().map(|e| e * e).sum::<f64>() / self.length as f64;
        if error == 0.0 {
            return 0.0;
        }
        let n = (horizon.ceil() - 1.0).max(0.0);
        let [a, b, g] = self.gains;
        let cycles = if self.seasons.is_empty() {
            0.0
        } else {
            (n / self.seasons.len() as f64).floor()
        };
        // Weight each variance root before combining with hypot. The
        // variance or even an unweighted root may exceed binary64 while
        // the margin in the original units is finite.
        let rmse = error.sqrt();
        let term = |gain, x, y, z| scaled_product([rmse, self.scale, critical, gain, x, y, z]);
        let (root_n, root_next) = (n.sqrt(), (n + 1.0).sqrt());
        let root_cycles = cycles.sqrt();
        term(1.0, 1.0, 1.0, 1.0)
            .hypot(term(a, root_n, 1.0, 1.0))
            .hypot(term((a * b).sqrt(), root_n, root_next, 1.0))
            .hypot(term(b, root_n, root_next, ((n + 0.5) / 3.0).sqrt()))
            .hypot(term((g * (2.0 * a + g)).sqrt(), root_cycles, 1.0, 1.0))
            .hypot(term(
                (g * b * self.seasons.len() as f64).sqrt(),
                root_cycles,
                (cycles + 1.0).sqrt(),
                1.0,
            ))
    }
}
