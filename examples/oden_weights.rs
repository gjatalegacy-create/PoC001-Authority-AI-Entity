//! Scalar feasibility of weights acting on calibrated, paired CTD measurements.
//! Stdin is assembled from the checked archive by etapa3/rindertimi/provo.py.
use serde_json::{json, Value};
use std::io::{self, Read};
use std::process::ExitCode;

type Result<T> = std::result::Result<T, String>;

#[derive(Default)]
struct Range {
    limits: Option<(f64, f64)>,
    count: usize,
}

impl Range {
    fn push(&mut self, value: f64) {
        self.limits = Some(match self.limits {
            Some((lo, hi)) => (lo.min(value), hi.max(value)),
            None => (value, value),
        });
        self.count += 1;
    }

    fn report(&self) -> Value {
        json!({"count": self.count, "limits_degC": self.limits})
    }
}

fn numeric(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| "expected a finite number".into())
}

// Scalar extrema give a necessary and sufficient condition only for this single
// projected difference, with free common convex weights in a nonempty set.
fn bound(on: &Range, off: &Range, (low, high): (f64, f64)) -> Value {
    let Some((lo, hi)) = on.limits else {
        return json!({"status":"NoPumpOnSamples"});
    };
    // Inclusive closed interval. A small outward allowance absorbs f64 roundoff;
    // this tolerance is numerical, separate from publication rounding.
    let slack = 1e-9;
    let gap_above = (low - hi) - slack;
    let gap_below = lo - high - slack;
    let gap = gap_above.max(gap_below).max(0.0);
    if gap == 0.0 {
        return json!({"status":"CompatibleInDifferenceOnly","gap_degC":0,
                      "min_pump_off_weight":0,"min_negative_weight_on_only":0});
    }
    let available = off
        .limits
        .map(|(ol, oh)| if gap_above > 0.0 { oh - hi } else { lo - ol });
    let feasible_extension = available.filter(|gain| *gain >= gap && *gain > 0.0);
    let outside_weight = feasible_extension.map(|gain| gap / gain);
    let negative_weight = (hi > lo).then(|| gap / (hi - lo));
    json!({"status":"ExcludedOnOnly","gap_degC":gap,
           "allowing_pump_off": if outside_weight.is_some() {"CompatibleInDifferenceOnly"} else {"StillExcluded"},
           "min_pump_off_weight":outside_weight,"min_negative_weight_on_only":negative_weight})
}

// The second pressure interpolation can be extrapolation at a nominal bin center.
fn group_mean(rows: &Value, used: &mut std::collections::HashSet<u64>) -> Result<[f64; 4]> {
    let rows = rows
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("empty pressure group")?;
    let mut sums = [0.; 4];
    for row in rows {
        let cols = row
            .as_array()
            .filter(|r| r.len() == 4)
            .ok_or("expected scan, pressure, T1, T2")?;
        let id = cols[0]
            .as_u64()
            .filter(|v| (1..=33902).contains(v))
            .ok_or("scan outside continuous segment")?;
        if !used.insert(id) {
            return Err("repeated group member".into());
        }
        sums[0] += id as f64;
        for i in 1..4 {
            sums[i] += numeric(&cols[i])?;
        }
    }
    Ok(sums.map(|x| x / rows.len() as f64))
}

fn interpolate(row: &Value) -> Result<Value> {
    let center = numeric(&row["center_dbar"])?;
    let mut used = std::collections::HashSet::new();
    let left = group_mean(&row["previous"], &mut used)?;
    let right = group_mean(&row["current"], &mut used)?;
    if right[1] <= left[1] {
        return Err("pressure means must increase".into());
    }
    let lambda = (center - left[1]) / (right[1] - left[1]);
    let mix = |i: usize| left[i] + lambda * (right[i] - left[i]);
    let values = [mix(0), mix(2), mix(3)];
    if !values.iter().all(|x| x.is_finite()) {
        return Err("nonfinite interpolation".into());
    }
    Ok(
        json!({"center_dbar":center,"mean_pressure_dbar":[left[1],right[1]],"group_weights":[1.-lambda,lambda],
         "extrapolated":!(0.0..=1.0).contains(&lambda),"modeled_cnt":values[0],"modeled_t1_degC":values[1],
         "modeled_t2_degC":values[2],"modeled_delta_degC":values[1]-values[2]}),
    )
}

