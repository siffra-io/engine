//! R212 argument policy and legacy names; every numerical law has one kernel.
use super::distribution_bessel::bessel;
use super::numeric::{finish, number};
use super::transform::transform;
use super::{distribution_continuous, distribution_discrete};
use crate::{Call, EngineError, ErrorKind, Literal, Value};
pub(crate) fn distribution(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let original = call.name().to_owned();
    let name = match original.as_str() {
        "BETADIST" => "BETA.DIST",
        "BETAINV" => "BETA.INV",
        "BINOMDIST" => "BINOM.DIST",
        "CHIDIST" => "CHISQ.DIST.RT",
        "CHIINV" => "CHISQ.INV.RT",
        "CONFIDENCE" => "CONFIDENCE.NORM",
        "CRITBINOM" => "BINOM.INV",
        "EXPONDIST" => "EXPON.DIST",
        "FDIST" => "F.DIST.RT",
        "FINV" => "F.INV.RT",
        "GAMMADIST" => "GAMMA.DIST",
        "GAMMAINV" => "GAMMA.INV",
        "HYPGEOMDIST" => "HYPGEOM.DIST",
        "LOGINV" => "LOGNORM.INV",
        "LOGNORMDIST" => "LOGNORM.DIST",
        "NEGBINOMDIST" => "NEGBINOM.DIST",
        "NORMDIST" => "NORM.DIST",
        "NORMINV" => "NORM.INV",
        "NORMSDIST" => "NORM.S.DIST",
        "NORMSINV" => "NORM.S.INV",
        "POISSON" => "POISSON.DIST",
        "TINV" => "T.INV.2T",
        "WEIBULL" => "WEIBULL.DIST",
        other => other,
    };
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(e) = number(call, &input, 0)
    {
        return Ok(e);
    }
    let implicit = matches!(
        original.as_str(),
        "BETADIST" | "NORMSDIST" | "LOGNORMDIST" | "HYPGEOMDIST" | "NEGBINOMDIST"
    );
    let flag_index = match name {
        "NORM.DIST" | "LOGNORM.DIST" | "F.DIST" | "BINOM.DIST" | "BETA.DIST" | "GAMMA.DIST" | "WEIBULL.DIST"
        | "NEGBINOM.DIST" => Some(3),
        "NORM.S.DIST" => Some(1),
        "T.DIST" | "CHISQ.DIST" | "EXPON.DIST" | "POISSON.DIST" => Some(2),
        "HYPGEOM.DIST" => Some(4),
        _ => None,
    };
    let mut values = vec![0.0];
    let mut cumulative = !matches!(original.as_str(), "HYPGEOMDIST" | "NEGBINOMDIST");
    for i in 1..call.len() {
        let value = call.value(i)?;
        if Some(i) == flag_index && !implicit {
            cumulative = match value {
                Value::Literal(Literal::Boolean(b)) => b,
                Value::Empty => false,
                Value::Error(_) => return Ok(value),
                _ => {
                    return Ok(call
                        .fail(ErrorKind::Value, "expected_boolean")
                        .argument((i + 1) as u32)
                        .received(&value)
                        .into());
                }
            };
            values.push(0.0);
        } else {
            match number(call, &value, i) {
                Ok(v) => values.push(v),
                Err(e) => return Ok(e),
            }
        }
    }
    if original == "BETADIST" {
        values.insert(3, 0.0);
    }
    transform(call, &input, |value| {
        let mut v = values.clone();
        v[0] = match number(call, value, 0) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let result = if name.starts_with("BESSEL") {
            Ok(bessel(name, v[0], v[1]))
        } else if matches!(
            name,
            "BINOM.DIST" | "BINOM.DIST.RANGE" | "BINOM.INV" | "POISSON.DIST" | "NEGBINOM.DIST" | "HYPGEOM.DIST"
        ) {
            distribution_discrete::calculate(name, &v, cumulative)
        } else {
            distribution_continuous::calculate(name, &v, cumulative)
        };
        match result {
            Ok(v)
                if v.is_nan()
                    && matches!(
                        name,
                        "BINOM.DIST"
                            | "BINOM.DIST.RANGE"
                            | "BINOM.INV"
                            | "POISSON.DIST"
                            | "NEGBINOM.DIST"
                            | "HYPGEOM.DIST"
                    ) =>
            {
                call.fail(ErrorKind::Num, "distribution_non_convergence").into()
            }
            Ok(v) => finish(call, v),
            Err(kind) => call.fail(kind, "distribution_domain").into(),
        }
    })
}
