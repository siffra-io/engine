//! R214: irregular first/last coupons, partitioned into quasi-coupons.
//! Microsoft ODDFPRICE and ODF 1.2 §6.12.31–34 describe these cash flows.
use super::bond_coupon::Schedule;
use super::bond_regular::CashFlows;
use super::cash_flows::flow_rate;
use crate::ErrorKind;

pub(super) fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    let (settlement, maturity, issue) = (a[0] as i64, a[1] as i64, a[2] as i64);
    let first_odd = name.starts_with("ODDF");
    let offset = usize::from(first_odd);
    let (rate, quote, redemption) = (a[3 + offset], a[4 + offset], a[5 + offset]);
    let yield_result = name.ends_with("YIELD");
    if rate < 0.0 || redemption <= 0.0 || (yield_result && quote <= 0.0) || (!yield_result && quote < 0.0) {
        return Err(ErrorKind::Num);
    }
    let anchor = if first_odd { a[3] as i64 } else { issue };
    let s = Schedule::new(anchor, a[6 + offset], a[7 + offset])?;
    let f = f64::from(s.frequency);
    let coupon = 100.0 * rate / f;
    if first_odd {
        if !(issue < settlement && settlement < anchor && anchor < maturity) {
            return Err(ErrorKind::Num);
        }
        let count = s.regular_count(maturity)? + 1;
        let flows = CashFlows {
            coupon: coupon.into(),
            first_coupon: (coupon * s.coupon_fractions(issue, anchor)?).into(),
            redemption: redemption.into(),
            count,
            first_time: s.fractions(settlement, anchor)?,
            accrued: (coupon * s.fractions(issue, settlement)?).into(),
        };
        if yield_result {
            flows.yield_rate(quote, 0.1 / f).map(|r| r * f)
        } else {
            Ok(flows.price((quote / f).ln_1p()))
        }
    } else {
        if !(issue < settlement && settlement < maturity) {
            return Err(ErrorKind::Num);
        }
        let interest = coupon * s.actual_fractions(issue, maturity)?;
        let accrued = coupon * s.actual_fractions(issue, settlement)?;
        let term = s.actual_fractions(settlement, maturity)?;
        if yield_result {
            if term == 0.0 {
                return if quote == redemption + interest - accrued {
                    Ok(0.0)
                } else {
                    Err(ErrorKind::Num)
                };
            }
            // This single simple-interest payment is linear in its yield;
            // use the common solver on the positive discount denominator.
            flow_rate(
                &[(1.0, redemption), (1.0, interest), (0.0, -quote), (0.0, -accrued)],
                0.1,
            )
            .map(|r| r * f / term)
        } else {
            Ok((redemption + interest) / (1.0 + quote / f * term) - accrued)
        }
    }
}
