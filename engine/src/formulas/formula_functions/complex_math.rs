//! Original cartesian kernels from DLMF4.2/4.21/4.28; no numerical dependency.
use super::complex_coefficient::ComplexCoefficient;
use super::complex_value::Complex;

impl Complex {
    pub(super) fn add(self, b: Self) -> Self {
        Self {
            re: self.re + b.re,
            im: self.im + b.im,
            ..self
        }
    }
    pub(super) fn sub(self, b: Self) -> Self {
        Self {
            re: self.re - b.re,
            im: self.im - b.im,
            ..self
        }
    }
    pub(super) fn mul(self, b: Self) -> Self {
        if !self.finite() || !b.finite() {
            return Self {
                re: f64::NAN,
                im: f64::NAN,
                ..self
            };
        }
        Self {
            re: ComplexCoefficient::dot(self.re, b.re, -self.im, b.im).value(),
            im: ComplexCoefficient::dot(self.re, b.im, self.im, b.re).value(),
            ..self
        }
    }
    pub(super) fn div(self, b: Self) -> Self {
        if !self.finite() || !b.finite() {
            return Self {
                re: f64::NAN,
                im: f64::NAN,
                ..self
            };
        }
        // Each numerator component and the denominator retain their own
        // product exponents; a large real part never erases a small imaginary part.
        let denominator = ComplexCoefficient::dot(b.re, b.re, b.im, b.im);
        Self {
            re: ComplexCoefficient::dot(self.re, b.re, self.im, b.im).divide(denominator),
            im: ComplexCoefficient::dot(self.im, b.re, -self.re, b.im).divide(denominator),
            ..self
        }
    }
    pub(super) fn log_abs(self) -> f64 {
        let scale = self.re.abs().max(self.im.abs());
        let small = self.re.abs().min(self.im.abs());
        if (0.5..=2.0).contains(&scale) {
            // Near |z| = 1, ln(scale) and the ratio term cancel. Take
            // ln(1 + (a-1)(a+1) + b^2) with every part carried exactly
            // (a-1 is exact here; a+1, both products and their sum keep
            // their rounding errors), so the small total keeps its digits.
            let two_sum = |x: f64, y: f64| {
                let sum = x + y;
                let back = sum - x;
                (sum, (x - (sum - back)) + (y - back))
            };
            let below = scale - 1.0;
            let (above, above_low) = two_sum(scale, 1.0);
            let product = below * above;
            let product_low = below.mul_add(above, -product) + below * above_low;
            let square = small * small;
            let square_low = small.mul_add(small, -square);
            let (total, total_low) = two_sum(product, square);
            return 0.5 * (total + (total_low + product_low + square_low)).ln_1p();
        }
        let ratio = small / scale;
        scale.ln() + 0.5 * (ratio * ratio).ln_1p()
    }
    pub(super) fn sqrt(self) -> Self {
        if self.zero() {
            return self;
        }
        let scale = self.re.abs().max(self.im.abs());
        let a = self.re / scale;
        let b = self.im / scale;
        let component = scale.sqrt() * ((a.hypot(b) + a.abs()) * 0.5).sqrt();
        let (re, im) = if self.re >= 0.0 {
            (component, self.im / (2.0 * component))
        } else {
            (self.im.abs() / (2.0 * component), component.copysign(self.im))
        };
        Self { re, im, ..self }
    }
    pub(super) fn exp(self) -> Self {
        Self {
            re: exp_product(self.re, self.im.cos()),
            im: exp_product(self.re, self.im.sin()),
            ..self
        }
    }
    pub(super) fn sin(self) -> Self {
        Self {
            re: hyperbolic_product(self.im, self.re.sin(), false),
            im: hyperbolic_product(self.im, self.re.cos(), true),
            ..self
        }
    }
    pub(super) fn cos(self) -> Self {
        Self {
            re: hyperbolic_product(self.im, self.re.cos(), false),
            im: -hyperbolic_product(self.im, self.re.sin(), true),
            ..self
        }
    }
    pub(super) fn sinh(self) -> Self {
        Self {
            re: hyperbolic_product(self.re, self.im.cos(), true),
            im: hyperbolic_product(self.re, self.im.sin(), false),
            ..self
        }
    }
    pub(super) fn cosh(self) -> Self {
        Self {
            re: hyperbolic_product(self.re, self.im.cos(), false),
            im: hyperbolic_product(self.re, self.im.sin(), true),
            ..self
        }
    }
    pub(super) fn tan(self, cot: bool) -> Self {
        if self.im == 0.0 {
            return Self {
                re: if cot { 1.0 / self.re.tan() } else { self.re.tan() },
                im: 0.0,
                ..self
            };
        }
        let (sin, cos) = self.re.sin_cos();
        if self.im.abs() < 350.0 {
            let (sinh, cosh) = (self.im.sinh(), self.im.cosh());
            let denominator = if cot { sin.hypot(sinh) } else { cos.hypot(sinh) };
            return Self {
                re: (sin / denominator) * (cos / denominator),
                im: ((sinh / denominator) * (cosh / denominator)) * if cot { -1.0 } else { 1.0 },
                ..self
            };
        }
        // Divide DLMF4.21.39/40 by cosh(2y), keeping the large-|y| limit.
        let t = (-2.0 * self.im.abs()).exp();
        let sech = 2.0 * t / (1.0 + t * t);
        let cos2 = cos * cos - sin * sin;
        let denominator = 1.0 + if cot { -cos2 * sech } else { cos2 * sech };
        let imaginary = (1.0 - t * t) / (1.0 + t * t) * self.im.signum();
        Self {
            re: 2.0 * sin * cos * sech / denominator,
            im: if cot {
                -imaginary / denominator
            } else {
                imaginary / denominator
            },
            ..self
        }
    }
    pub(super) fn reciprocal_trig(self, name: &str) -> Self {
        // Scale sin/cos/sinh/cosh by exp(-|growth|). Their inverse remains
        // representable even when the original function would overflow.
        let hyperbolic = matches!(name, "IMCSCH" | "IMSECH");
        let cosecant = matches!(name, "IMCSC" | "IMCSCH");
        let (growth, angle) = if hyperbolic {
            (self.re, self.im)
        } else {
            (self.im, self.re)
        };
        let t = (-growth.abs()).exp();
        let even = 0.5 * (1.0 + t * t);
        let odd = -0.5 * (-2.0 * growth.abs()).exp_m1() * growth.signum();
        let (sin, cos) = angle.sin_cos();
        let (re, im) = match (hyperbolic, cosecant) {
            (false, true) => (sin * even, cos * odd),
            (false, false) => (cos * even, -sin * odd),
            (true, true) => (cos * odd, sin * even),
            (true, false) => (cos * even, sin * odd),
        };
        let inverse = Self {
            re: 1.0,
            im: 0.0,
            ..self
        }
        .div(Self::new(re, im));
        Self {
            re: exp_product(-growth.abs(), inverse.re),
            im: exp_product(-growth.abs(), inverse.im),
            ..self
        }
    }
}

fn exp_product(exponent: f64, factor: f64) -> f64 {
    if factor == 0.0 {
        return 0.0;
    }
    let exp = exponent.exp();
    if exp.is_normal() {
        return exp * factor;
    }
    // Splitting retains Cartesian components when exp alone overflows or is
    // subnormal, without the rounding loss of adding log(factor) to exponent.
    let half = (exponent * 0.5).exp();
    (factor * half) * half
}

fn hyperbolic_product(argument: f64, factor: f64, odd: bool) -> f64 {
    if factor == 0.0 {
        return 0.0;
    }
    if argument.abs() < 700.0 {
        return factor * if odd { argument.sinh() } else { argument.cosh() };
    }
    exp_product(
        argument.abs(),
        if odd {
            0.5 * factor * argument.signum()
        } else {
            0.5 * factor
        },
    )
}
