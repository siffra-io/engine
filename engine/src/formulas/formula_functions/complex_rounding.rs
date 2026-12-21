//! R215: resolve subnormal half-unit boundaries from exact input products.
//! Each f64 is a signed integer significand times a power of two. The four
//! terms in N-(2k+1)*2^-1075*D fit in two fixed 84-word unsigned accumulators;
//! no arbitrary precision dependency or heap allocation is needed.
use std::cmp::Ordering;

pub(super) fn subnormal(estimate: f64, numerator: [f64; 4], denominator: [f64; 4], negative: bool) -> f64 {
    let mut count = (estimate.abs() / f64::from_bits(1)) as u64;
    let upper = compare(numerator, denominator, negative, 2 * count + 1);
    if upper == Ordering::Greater || (upper == Ordering::Equal && count & 1 != 0) {
        count += 1;
    } else if count > 0 {
        let lower = compare(numerator, denominator, negative, 2 * count - 1);
        if lower == Ordering::Less || (lower == Ordering::Equal && count & 1 != 0) {
            count -= 1;
        }
    }
    f64::from_bits(count).copysign(if negative { -1.0 } else { 1.0 })
}

fn compare(numerator: [f64; 4], denominator: [f64; 4], negative: bool, odd: u64) -> Ordering {
    let mut positive = [0_u64; 84];
    let mut minus = [0_u64; 84];
    for (terms, coefficient, adjustment, inverted) in [(numerator, 1, 0, negative), (denominator, odd, -1075, true)] {
        for pair in terms.as_chunks::<2>().0 {
            let sign = pair[0].is_sign_negative() ^ pair[1].is_sign_negative() ^ inverted;
            add_product(
                if sign { &mut minus } else { &mut positive },
                pair[0],
                pair[1],
                coefficient,
                adjustment,
            );
        }
    }
    positive.iter().rev().cmp(minus.iter().rev())
}

fn integer_parts(value: f64) -> (u64, i32) {
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & 0x000f_ffff_ffff_ffff;
    if exponent == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1_u64 << 52), exponent - 1023 - 52)
    }
}

fn add_product(sum: &mut [u64; 84], a: f64, b: f64, coefficient: u64, adjustment: i32) {
    let (a, ae) = integer_parts(a);
    let (b, be) = integer_parts(b);
    if a == 0 || b == 0 {
        return;
    }
    let product = u128::from(a) * u128::from(b);
    let lower = u128::from(product as u64) * u128::from(coefficient);
    let upper = (product >> 64) * u128::from(coefficient) + (lower >> 64);
    let limbs = [lower as u64, upper as u64, (upper >> 64) as u64];
    // Smallest input product exponent is -2148; multiplying the denominator
    // by the half-subnormal unit gives -3223. The greatest sum bit is 2048,
    // so 84*64 bits leave room for every carry across this fixed domain.
    let offset = (ae + be + adjustment + 3223) as usize;
    let (word, shift) = (offset / 64, offset % 64);
    for (index, limb) in limbs.into_iter().enumerate() {
        add_word(sum, word + index, limb << shift);
        if shift != 0 {
            add_word(sum, word + index + 1, limb >> (64 - shift));
        }
    }
}

fn add_word(sum: &mut [u64; 84], mut index: usize, mut value: u64) {
    while value != 0 {
        let (next, carry) = sum[index].overflowing_add(value);
        sum[index] = next;
        index += 1;
        value = u64::from(carry);
    }
}
