//! R214: coupon dates are always shifted from the original anchor, never a
//! clipped February intermediate. Microsoft COUP* documentation; ODF 1.2 §6.12.
use super::bond_args::{basis, frequency};
use crate::ErrorKind;
use crate::calendar::{civil, days_in_month, rolled_day, shift_months};
use crate::day_count::day_count;

pub(super) struct Schedule {
    anchor: i64,
    step: i64,
    eom: bool,
    pub(super) frequency: u8,
    pub(super) basis: u8,
}

pub(super) struct Coupon {
    pub(super) previous: i64,
    pub(super) next: i64,
    pub(super) count: i64,
    pub(super) days: f64,
    pub(super) accrued: f64,
    pub(super) remaining: f64,
}

impl Schedule {
    pub(super) fn new(anchor: i64, f: f64, b: f64) -> Result<Self, ErrorKind> {
        let frequency = frequency(f)?;
        let (y, m, d) = civil(anchor);
        Ok(Self {
            anchor,
            step: 12 / i64::from(frequency),
            eom: d == days_in_month(y, m),
            frequency,
            basis: basis(b)?,
        })
    }

    pub(super) fn at(&self, index: i64) -> Result<i64, ErrorKind> {
        let months = index * self.step;
        if let Some(date) = shift_months(self.anchor, months, self.eom) {
            return Ok(date);
        }
        // An internal quasi-period may cross into adjacent year 0/10000
        // even when every supplied Date is valid. Native Date outputs still
        // validate years 1–9999 through date_args::result.
        let (y, m, d) = civil(self.anchor);
        let first = rolled_day(y, i64::from(m) + months, 1).ok_or(ErrorKind::Num)?;
        let (y, m, _) = civil(first);
        let last = days_in_month(y, m);
        rolled_day(y, i64::from(m), i64::from(if self.eom { last } else { d.min(last) })).ok_or(ErrorKind::Num)
    }

    fn index(&self, date: i64) -> i64 {
        let (ay, am, _) = civil(self.anchor);
        let (y, m, _) = civil(date);
        ((y - ay) * 12 + i64::from(m) - i64::from(am)).div_euclid(self.step)
    }

    pub(super) fn period(&self, date: i64) -> Result<(i64, i64, i64), ErrorKind> {
        let mut i = self.index(date);
        if self.at(i)? > date {
            i -= 1;
        }
        Ok((i, self.at(i)?, self.at(i + 1)?))
    }

    pub(super) fn length(&self, previous: i64, next: i64) -> f64 {
        match self.basis {
            1 => (next - previous) as f64,
            3 => 365.0 / f64::from(self.frequency),
            _ => 360.0 / f64::from(self.frequency),
        }
    }

    pub(super) fn coupon(&self, settlement: i64) -> Result<Coupon, ErrorKind> {
        if settlement >= self.anchor {
            return Err(ErrorKind::Num);
        }
        let (index, previous, next) = self.period(settlement)?;
        let days = self.length(previous, next);
        let accrued = day_count(previous, settlement, self.basis) as f64;
        let remaining = if self.basis == 0 {
            days - accrued
        } else {
            day_count(settlement, next, self.basis) as f64
        };
        Ok(Coupon {
            previous,
            next,
            count: -index,
            days,
            accrued,
            remaining,
        })
    }

    /// Partition a stub into quasi-coupons before applying its day convention.
    /// Full periods count one coupon; partial ones use the normal period length.
    pub(super) fn fractions(&self, start: i64, end: i64) -> Result<f64, ErrorKind> {
        self.stub_fractions(start, end, false, false)
    }

    pub(super) fn coupon_fractions(&self, start: i64, end: i64) -> Result<f64, ErrorKind> {
        self.stub_fractions(start, end, false, true)
    }

    pub(super) fn actual_fractions(&self, start: i64, end: i64) -> Result<f64, ErrorKind> {
        self.stub_fractions(start, end, true, true)
    }

    fn stub_fractions(&self, start: i64, end: i64, actual: bool, full_coupons: bool) -> Result<f64, ErrorKind> {
        if end < start {
            return self.stub_fractions(end, start, actual, full_coupons).map(|n| -n);
        }
        if start == end {
            return Ok(0.0);
        }
        let (mut index, mut previous, mut next) = self.period(start)?;
        let mut position = start;
        let mut total = 0.0;
        while position < end {
            let stop = end.min(next);
            let length = if actual && self.basis != 0 && self.basis != 4 {
                (next - previous) as f64
            } else {
                self.length(previous, next)
            };
            total += if full_coupons && position == previous && stop == next {
                1.0
            } else {
                day_count(position, stop, self.basis) as f64 / length
            };
            position = stop;
            if position < end {
                index += 1;
                previous = next;
                next = self.at(index + 1)?;
            }
        }
        Ok(total)
    }

    pub(super) fn regular_count(&self, end: i64) -> Result<i64, ErrorKind> {
        let i = self.index(end);
        if self.at(i)? == end { Ok(i) } else { Err(ErrorKind::Num) }
    }
}

pub(super) fn calculate(name: &str, a: [f64; 9]) -> Result<f64, ErrorKind> {
    let c = Schedule::new(a[1] as i64, a[2], a[3])?.coupon(a[0] as i64)?;
    Ok(match name {
        "COUPDAYBS" => c.accrued,
        "COUPDAYS" => c.days,
        "COUPDAYSNC" => c.remaining,
        "COUPNCD" => c.next as f64,
        "COUPPCD" => c.previous as f64,
        "COUPNUM" => c.count as f64,
        _ => unreachable!(),
    })
}
