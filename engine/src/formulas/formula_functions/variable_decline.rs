//! Prorated VDB with an optional switch to straight-line.
use super::depreciation::{decline, declining_book};
use super::finance_args::map;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(crate) fn vdb(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let no_switch = if call.len() < 7 || call.is_omitted(6) {
        false
    } else {
        match call.value(6)? {
            Value::Empty => false,
            Value::Literal(Literal::Boolean(value)) => value,
            error @ Value::Error(_) => return Ok(error),
            value => {
                return Ok(call
                    .fail(ErrorKind::Value, "expected_boolean")
                    .argument(7)
                    .received(&value)
                    .into());
            }
        }
    };
    map(
        call,
        [0.0, 0.0, 0.0, 0.0, 0.0, 2.0],
        |[cost, salvage, life, start, end, factor]| {
            if cost < 0.0 || salvage < 0.0 || life <= 0.0 || start < 0.0 || end < start || end > life || factor < 0.0 {
                return Err(ErrorKind::Num);
            }
            if end == start || cost <= salvage {
                return Ok(0.0);
            }
            let rate = (factor / life).min(1.0);
            if no_switch {
                return Ok(declining_total(cost, salvage, rate, end) - declining_total(cost, salvage, rate, start));
            }
            // With switching enabled, a fractional start shifts the full
            // periods after an initial partial period of the same fraction.
            let shift = start.fract();
            let first = decline(cost, salvage, rate).max((cost - salvage) / life);
            let cost = cost - shift * first;
            let (life, start, end) = (life - shift, start - shift, end - shift);
            let switch = switch_at(cost, salvage, rate, life, end);
            let total = |time: f64| {
                if let Some(at) = switch
                    && time > at
                {
                    let book = declining_book(cost, rate, at).max(salvage);
                    return (cost - book) + (book - salvage) * ((time - at) / (life - at));
                }
                declining_total(cost, salvage, rate, time)
            };
            Ok(total(end) - total(start))
        },
    )
}

fn declining_total(cost: f64, salvage: f64, rate: f64, time: f64) -> f64 {
    let full = time.floor();
    let prior = if full == 0.0 {
        0.0
    } else {
        cost * -(full * (-rate).ln_1p()).exp_m1()
    };
    prior.min(cost - salvage) + time.fract() * decline(declining_book(cost, rate, full), salvage, rate)
}

fn switch_at(cost: f64, salvage: f64, rate: f64, life: f64, end: f64) -> Option<f64> {
    if rate == 0.0 {
        return Some(0.0);
    }
    if rate == 1.0 {
        return (life < 1.0).then_some(0.0);
    }
    let last = end.ceil() - 1.0;
    // Until the salvage floor, straight-line wins when this convex
    // expression drops below 1. Find its minimum, then the first winning
    // period on the descending side without iterating over the lifetime.
    let cost_at = |time| {
        let book = declining_book(cost, rate, time);
        rate * (life - time) + if salvage == 0.0 { 0.0 } else { salvage / book }
    };
    if cost_at(0.0) < 1.0 {
        return Some(0.0);
    }
    let mut upper = if salvage == 0.0 {
        last
    } else {
        let decay = -(-rate).ln_1p();
        let minimum = (((rate / decay).ln() + cost.ln() - salvage.ln()) / decay).clamp(0.0, last);
        let (left, right) = (minimum.floor(), minimum.ceil());
        if cost_at(left) <= cost_at(right) { left } else { right }
    };
    if cost_at(upper) >= 1.0 {
        // A final partial period can favor straight-line even when the
        // declining amount is capped by the salvage floor.
        let book = declining_book(cost, rate, last);
        return (life - last < 1.0 && book > salvage).then_some(last);
    }
    let mut lower = 0.0_f64;
    while upper - lower > 1.0 {
        let middle = lower.midpoint(upper).floor();
        if middle <= lower || middle >= upper {
            break;
        }
        if cost_at(middle) < 1.0 {
            upper = middle;
        } else {
            lower = middle;
        }
    }
    Some(upper)
}
