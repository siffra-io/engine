//! R214: split periodic accrual at its anchored quasi-coupon boundaries.
//! Microsoft ACCRINT documents sum(A_i / NL_i); ACCRINTM uses par*rate*A/D.
use super::bond_args::basis;
use super::bond_coupon::Schedule;
use crate::ErrorKind;
use crate::day_count::year_fraction;

pub(super) fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    let issue = a[0] as i64;
    if name == "ACCRINTM" {
        let maturity = a[1] as i64;
        let (rate, par, basis) = (a[2], a[3], basis(a[4])?);
        if issue >= maturity || rate <= 0.0 || par <= 0.0 {
            return Err(ErrorKind::Num);
        }
        return Ok(par * rate * year_fraction(issue, maturity, basis));
    }
    let (first, settlement) = (a[1] as i64, a[2] as i64);
    let (rate, par) = (a[3], a[4]);
    if issue >= settlement || rate <= 0.0 || par <= 0.0 {
        return Err(ErrorKind::Num);
    }
    let s = Schedule::new(first, a[5], a[6])?;
    let start = if a[7] == 0.0 && settlement > first {
        first
    } else {
        issue
    };
    let periods = if settlement > first {
        s.coupon_fractions(start, settlement)?
    } else {
        s.fractions(start, settlement)?
    };
    Ok(par * rate / f64::from(s.frequency) * periods)
}
