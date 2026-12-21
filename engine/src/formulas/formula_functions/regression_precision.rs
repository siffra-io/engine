//! Private compensated arithmetic for small regression residuals. Original
//! two-sum/FMA product implementation from the error-free identities in
//! Hida/Li/Bailey, <https://www.davidhbailey.com/dhbpapers/qd.pdf> §2.
//! Public values stay binary64; no numerical dependency or new value kind.
#[derive(Clone, Copy, Default)]
pub(super) struct RegressionWide {
    pub hi: f64,
    pub lo: f64,
}

impl From<f64> for RegressionWide {
    fn from(hi: f64) -> Self {
        Self { hi, lo: 0.0 }
    }
}
impl RegressionWide {
    pub(super) fn add(self, rhs: Self) -> Self {
        let sum = two_sum(self.hi, rhs.hi);
        let low = two_sum(self.lo, rhs.lo);
        let middle = two_sum(sum.hi, sum.lo + low.hi);
        two_sum(middle.hi, middle.lo + low.lo)
    }
    pub(super) fn sub(self, rhs: Self) -> Self {
        self.add(Self {
            hi: -rhs.hi,
            lo: -rhs.lo,
        })
    }
    pub(super) fn mul(self, rhs: Self) -> Self {
        let hi = self.hi * rhs.hi;
        let lo = self.hi.mul_add(rhs.hi, -hi) + self.hi * rhs.lo + self.lo * rhs.hi;
        two_sum(hi, lo + self.lo * rhs.lo)
    }
    pub(super) fn div(self, rhs: Self) -> Self {
        let first = Self::from(self.hi / rhs.hi);
        let remainder = self.sub(rhs.mul(first));
        let second = Self::from(remainder.hi / rhs.hi);
        let remainder = remainder.sub(rhs.mul(second));
        first
            .add(second)
            .add(Self::from((remainder.hi + remainder.lo) / rhs.hi))
    }
}

fn two_sum(a: f64, b: f64) -> RegressionWide {
    let hi = a + b;
    let right = hi - a;
    RegressionWide {
        hi,
        lo: (a - (hi - right)) + (b - right),
    }
}

pub(super) fn sum(values: impl IntoIterator<Item = RegressionWide>) -> RegressionWide {
    values.into_iter().fold(RegressionWide::default(), RegressionWide::add)
}

pub(super) struct RegressionCoordinates {
    origin: f64,
    pub scale: f64,
    factor: f64,
    normal_scale: f64,
    mean: RegressionWide,
    pub deviations: Vec<RegressionWide>,
}

impl RegressionCoordinates {
    pub(super) fn new(values: &[f64], constant: bool) -> Self {
        // Exact power-of-two scaling brings subnormal source data into the
        // normal range before FMA products/division error terms are formed.
        let largest = values.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let exponent = (((largest.to_bits() >> 52) & 0x7ff) as i32 - 1023).clamp(-1022, 1023);
        let factor = if largest == 0.0 { 1.0 } else { 2.0_f64.powi(-exponent) };
        let values: Vec<_> = values.iter().map(|v| *v * factor).collect();
        // Recentring on the first observation can make a finite data span
        // too large once the scale is expressed in the original units.
        // Centring the normalized column still works with zero as its origin.
        let max_span = f64::MAX * factor;
        let origin = if constant && values.iter().all(|v| (v - values[0]).abs() <= max_span) {
            values[0]
        } else {
            0.0
        };
        let normal_scale = values.iter().map(|v| (v - origin).abs()).fold(0.0, f64::max);
        let normal_scale = if normal_scale == 0.0 { 1.0 } else { normal_scale };
        let scale = normal_scale / factor;
        let normalized: Vec<_> = values
            .iter()
            .map(|&value| {
                RegressionWide::from(value)
                    .sub(RegressionWide::from(origin))
                    .div(RegressionWide::from(normal_scale))
            })
            .collect();
        let mean = if constant {
            sum(normalized.iter().copied()).div(RegressionWide::from(values.len() as f64))
        } else {
            RegressionWide::default()
        };
        Self {
            origin,
            scale,
            factor,
            normal_scale,
            mean,
            deviations: normalized.into_iter().map(|v| v.sub(mean)).collect(),
        }
    }

    pub(super) fn offset(&self, query: f64) -> RegressionWide {
        RegressionWide::from(query * self.factor)
            .sub(RegressionWide::from(self.origin))
            .div(RegressionWide::from(self.normal_scale))
            .sub(self.mean)
    }

    pub(super) fn value(&self, offset: RegressionWide) -> f64 {
        let correction = self.mean.add(offset).mul(RegressionWide::from(self.normal_scale));
        RegressionWide::from(self.origin)
            .add(correction)
            .div(RegressionWide::from(self.factor))
            .hi
    }
}
