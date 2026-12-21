//! RATE's equation expressed without overflowing the growth factor.
use super::annuity::{annuity, growth};
use super::finance_args::{due, map};
use super::finance_rates::log_ratio;
use super::rate_solver::{LOW, RateSample, solve_rate};
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn rate(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    map(
        call,
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.1],
        |[periods, pmt, present, future, timing, guess]| {
            let due = due(timing)?;
            if periods <= 0.0 {
                return Err(ErrorKind::Num);
            }
            if guess <= -1.0 {
                return Err(ErrorKind::Value);
            }
            let scale = pmt.abs().max(present.abs()).max(future.abs());
            if scale == 0.0 {
                return Ok(0.0);
            }
            if pmt == 0.0 {
                if present == 0.0 || future == 0.0 || present.signum() == future.signum() {
                    return Err(ErrorKind::Num);
                }
                let rate = (log_ratio(future.abs(), present.abs()) / periods).exp_m1();
                return if rate > -1.0 { Ok(rate) } else { Err(ErrorKind::Num) };
            }
            let (pmt, present, future) = (pmt / scale, present / scale, future / scale);
            let equation = |x: f64| {
                let rate = x.exp_m1();
                let timing = if due { x.exp() } else { 1.0 };
                let (a, b, c) = if x >= 0.0 {
                    (
                        present,
                        -pmt * timing * annuity(rate, -periods),
                        future * growth(rate, -periods),
                    )
                } else {
                    (
                        present * growth(rate, periods),
                        pmt * timing * annuity(rate, periods),
                        future,
                    )
                };
                (a + b + c, a.abs() + b.abs() + c.abs())
            };
            solve_rate(guess, |x| {
                let (value, magnitude) = equation(x);
                let h = 1e-6 / periods.sqrt().max(1.0);
                let left = (x - h).max(LOW);
                let derivative = (equation(x + h).0 - equation(left).0) / (x + h - left);
                RateSample {
                    value,
                    derivative,
                    magnitude,
                }
            })
            .ok_or(ErrorKind::Num)
        },
    )
}
