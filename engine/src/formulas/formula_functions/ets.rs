//! R213: published additive ETS, fixed typed modes and contained target transforms.
use super::distribution_math::normal_inv;
use super::ets_data::{read, setting, target};
use super::ets_model::{EtsModel, detect};
use super::numeric::finish;
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn ets(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let confidence = call.name() == "FORECAST.ETS.CONFINT";
    let statistics = call.name() == "FORECAST.ETS.STAT";
    let seasonality = call.name() == "FORECAST.ETS.SEASONALITY";
    let start = usize::from(!statistics && !seasonality);
    let season_index = if confidence { 4 } else { 3 };
    let completion_index = if seasonality { 2 } else { season_index + 1 };
    let mut controls = [1.0, 1.0, 1.0, 0.95, 1.0];
    for (i, index) in [
        (0, season_index),
        (1, completion_index),
        (2, completion_index + 1),
        (3, 3),
        (4, 2),
    ] {
        if (i == 0 && seasonality) || (i == 3 && !confidence) || (i == 4 && !statistics) {
            continue;
        }
        controls[i] = match setting(call, index, controls[i])? {
            Ok(n) => n,
            Err(e) => return Ok(e),
        };
    }
    let [season, completion, aggregation, interval, statistic] = controls;
    if !(0.0..=8760.0).contains(&season)
        || season.fract() != 0.0
        || ![0.0, 1.0].contains(&completion)
        || !(1.0..=7.0).contains(&aggregation)
        || aggregation.fract() != 0.0
        || (confidence && (interval <= 0.0 || interval >= 1.0))
        || (statistics && (!(1.0..=8.0).contains(&statistic) || statistic.fract() != 0.0))
    {
        return Ok(call.fail(ErrorKind::Num, "invalid_forecast_control").into());
    }
    let data = match read(call, start, completion as u32, aggregation as u32)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let period = if season == 1.0 || seasonality {
        detect(&data.values)
    } else {
        season as usize
    };
    if period > data.values.len() / 2 {
        return Ok(call.fail(ErrorKind::Num, "insufficient_seasonal_cycles").into());
    }
    if seasonality {
        return Ok(Value::number(period as f64));
    }
    let model = EtsModel::fit(&data.values, period);
    if statistics {
        let mean_absolute = model.errors.iter().map(|e| e.abs()).sum::<f64>() / model.length as f64;
        let value = match statistic as u32 {
            1..=3 => model.gains[statistic as usize - 1],
            4 => {
                let lag = period.max(1);
                let denominator = data.values[lag..]
                    .iter()
                    .zip(&data.values[..data.values.len() - lag])
                    .map(|(a, b)| (a / model.scale - b / model.scale).abs())
                    .sum::<f64>()
                    / (data.values.len() - lag) as f64;
                if denominator == 0.0 {
                    0.0
                } else {
                    mean_absolute / denominator
                }
            }
            5 => {
                model
                    .errors
                    .iter()
                    .zip(&data.values)
                    .map(|(e, y)| {
                        let y = y / model.scale;
                        let denominator = y.abs() + (y - e).abs();
                        if denominator == 0.0 {
                            0.0
                        } else {
                            2.0 * e.abs() / denominator
                        }
                    })
                    .sum::<f64>()
                    / model.length as f64
            }
            6 => mean_absolute * model.scale,
            7 => (model.errors.iter().map(|e| e * e).sum::<f64>() / model.length as f64).sqrt() * model.scale,
            8 => data.step,
            _ => unreachable!(),
        };
        return Ok(finish(call, value));
    }
    let query = call.value(0)?;
    transform(call, &query, |query| {
        let query = match target(call, query, data.dates) {
            Ok(n) => n,
            Err(e) => return e,
        };
        let horizon = (query - data.first) / data.step - (data.values.len() - 1) as f64;
        if !horizon.is_finite() || horizon < 0.0 {
            return call
                .fail(ErrorKind::Num, "forecast_target_before_history_end")
                .argument(1)
                .into();
        }
        let value = if confidence {
            model.margin(horizon, -normal_inv((1.0 - interval) / 2.0))
        } else {
            model.forecast(horizon)
        };
        finish(call, value)
    })
}
