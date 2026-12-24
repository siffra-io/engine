//! R214: discounted coupons, Macaulay duration and the shared rate solver.
//! Equations: <https://learn.microsoft.com/en-us/dax/price-function-dax>
use super::bond_amount::{CashAmount, log_difference, log_sum};
use super::bond_coupon::Schedule;
use super::cash_flows::{flow_rate, log_flow_rate};
use crate::ErrorKind;

pub(super) struct CashFlows {
    pub(super) coupon: CashAmount,
    pub(super) first_coupon: CashAmount,
    pub(super) redemption: CashAmount,
    pub(super) count: i64,
    pub(super) first_time: f64,
    pub(super) accrued: CashAmount,
}

impl CashFlows {
    pub(super) fn yield_rate(&self, price: f64, guess: f64) -> Result<f64, ErrorKind> {
        // R179 already owns scaled cash-flow sampling, including its log
        // fallback when the ratio of finite cash amounts overflows.
        if let Some([coupon, first, redemption, accrued]) = self.finite() {
            let mut flows = Vec::with_capacity(self.count as usize + 3);
            flows.push((0.0, -price));
            flows.push((0.0, -accrued));
            for i in 0..self.count {
                flows.push((self.first_time + i as f64, if i == 0 { first } else { coupon }));
            }
            flows.push((self.first_time + (self.count - 1) as f64, redemption));
            return flow_rate(&flows, guess);
        }
        let mut flows = Vec::with_capacity(self.count as usize + 3);
        flows.push((0.0, price.ln(), -1.0));
        flows.push((0.0, self.accrued.log(), -1.0));
        for i in 0..self.count {
            let cash = if i == 0 { self.first_coupon } else { self.coupon };
            flows.push((self.first_time + i as f64, cash.log(), 1.0));
        }
        flows.push((self.first_time + (self.count - 1) as f64, self.redemption.log(), 1.0));
        log_flow_rate(&flows, guess)
    }

    pub(super) fn price(&self, log_rate: f64) -> f64 {
        if let Some([coupon, first, redemption, accrued]) = self.finite() {
            let mut pv = -accrued;
            for i in 0..self.count {
                let cash = if i == 0 { first } else { coupon };
                let cash = cash + if i == self.count - 1 { redemption } else { 0.0 };
                pv += cash * (-(self.first_time + i as f64) * log_rate).exp();
            }
            if pv.is_finite() {
                return pv;
            }
        }
        let mut positive = f64::NEG_INFINITY;
        for i in 0..self.count {
            let cash = if i == 0 { self.first_coupon } else { self.coupon };
            let discount = -(self.first_time + i as f64) * log_rate;
            positive = log_sum(positive, cash.log() + discount);
            if i == self.count - 1 {
                positive = log_sum(positive, self.redemption.log() + discount);
            }
        }
        log_difference(positive, self.accrued.log())
    }

    fn duration(&self, log_rate: f64) -> f64 {
        // A single redemption has its own maturity as weighted duration,
        // even when its discounted value is too small to represent.
        if self.coupon.log() == f64::NEG_INFINITY {
            return self.first_time + (self.count - 1) as f64;
        }
        if let Some([coupon, _, redemption, _]) = self.finite() {
            let (mut pv, mut weighted) = (0.0, 0.0);
            for i in 0..self.count {
                let cash = coupon + if i == self.count - 1 { redemption } else { 0.0 };
                let value = cash * (-(i as f64) * log_rate).exp();
                pv += value;
                weighted += (self.first_time + i as f64) * value;
            }
            let result = weighted / pv;
            if result.is_finite() {
                return result;
            }
        }
        // The common first-period discount factor cancels in the ratio.
        let (mut pv, mut weighted) = (0.0, 0.0);
        let last = (self.count - 1) as f64;
        let largest = self.coupon.log().max(self.redemption.log() - last * log_rate);
        for i in 0..self.count {
            let mut value = (self.coupon.log() - i as f64 * log_rate - largest).exp();
            if i == self.count - 1 {
                value += (self.redemption.log() - last * log_rate - largest).exp();
            }
            pv += value;
            weighted += (self.first_time + i as f64) * value;
        }
        weighted / pv
    }

    fn finite(&self) -> Option<[f64; 4]> {
        Some([
            self.coupon.finite()?,
            self.first_coupon.finite()?,
            self.redemption.finite()?,
            self.accrued.finite()?,
        ])
    }
}

pub(super) fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    let duration = name.ends_with("DURATION");
    let s = Schedule::new(
        a[1] as i64,
        a[if duration { 4 } else { 5 }],
        a[if duration { 5 } else { 6 }],
    )?;
    let c = s.coupon(a[0] as i64)?;
    let f = f64::from(s.frequency);
    let redemption = if duration { 100.0 } else { a[4] };
    let (rate, quote) = (a[2], a[3]);
    if rate < 0.0 || redemption <= 0.0 || (name == "YIELD" && quote <= 0.0) || (name != "YIELD" && quote < 0.0) {
        return Err(ErrorKind::Num);
    }
    let coupon = CashAmount::coupon(rate, f);
    let flows = CashFlows {
        coupon,
        first_coupon: coupon,
        redemption: redemption.into(),
        count: c.count,
        first_time: 1.0 - c.accrued / c.days,
        accrued: coupon.times(c.accrued).over(c.days),
    };
    if duration {
        let d = flows.duration((quote / f).ln_1p()) / f;
        return Ok(if name == "MDURATION" { d / (1.0 + quote / f) } else { d });
    }
    if c.count == 1 {
        let remaining = (c.days - c.accrued) / c.days;
        return Ok(if name == "YIELD" {
            let days = if s.basis == 0 || s.basis == 4 {
                c.days
            } else {
                (c.next - c.previous) as f64
            };
            let dsr = crate::day_count::day_count(a[0] as i64, a[1] as i64, s.basis) as f64;
            if dsr == 0.0 {
                return if quote == redemption {
                    Ok(0.0)
                } else {
                    Err(ErrorKind::Num)
                };
            }
            let factor = f * days / dsr;
            let accrued = coupon.times(c.accrued).over(days);
            let result = coupon.finite().zip(accrued.finite()).and_then(|(coupon, accrued)| {
                let incoming = redemption + coupon;
                let outgoing = quote + accrued;
                (incoming.is_finite() && outgoing.is_finite()).then_some((incoming / outgoing - 1.0) * factor)
            });
            if let Some(result) = result.filter(|value| value.is_finite()) {
                result
            } else {
                let incoming = log_sum(redemption.ln(), coupon.log());
                let outgoing = log_sum(quote.ln(), accrued.log());
                (incoming - outgoing).exp_m1() * factor
            }
        } else {
            let denominator = 1.0 + quote / f * remaining;
            let result = flows
                .finite()
                .map(|[coupon, _, _, accrued]| (redemption + coupon) / denominator - accrued);
            if let Some(result) = result.filter(|value| value.is_finite()) {
                result
            } else {
                let positive = log_sum(redemption.ln(), coupon.log()) - denominator.abs().ln();
                if denominator < 0.0 {
                    -log_sum(positive, flows.accrued.log()).exp()
                } else {
                    log_difference(positive, flows.accrued.log())
                }
            }
        });
    }
    if name == "YIELD" {
        flows.yield_rate(quote, 0.1 / f).map(|rate| rate * f)
    } else {
        Ok(flows.price((quote / f).ln_1p()))
    }
}
