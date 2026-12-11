//! Compare two four-decimal temperature indications with an optional reference interval.
//! The interval is hypothetical. Whether it describes this water sample and the
//! provenance of any measurement must be established separately.
use serde_json::{json, Value};
use std::{env, process::ExitCode};

const PRINT_STEP: i64 = 100; // microdegrees Celsius per printed unit

fn compare(t1: i64, t2: i64, reference: Option<[i64; 2]>) -> Result<Value, String> {
    if t1 % PRINT_STEP != 0 || t2 % PRINT_STEP != 0 {
        return Err(
            "each printed indication must be a multiple of 100 microdegrees Celsius".into(),
        );
    }
    if reference.is_some_and(|[lo, hi]| lo > hi) {
        return Err("reference interval is reversed".into());
    }

    // Work in twice-microdegrees so neither midpoints nor half-distances need division.
    // Any real indication that rounds to t lies inside [t - step/2, t + step/2].
    let sum = i128::from(t1) + i128::from(t2);
    let gap = (i128::from(t1) - i128::from(t2)).abs();
    let step = i128::from(PRINT_STEP);
    let midpoint = [sum - step, sum + step];
    // For any common temperature theta, 2 max_i |Ti - theta| >= |T1 - T2|.
    let minimax = (gap - step).max(0);

    let ranking = match reference {
        None => "NoReference",
        Some(_) if gap <= step => "Undetermined", // Indications can coincide.
        Some([lo, hi]) => {
            // Distinct T1, T2 are equally distant at (T1 + T2)/2.
            // Strict separation is required for every allowed indication and reference.
            if 2 * i128::from(lo) > midpoint[1] {
                if t1 > t2 {
                    "T1Closer"
                } else {
                    "T2Closer"
                }
            } else if 2 * i128::from(hi) < midpoint[0] {
                if t1 < t2 {
                    "T1Closer"
                } else {
                    "T2Closer"
                }
            } else {
                "Undetermined"
            }
        }
    };
    let exact = |n| i64::try_from(n).map_err(|_| "result exceeds signed 64-bit JSON range");
    Ok(json!({
        "t1_micro_c": t1,
        "t2_micro_c": t2,
        "print_half_width_micro_c": PRINT_STEP / 2,
        "midpoint_bounds_twice_micro_c": [exact(midpoint[0])?, exact(midpoint[1])?],
        "minimax_lower_bound_twice_micro_c": exact(minimax)?,
        "reference_micro_c": reference,
        "conditional_ranking": ranking
    }))
}

fn run(args: &[String]) -> Result<Value, String> {
    let parse = |s: &str| {
        s.parse::<i64>()
            .map_err(|_| format!("invalid signed integer: {s}"))
    };
    match args {
        [t1, t2] => compare(parse(t1)?, parse(t2)?, None),
        [t1, t2, lo, hi] => compare(parse(t1)?, parse(t2)?, Some([parse(lo)?, parse(hi)?])),
        _ => Err(
            "usage: oden_reference T1 T2 [REF_LOW REF_HIGH] (integer microdegrees Celsius)".into(),
        ),
    }
}

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_event_and_control_quantization_bounds() {
        for (t1, t2, midpoints, minimax) in [
            (-1_171_900, -1_307_600, [-2_479_600, -2_479_400], 135_600),
            (-1_298_400, -1_290_700, [-2_589_200, -2_589_000], 7_600),
        ] {
            let report = compare(t1, t2, None).unwrap();
            assert_eq!(report["midpoint_bounds_twice_micro_c"], json!(midpoints));
            assert_eq!(report["minimax_lower_bound_twice_micro_c"], minimax);
            assert_eq!(report["conditional_ranking"], "NoReference");
            assert!(report["reference_micro_c"].is_null());
        }
    }

    #[test]
    fn strict_boundaries_swapping_channels_and_widening_a_reference() {
        let classify =
            |a, b, interval| compare(a, b, Some(interval)).unwrap()["conditional_ranking"].clone();
        // For indicated 0 and 400, midpoint uncertainty is [150, 250].
        assert_eq!(classify(400, 0, [251, 500]), "T1Closer");
        assert_eq!(classify(400, 0, [-500, 149]), "T2Closer");
        assert_eq!(classify(0, 400, [251, 500]), "T2Closer");
        assert_eq!(classify(0, 400, [-500, 149]), "T1Closer");
        for interval in [[250, 500], [-500, 150], [149, 251], [200, 200]] {
            assert_eq!(classify(400, 0, interval), "Undetermined");
        }
        for touching_or_equal in [0, 100, -100] {
            assert_eq!(classify(0, touching_or_equal, [500, 500]), "Undetermined");
        }
    }

    #[test]
    fn triangle_bound_is_tight_and_holds_for_any_common_temperature() {
        for separation in [0_i64, 100, 200, 500] {
            let lower = compare(0, separation, None).unwrap()["minimax_lower_bound_twice_micro_c"]
                .as_i64()
                .unwrap();
            let mut attained = false;
            for a in -50..=50 {
                for b in separation - 50..=separation + 50 {
                    // For fixed a and b the midpoint attains min_theta 2*max(error).
                    let best_for_pair = (b - a).abs();
                    assert!(best_for_pair >= lower);
                    attained |= best_for_pair == lower;
                }
            }
            assert!(attained);
        }
    }

    #[test]
    fn domain_overflow_and_extreme_reference_endpoints_are_handled() {
        assert!(compare(101, 0, None).is_err());
        assert!(compare(0, 200, Some([1, -1])).is_err());
        let huge = i64::MAX / PRINT_STEP * PRINT_STEP;
        assert!(compare(huge, huge, None).is_err());
        assert!(compare(huge, -huge, None).is_err());
        assert_eq!(
            compare(0, 200, Some([i64::MIN, i64::MIN])).unwrap()["conditional_ranking"],
            "T1Closer"
        );
        assert_eq!(
            compare(0, 200, Some([i64::MAX, i64::MAX])).unwrap()["conditional_ranking"],
            "T2Closer"
        );
    }
}
