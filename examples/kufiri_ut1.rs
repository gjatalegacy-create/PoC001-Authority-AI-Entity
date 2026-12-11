//! Read-only propagation of a bounded UT1-input error around one recovered native ERA result.
use serde_json::{json, Value};
use std::{
    env,
    error::Error,
    f64::consts::{PI, TAU},
    fs,
    path::Path,
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const MAX_NS: u64 = 86_400_000_000_000;
const TURNS_PER_UT1_DAY: f64 = 1.002_737_811_911_354_6;

fn require(ok: bool, why: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(why.into())
    }
}

fn hex_float(text: &str, name: &str) -> Result<f64> {
    let mut values = text
        .split_whitespace()
        .filter_map(|token| token.trim_end_matches('.').split_once('='))
        .filter(|(key, _)| *key == name)
        .map(|(_, v)| v);
    let bits = values.next().ok_or_else(|| format!("Missing {name}"))?;
    require(
        values.next().is_none() && bits.len() == 16 && bits.bytes().all(|x| x.is_ascii_hexdigit()),
        "Invalid or repeated f64 field",
    )?;
    let value = f64::from_bits(u64::from_str_radix(bits, 16)?);
    require(value.is_finite(), "Non-finite f64")?;
    Ok(value)
}

fn envelope(residual: f64, tolerance: f64, ns: u64) -> Result<(f64, f64, &'static str)> {
    require(
        (0.0..=PI).contains(&residual) && tolerance > 0.0 && tolerance <= PI,
        "Invalid native angular bounds",
    )?;
    require(ns <= MAX_NS, "Supported uncertainty is at most one UT1 day")?;
    let (lo, hi) = if ns == 0 {
        (residual, residual)
    } else {
        // Directed widening at each step. The input is an integer <= 2^53.
        let omega_upper =
            ((TAU.next_up() * TURNS_PER_UT1_DAY.next_up()).next_up() / 86_400.0).next_up();
        let seconds_upper = ((ns as f64) / 1e9).next_up();
        let angle_upper = (omega_upper * seconds_upper).next_up();
        (
            (residual - angle_upper).next_down().max(0.0),
            (residual + angle_upper).next_up().min(PI.next_up()),
        )
    };
    let status = if hi < tolerance {
        "StableModelSupport"
    } else if lo > tolerance {
        "StableModelCounterproof"
    } else {
        "NeedsTimePrecision"
    };
    Ok((lo, hi, status))
}

fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Invalid {k}").into())
}

fn observe(arm: &Path, turn: u8, ns: u64) -> Result<Value> {
    let scope: Value =
        serde_json::from_slice(&fs::read(arm.join(format!("{turn}-scope.stdout")))?)?;
    let receipt: Value =
        serde_json::from_slice(&fs::read(arm.join(format!("{turn}-read.stdout")))?)?;
    let canonical = string(&scope, "canonical_proposition")?;
    require(
        canonical.starts_with("MODEL_CONDITIONAL KiE IAU2000 era00 UT1 rad f64hex "),
        "Expected IAU2000 ERA/UT1/radian",
    )?;
    require(
        string(&scope, "record_id")? == string(&receipt, "source_dialogue_record_id")?
            && string(&scope, "identity_key")? == string(&receipt, "cognitive_session_id")?,
        "Mismatched source or case",
    )?;
    require(
        scope["knowledge_write"].as_u64() == Some(0)
            && scope.get("knowledge_verdict") == Some(&Value::Null)
            && scope["authority_transferred"] == false,
        "Intermediate ownership mismatch",
    )?;
    let text = string(&receipt, "continuation_question")?;
    let mut segments = text.match_indices("F64hex ERA=");
    let (pos, _) = segments.next().ok_or("Missing model readout")?;
    require(
        segments.next().is_none() && text.contains(canonical),
        "Ambiguous or mismatched ERA readout",
    )?;
    let readout = text[pos + "F64hex ".len()..]
        .split_once(". ")
        .ok_or("Missing end of model readout")?
        .0;
    let residual = hex_float(readout, "r")?;
    let tolerance = hex_float(canonical, "tol")?;
    require(
        hex_float(readout, "toleranca")?.to_bits() == tolerance.to_bits()
            && hex_float(readout, "pretendimi")?.to_bits()
                == hex_float(canonical, "claim")?.to_bits(),
        "Mismatched claim or tolerance",
    )?;
    let expected = [
        u64::from(residual < tolerance) * 10000,
        u64::from(residual > tolerance) * 10000,
    ];
    require(
        scope["kis_mass"] == expected[0] && scope["kic_mass"] == expected[1],
        "Inconsistent nominal model evidence",
    )?;
    let (low, high, status) = envelope(residual, tolerance, ns)?;
    let omega = TAU * TURNS_PER_UT1_DAY / 86_400.0;
    let y = receipt["y_verdict"].as_u64().ok_or("Missing Y")?;
    let x = receipt["x_verdict"].as_u64().ok_or("Missing X")?;
    require(y <= 1 && x <= 1, "Invalid native verdict")?;
    Ok(
        json!({"status":status,"assumed_ut1_bound_ns":ns,"omega_rad_per_ut1_s":omega,
        "nominal_residual_rad":residual,"native_tolerance_rad":tolerance,"residual_range_rad":[low,high],
        "native_receipt":string(&receipt,"shadow_receipt_id")?, "native_y_x":[y,x],
        "native_kis_kic":expected,"effect_writes":0,
        "scope":"Conditional sensitivity to bounded UT1-input error only, anchored to reported model residual"}),
    )
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    require(
        args.len() == 3,
        "Usage: kufiri_ut1 <extracted-arm> <turn> <uncertainty-ns>",
    )?;
    let turn = args[1].to_str().ok_or("Invalid turn")?.parse()?;
    let ns = args[2].to_str().ok_or("Invalid time bound")?.parse()?;
    println!(
        "{}",
        serde_json::to_string_pretty(&observe(Path::new(&args[0]), turn, ns)?)?
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thirteen_and_fourteen_ns_straddle_the_declared_tolerance() {
        assert_eq!(envelope(0.0, 1e-12, 13).unwrap().2, "StableModelSupport");
        assert_eq!(envelope(0.0, 1e-12, 14).unwrap().2, "NeedsTimePrecision");
        assert_eq!(
            envelope(1.0, 1e-12, 14).unwrap().2,
            "StableModelCounterproof"
        );
    }
    #[test]
    fn equality_and_wrap_are_conservative() {
        assert_eq!(envelope(1e-12, 1e-12, 0).unwrap().2, "NeedsTimePrecision");
        let (lo, hi, class) = envelope(PI, 1e-12, MAX_NS).unwrap();
        assert_eq!(lo, 0.0);
        assert!(hi >= PI && hi <= PI.next_up());
        assert_eq!(class, "NeedsTimePrecision");
    }
    #[test]
    fn rejects_impossible_inputs_and_ambiguous_fields() {
        assert!(envelope(f64::NAN, 1e-12, 0).is_err());
        assert!(envelope(0.0, 0.0, 0).is_err());
        assert!(envelope(0.0, 1e-12, MAX_NS + 1).is_err());
        assert!(hex_float("r=0000000000000000 r=0000000000000000", "r").is_err());
    }
}