fn evaluate(input: &Value) -> Result<Value> {
    if input["format"] != "poc001-oden-calibrated-pair-v1" {
        return Err("unknown calibrated-pair format".into());
    }
    let frames = input["frames"].as_array().ok_or("missing frames")?;
    let bins = input["bins"].as_array().ok_or("missing bins")?;
    if frames.is_empty() || bins.is_empty() {
        return Err("empty input".into());
    }
    let mut records = Vec::new();
    let mut last = 0u64;
    for row in frames {
        let a = row
            .as_array()
            .filter(|r| r.len() == 5)
            .ok_or("expected ordinal, pump, pressure, T1, T2")?;
        let id = a[0]
            .as_u64()
            .filter(|n| *n > last)
            .ok_or("ordinals must increase")?;
        let pump = a[1].as_bool().ok_or("unknown pump state")?;
        let p = numeric(&a[2])?;
        let delta = numeric(&a[3])? - numeric(&a[4])?;
        if !delta.is_finite() {
            return Err("nonfinite paired difference".into());
        }
        records.push((pump, p, delta));
        last = id;
    }
    let mut output = Vec::new();
    for bin in bins {
        let center = numeric(&bin["center_dbar"])?;
        let low = numeric(&bin["lower_dbar"])?;
        let high = numeric(&bin["upper_dbar"])?;
        let t1 = numeric(&bin["t1_degC"])?;
        let t2 = numeric(&bin["t2_degC"])?;
        let delta = t1 - t2;
        if !(low < center && center < high && delta.is_finite()) {
            return Err("invalid interval".into());
        }
        let mut on = Range::default();
        let mut off = Range::default();
        for &(pump, p, d) in &records {
            if low <= p && p < high {
                if pump {
                    on.push(d)
                } else {
                    off.push(d)
                }
            }
        }
        // Both published values are reported to four decimal places. Assuming
        // nearest rounding, a conservative enclosure for their difference is +/- 1e-4.
        let published = (delta - 0.0001, delta + 0.0001);
        output.push(json!({"center_dbar":center,"published_degC":delta,
            "comparison_interval_degC":published,"pump_on":on.report(),"pump_off":off.report(),
            "common_weight_test":bound(&on,&off,published)}));
    }
    let model = match input.get("reconstruction") {
        None => None,
        Some(rows) => Some(
            rows.as_array()
                .ok_or("expected reconstruction list")?
                .iter()
                .map(interpolate)
                .collect::<Result<Vec<_>>>()?,
        ),
    };
    Ok(
        json!({"reconstruction":model,"bins":output,"input_complete_pairs":records.len(),"shadow_verdict":null,"knowledge_write":0}),
    )
}

fn main() -> ExitCode {
    let mut data = String::new();
    let result = io::stdin()
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())
        .and_then(|_| serde_json::from_str(&data).map_err(|e| e.to_string()))
        .and_then(|v| evaluate(&v));
    match result {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn series(samples: &[f64]) -> Range {
        let mut r = Range::default();
        for &x in samples {
            r.push(x);
        }
        r
    }
    #[test]
    fn off_weight_and_signed_weight_have_distinct_assumptions() {
        let r = bound(&series(&[0., 1.]), &series(&[3.]), (2., 2.));
        assert!((r["min_pump_off_weight"].as_f64().unwrap() - 0.5).abs() < 1e-8);
        assert!((r["min_negative_weight_on_only"].as_f64().unwrap() - 1.).abs() < 1e-8);
        // Reflection exchanges a lower and an upper exclusion.
        let q = bound(&series(&[-1., 0.]), &series(&[-3.]), (-2., -2.));
        assert_eq!(r, q);
    }
    #[test]
    fn touching_is_compatible_and_constant_or_missing_sets_cannot_span_a_gap() {
        assert_eq!(
            bound(&series(&[1., 2.]), &series(&[]), (2., 3.))["status"],
            "CompatibleInDifferenceOnly"
        );
        let r = bound(&series(&[1., 1.]), &series(&[0.]), (2., 2.));
        assert!(r["min_negative_weight_on_only"].is_null());
        assert_eq!(r["allowing_pump_off"], "StillExcluded");
        assert_eq!(
            bound(&series(&[]), &series(&[4.]), (2., 2.))["status"],
            "NoPumpOnSamples"
        );
    }
    #[test]
    fn inclusion_is_left_closed_and_deduplication_never_changes_weight_silently() {
        let mut data = json!({"format":"poc001-oden-calibrated-pair-v1","frames":[[1,true,8.9,1.,0.],[2,false,9.1,4.,0.]],"bins":[{"center_dbar":9.,"lower_dbar":8.9,"upper_dbar":9.1,"t1_degC":1.,"t2_degC":0.}]});
        let row = &evaluate(&data).unwrap()["bins"][0];
        assert_eq!(row["pump_on"]["count"], 1);
        assert_eq!(row["pump_off"]["count"], 0);
        data["frames"][1][0] = json!(1);
        assert!(evaluate(&data).is_err());
    }
    #[test]
    fn extrapolation_and_overlapping_or_degenerate_groups() {
        let mut row =
            json!({"center_dbar":9.,"previous":[[3,8.8,2.,1.]],"current":[[8,8.9,3.,1.]]});
        let v = interpolate(&row).unwrap();
        assert_eq!(v["extrapolated"], true);
        assert!((v["modeled_delta_degC"].as_f64().unwrap() - 3.).abs() < 1e-10);
        row["current"][0][1] = json!(8.8);
        assert!(interpolate(&row).is_err());
        row["current"] = json!([[3, 8.9, 2., 1.]]);
        assert!(interpolate(&row).is_err());
    }
}
