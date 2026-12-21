//! R214: simple discount, interest-at-maturity and Treasury-bill equations.
//! Sources: Microsoft Learn DAX DISC/INTRATE/RECEIVED/PRICEMAT/TBILL* docs.
use super::bond_args::basis;
use crate::ErrorKind;
use crate::calendar::{civil, leap, shift_months};
use crate::day_count::{day_count, year_fraction};

pub(super) fn annual_days(start: i64, basis: u8) -> f64 {
    match basis {
        1 => {
            if leap(civil(start).0) {
                366.0
            } else {
                365.0
            }
        }
        3 => 365.0,
        _ => 360.0,
    }
}

pub(super) fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    let (s, m) = (a[0] as i64, a[1] as i64);
    if s >= m {
        return Err(ErrorKind::Num);
    }
    if name.starts_with("TBILL") {
        return bill(name, s, m, a[2]);
    }
    let maturity_interest = name == "PRICEMAT" || name == "YIELDMAT";
    let b = basis(a[if maturity_interest { 5 } else { 4 }])?;
    let term = year_fraction(s, m, b);
    let (v, r) = (a[2], a[3]);
    match name {
        "DISC" | "YIELDDISC" | "INTRATE" => {
            if v <= 0.0 || r <= 0.0 {
                return Err(ErrorKind::Num);
            }
            if term == 0.0 {
                return Err(ErrorKind::Num);
            }
            Ok((r - v) / if name == "DISC" { r } else { v } / term)
        }
        "PRICEDISC" => {
            if v <= 0.0 || r <= 0.0 {
                return Err(ErrorKind::Num);
            }
            Ok(r * (1.0 - v * term))
        }
        "RECEIVED" => {
            if v <= 0.0 || r <= 0.0 || r * term >= 1.0 {
                return Err(ErrorKind::Num);
            }
            Ok(v / (1.0 - r * term))
        }
        "PRICEMAT" | "YIELDMAT" => {
            let issue = a[2] as i64;
            let (rate, quote) = (a[3], a[4]);
            if issue > s || rate < 0.0 || (name == "YIELDMAT" && quote <= 0.0) || (name == "PRICEMAT" && quote < 0.0) {
                return Err(ErrorKind::Num);
            }
            let year = if b == 1 && issue != s {
                day_count(issue, s, b) as f64 / year_fraction(issue, s, b)
            } else {
                annual_days(issue, b)
            };
            let accrued = day_count(issue, s, b) as f64 / year * rate;
            let total = day_count(issue, m, b) as f64 / year * rate;
            let term = (day_count(issue, m, b) - day_count(issue, s, b)) as f64 / year;
            if name == "YIELDMAT" && term == 0.0 {
                // With DIM=A, PRICEMAT is identically 100 at every finite
                // yield. Select zero for that indeterminate root only.
                return if quote == 100.0 { Ok(0.0) } else { Err(ErrorKind::Num) };
            }
            Ok(if name == "PRICEMAT" {
                100.0 * ((1.0 + total) / (1.0 + term * quote) - accrued)
            } else {
                ((1.0 + total) / (quote / 100.0 + accrued) - 1.0) / term
            })
        }
        _ => unreachable!(),
    }
}

fn bill(name: &str, settlement: i64, maturity: i64, quote: f64) -> Result<f64, ErrorKind> {
    let days = (maturity - settlement) as f64;
    if maturity > shift_months(settlement, 12, false).ok_or(ErrorKind::Num)? || quote <= 0.0 {
        return Err(ErrorKind::Num);
    }
    match name {
        "TBILLPRICE" => {
            let price = 100.0 * (1.0 - quote * days / 360.0);
            if price < 0.0 { Err(ErrorKind::Num) } else { Ok(price) }
        }
        "TBILLYIELD" => Ok((100.0 - quote) / quote * 360.0 / days),
        "TBILLEQ" => {
            let denominator = 360.0 - quote * days;
            if denominator <= 0.0 {
                return Err(ErrorKind::Num);
            }
            if days <= 182.0 {
                return Ok(365.0 * quote / denominator);
            }
            // 31 CFR 356 Appendix B: price*(1+y/2)*(1+y*(t-.5))=100.
            // Rationalizing the quadratic avoids subtracting close roots.
            let year = if days == 366.0 { 366.0 } else { 365.0 };
            let t = days / year;
            let gain = quote * days / denominator;
            Ok(2.0 * gain / (t + (t * t + (2.0 * t - 1.0) * gain).sqrt()))
        }
        _ => unreachable!(),
    }
}
