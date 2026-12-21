//! R214: nonnegative cash, retaining derived amounts beyond Number's range.
#[derive(Clone, Copy)]
pub(super) enum CashAmount {
    Finite(f64),
    Log(f64),
}

impl From<f64> for CashAmount {
    fn from(value: f64) -> Self {
        Self::Finite(value)
    }
}

impl CashAmount {
    pub(super) fn coupon(rate: f64, frequency: f64) -> Self {
        let product = 100.0 * rate;
        if product.is_finite() {
            Self::Finite(product / frequency)
        } else {
            Self::Log(100.0_f64.ln() + rate.ln() - frequency.ln())
        }
    }

    pub(super) fn times(self, factor: f64) -> Self {
        if factor == 0.0 {
            return Self::Finite(0.0);
        }
        if let Some(value) = self.finite()
            && (value * factor).is_finite()
        {
            return Self::Finite(value * factor);
        }
        Self::Log(self.log() + factor.ln())
    }

    pub(super) fn finite(self) -> Option<f64> {
        match self {
            Self::Finite(value) if value.is_finite() => Some(value),
            _ => None,
        }
    }

    pub(super) fn over(self, divisor: f64) -> Self {
        match self {
            Self::Finite(value) => Self::Finite(value / divisor),
            Self::Log(log) => Self::Log(log - divisor.ln()),
        }
    }

    pub(super) fn log(self) -> f64 {
        match self {
            Self::Finite(value) => value.ln(),
            Self::Log(log) => log,
        }
    }
}

pub(super) fn log_sum(a: f64, b: f64) -> f64 {
    let high = a.max(b);
    if high == f64::NEG_INFINITY {
        return high;
    }
    high + (a.min(b) - high).exp().ln_1p()
}

/// Subtract positive amounts before materializing either one. This preserves
/// a representable clean price when undiscounted coupon cash cannot fit.
pub(super) fn log_difference(positive: f64, negative: f64) -> f64 {
    if positive.is_nan() || negative.is_nan() || positive == f64::INFINITY || negative == f64::INFINITY {
        return f64::NAN;
    }
    if positive == negative {
        return 0.0;
    }
    let (high, low, sign) = if positive > negative {
        (positive, negative, 1.0)
    } else {
        (negative, positive, -1.0)
    };
    sign * (high + (-(low - high).exp_m1()).ln()).exp()
}
