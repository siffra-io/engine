//! R215: IMSUM and IMPRODUCT running totals. A partial sum or product may
//! leave the binary64 range and come back; only a final result past it is
//! #NUM!. While every partial result stays in range, the plain total is used,
//! so ordinary results are unchanged.
use super::complex_coefficient::ComplexCoefficient;
use super::complex_value::Complex;
use crate::ErrorKind;

/// Terms of at least 2^-900 are also summed at 2^-64 scale: exact for them,
/// and 2^64 such terms cannot overflow. Smaller terms cannot overflow at all.
const SMALL: f64 = f64::from_bits((1023 - 900) << 52);
const DOWN: f64 = f64::from_bits((1023 - 64) << 52);
const UP: f64 = f64::from_bits((1023 + 64) << 52);

pub(super) struct ComplexTotal {
    product: bool,
    plain: Complex,
    scaled: [f64; 2],
    small: [f64; 2],
    wide: [ComplexCoefficient; 2],
    left_range: bool,
}

impl ComplexTotal {
    pub(super) fn new(product: bool) -> Self {
        let one = if product { 1.0 } else { 0.0 };
        Self {
            product,
            plain: Complex::new(one, 0.0),
            scaled: [0.0; 2],
            small: [0.0; 2],
            wide: [ComplexCoefficient::exact(one), ComplexCoefficient::exact(0.0)],
            left_range: false,
        }
    }

    pub(super) fn push(&mut self, z: Complex) -> Result<(), ErrorKind> {
        self.plain.suffix = self.plain.same_suffix(z)?;
        if self.product {
            let [a, b] = self.wide;
            // A partial product that left the range feeds the next factor.
            self.left_range |= !a.normal() || !b.normal();
            let (c, d) = (ComplexCoefficient::exact(z.re), ComplexCoefficient::exact(z.im));
            self.wide = [
                ComplexCoefficient::wide_dot(a, c, b.negate(), d),
                ComplexCoefficient::wide_dot(a, d, b, c),
            ];
            self.plain = self.plain.mul(z);
        } else {
            for (index, term) in [z.re, z.im].into_iter().enumerate() {
                if term.abs() >= SMALL {
                    self.scaled[index] += term * DOWN;
                } else {
                    self.small[index] += term;
                }
            }
            self.plain = self.plain.add(z);
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Complex {
        let suffix = self.plain.suffix;
        let (re, im) = if self.product {
            if !self.left_range {
                return self.plain;
            }
            (self.wide[0].rounded(), self.wide[1].rounded())
        } else {
            // A finite plain sum never overflowed; otherwise rescale once.
            let component = |plain: f64, index: usize| {
                if plain.is_finite() {
                    plain
                } else {
                    self.scaled[index] * UP + self.small[index]
                }
            };
            (component(self.plain.re, 0), component(self.plain.im, 1))
        };
        Complex {
            suffix,
            ..Complex::new(re, im)
        }
    }
}
