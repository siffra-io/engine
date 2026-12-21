//! R214: French prorated linear and coefficient-based declining depreciation.
//! Primary definitions: Microsoft AMORLINC/AMORDEGRC documentation and ODF 1.2.
use super::bond_args::basis;
use crate::ErrorKind;
use crate::day_count::year_fraction;

pub(super) fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    let (cost, purchase, first, salvage, period, rate) = (a[0], a[1] as i64, a[2] as i64, a[3], a[4].trunc(), a[5]);
    let basis = basis(a[6])?;
    if cost < 0.0 || purchase > first || salvage < 0.0 || salvage > cost || a[4] < 0.0 || rate <= 0.0 || basis == 2 {
        return Err(ErrorKind::Num);
    }
    let fraction = year_fraction(purchase, first, basis);
    if name == "AMORLINC" {
        let annual = cost * rate;
        let initial = if fraction == 0.0 {
            0.0
        } else {
            (annual * fraction).min(cost - salvage)
        };
        return Ok(if period == 0.0 {
            initial
        } else {
            let prior = if period == 1.0 { 0.0 } else { (period - 1.0) * annual };
            annual.min((cost - salvage - initial - prior).max(0.0))
        });
    }
    let life = 1.0 / rate;
    let coefficient = if (3.0..=4.0).contains(&life) {
        1.5
    } else if (5.0..=6.0).contains(&life) {
        2.0
    } else if life > 6.0 {
        2.5
    } else {
        return Err(ErrorKind::Num);
    };
    let declining = rate * coefficient;
    // Coincident purchase/first-period dates mean a full first period in
    // the legacy declining function. Only that initial payment is capped.
    let initial_fraction = if fraction == 0.0 { 1.0 } else { fraction };
    let mut dep = (cost * declining * initial_fraction).round().min(cost - salvage);
    if period == 0.0 {
        return Ok(dep);
    }
    let mut book = cost - dep;
    if cost == salvage {
        return Ok(0.0);
    }
    // At most the useful life matters; distant periods return zero without
    // looping to an arbitrary user-supplied period.
    if period > life.ceil() + 1.0 {
        return Ok(0.0);
    }
    // Rounded depreciation is a recurrence rather than a geometric closed
    // form. Bound its work independently of the Number control: a period can
    // exceed both usize and the point where a floating increment changes it.
    for index in 1..=4096 {
        let i = f64::from(index);
        let periods_left = life.ceil() - i;
        dep = if periods_left <= 1.0 {
            book
        } else if periods_left <= 2.0 {
            (book * 0.5).round()
        } else {
            (book * declining).round()
        };
        let before = book;
        book -= dep;
        if book == before {
            return Ok(dep);
        }
        if dep == 0.0 || book < salvage {
            return Ok(if i == period { dep } else { 0.0 });
        }
        if i == period {
            return Ok(dep);
        }
    }
    Err(ErrorKind::Num)
}
