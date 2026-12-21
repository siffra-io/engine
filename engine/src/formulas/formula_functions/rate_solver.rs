//! Solve in log(1 + rate) so candidates stay in the real rate domain.

pub(super) struct RateSample {
    pub(super) value: f64,
    pub(super) derivative: f64,
    pub(super) magnitude: f64,
}

impl RateSample {
    fn near_zero(&self) -> bool {
        self.value.is_finite()
            && self.magnitude.is_finite()
            && self.magnitude > 0.0
            && self.value.abs() <= self.magnitude * (8.0 * f64::EPSILON)
    }
}

// These are the logarithms of the smallest positive 1 + rate for a
// representable rate above -1, and of the largest finite Number.
pub(super) const LOW: f64 = -36.7368005696771;
const HIGH: f64 = 709.782712893384;

pub(super) fn solve_rate(guess: f64, sample: impl Fn(f64) -> RateSample) -> Option<f64> {
    let start = guess.ln_1p().clamp(LOW, HIGH);
    let mut x = start;
    for _ in 0..64 {
        let at = sample(x);
        if at.value == 0.0 && at.near_zero() {
            return rate(x, &sample);
        }
        let step = at.value / at.derivative;
        if step.abs() <= 4e-14 * (1.0 + x.abs()) && at.near_zero() {
            return rate(x, &sample);
        }
        let next = x - step;
        if !(LOW..=HIGH).contains(&next) || next == x {
            break;
        }
        x = next;
    }

    // Search out from the guess on each side. Keep the first bracket on
    // each side and prefer the root nearest the starting logarithmic rate.
    let mut candidates = [None; 2];
    for (direction, result) in [-1.0, 1.0].into_iter().zip(&mut candidates) {
        let bound = if direction < 0.0 { LOW } else { HIGH };
        let mut previous = start;
        let mut before = sample(start);
        let mut radius = 1e-4;
        loop {
            let next = (start + direction * radius).clamp(LOW, HIGH);
            if next == previous {
                break;
            }
            let at = sample(next);
            let value = at.value;
            if value == 0.0 && at.near_zero() {
                *result = Some(next);
                break;
            }
            if opposite(before.value, value) {
                *result = bisect(previous, before.value, next, &sample);
            } else if opposite(before.derivative, at.derivative) {
                *result = bracket_at_turn(previous, &before, next, &sample);
            }
            if result.is_some() {
                break;
            }
            if next == bound {
                break;
            }
            previous = next;
            before = at;
            radius *= 2.0;
        }
    }
    candidates
        .into_iter()
        .flatten()
        .min_by(|a, b| (a - start).abs().total_cmp(&(b - start).abs()))
        .and_then(|x| rate(x, &sample))
}

fn opposite(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && a.is_sign_positive() != b.is_sign_positive()
}

fn bracket_at_turn(start: f64, before: &RateSample, end: f64, sample: &impl Fn(f64) -> RateSample) -> Option<f64> {
    // An interval can contain two roots even when its endpoints agree.
    // Split at a turning point if the endpoint slopes have opposite signs.
    let (mut a, mut b) = (start, end);
    for _ in 0..64 {
        let mid = a.midpoint(b);
        let at = sample(mid);
        if !at.derivative.is_finite() {
            return None;
        }
        if mid == a || mid == b || at.derivative == 0.0 {
            if at.near_zero() {
                return Some(mid);
            }
            if opposite(before.value, at.value) {
                return bisect(start, before.value, mid, sample);
            }
            return None;
        }
        if opposite(before.derivative, at.derivative) {
            b = mid;
        } else {
            a = mid;
        }
    }
    None
}

fn bisect(mut a: f64, mut fa: f64, mut b: f64, sample: &impl Fn(f64) -> RateSample) -> Option<f64> {
    for _ in 0..112 {
        let mid = a.midpoint(b);
        let at = sample(mid);
        if (at.value == 0.0 || mid == a || mid == b) && at.near_zero() {
            return Some(mid);
        }
        if !at.value.is_finite() {
            return None;
        }
        if mid == a || mid == b {
            // At adjacent floats, account for the precision of the log rate.
            let rounding = (b - a).abs() * at.derivative.abs();
            return (rounding.is_finite() && at.value.abs() <= rounding).then_some(mid);
        }
        if at.value.is_sign_positive() == fa.is_sign_positive() {
            a = mid;
            fa = at.value;
        } else {
            b = mid;
        }
    }
    let x = a.midpoint(b);
    sample(x).near_zero().then_some(x)
}

fn rate(x: f64, sample: &impl Fn(f64) -> RateSample) -> Option<f64> {
    if x.abs() < 1e-10 {
        let zero = sample(0.0);
        if zero.value == 0.0 && zero.near_zero() {
            return Some(0.0);
        }
    }
    let rate = x.exp_m1();
    (rate.is_finite() && rate > -1.0).then_some(rate)
}
