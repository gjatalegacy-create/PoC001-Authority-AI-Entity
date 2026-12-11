//! Read-only comparison of turns 3 and 5 from two extracted native ERA histories.
use serde_json::{json, Value};
use std::{env, error::Error, fs, path::Path, process::ExitCode};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn require(ok: bool, field: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(format!("Missing or inconsistent {field}").into())
    }
}

fn string<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    obj[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Invalid {key}").into())
}

fn id<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    let value = string(obj, key)?;
    require(
        value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
        key,
    )?;
    Ok(value)
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn gates(log: &str) -> Result<Value> {
    let mut matches = log
        .lines()
        .filter_map(|l| l.strip_prefix("[HCP_GATE] phase=final "));
    let line = matches.next().ok_or("Missing final HCP gate")?;
    require(matches.next().is_none(), "unique final gate")?;
    let mut obj = json!({});
    for key in [
        "energy_pass",
        "thermal_pass",
        "on_battery",
        "active",
        "current_present",
        "current_bytes",
    ] {
        let mut values = line
            .split_whitespace()
            .filter_map(|s| s.split_once('='))
            .filter(|(k, _)| *k == key);
        let (_, value) = values.next().ok_or_else(|| format!("Missing gate {key}"))?;
        require(values.next().is_none(), key)?;
        obj[key] = if key == "current_bytes" {
            json!(value.parse::<u64>()?)
        } else {
            json!(value.parse::<bool>()?)
        };
    }
    Ok(obj)
}

struct Turn {
    raw_input: Vec<u8>,
    scope: Value,
    receipt: Value,
}

fn load_turn(dir: &Path, n: u8) -> Result<Turn> {
    let raw_input = fs::read(dir.join(format!("c{n}.json")))?;
    let payload: Value = serde_json::from_slice(&raw_input)?;
    let scope = read_json(&dir.join(format!("{n}-scope.stdout")))?;
    let receipt = read_json(&dir.join(format!("{n}-read.stdout")))?;
    require(
        string(&payload, "user_text")? == string(&scope, "actual_user_text")?,
        "bound user text",
    )?;
    let claim = string(&scope, "canonical_proposition")?;
    for (field, label) in [
        ("jd_part1", "jd1"),
        ("jd_part2", "jd2"),
        ("claim_radians", "claim"),
        ("tolerance_radians", "tol"),
    ] {
        let value = payload["scientific_query"][field]
            .as_f64()
            .ok_or_else(|| format!("Invalid {field}"))?;
        let encoded = format!("{label}={:016x}", value.to_bits());
        require(
            value.is_finite()
                && claim
                    .split_whitespace()
                    .any(|t| t.trim_end_matches('.') == encoded),
            field,
        )?;
    }
    require(
        id(&scope, "identity_key")? == id(&receipt, "cognitive_session_id")?,
        "entity binding",
    )?;
    require(
        id(&scope, "record_id")? == id(&receipt, "source_dialogue_record_id")?,
        "source binding",
    )?;
    id(&scope, "query_sha256")?;
    id(&receipt, "shadow_receipt_id")?;
    require(
        scope["knowledge_write"].as_u64() == Some(0)
            && scope.get("knowledge_verdict") == Some(&Value::Null)
            && scope["authority_transferred"].as_bool() == Some(false),
        "intermediate ownership",
    )?;
    for key in ["kis_mass", "kic_mass", "relation"] {
        require(scope[key].as_u64().is_some(), key)?;
    }
    for key in ["y_verdict", "x_verdict"] {
        require(matches!(receipt[key].as_u64(), Some(0 | 1)), key)?;
    }
    require(
        receipt
            .get("failure_witness_cause")
            .is_some_and(|v| v.is_null() || v.is_string()),
        "cause",
    )?;
    require(
        receipt["failure_witness_historical_veto"].is_boolean(),
        "historical veto",
    )?;
    Ok(Turn {
        raw_input,
        scope,
        receipt,
    })
}

fn link(previous: &Value, current: &Value) -> Result<()> {
    for (left, right) in [
        ("bundle_identity", "predecessor_identity"),
        ("request_sha256", "predecessor_request_sha256"),
        ("cognitive_session_id", "cognitive_session_id"),
    ] {
        require(id(previous, left)? == id(current, right)?, right)?;
    }
    Ok(())
}

fn projection(turn: &Turn) -> Value {
    json!({"Y_X":[turn.receipt["y_verdict"],turn.receipt["x_verdict"]],
           "witnessed_cause":turn.receipt["failure_witness_cause"],
           "historical_veto":turn.receipt["failure_witness_historical_veto"]})
}

// The native v0.1.0 continuation is the source for these specific classified-history counts.
fn historical_counts(question: &str) -> Result<[u64; 3]> {
    let mut occurrences = question.match_indices("Historiku i klasifikuar: ");
    let (offset, marker) = occurrences
        .next()
        .ok_or("Missing classified-history counts")?;
    require(
        occurrences.next().is_none(),
        "unique classified-history counts",
    )?;
    let (fields, _) = question[offset + marker.len()..]
        .split_once(';')
        .ok_or("Unterminated history counts")?;
    let fields = fields.split(", ").collect::<Vec<_>>();
    require(fields.len() == 3, "three historical counts")?;
    let mut counts = [0; 3];
    for (i, key) in ["P=", "N=", "prejardhje_e_pazgjidhur="].iter().enumerate() {
        counts[i] = fields[i]
            .strip_prefix(key)
            .ok_or("Unexpected historical counter")?
            .parse()?;
    }
    Ok(counts)
}

struct History {
    prior: Turn,
    current: Turn,
    gate: Value,
    classified: [u64; 3],
}

impl History {
    fn load(dir: &Path) -> Result<Self> {
        let prior = load_turn(dir, 3)?;
        let current = load_turn(dir, 5)?;
        link(&prior.receipt, &current.receipt)?;
        let gate = gates(&fs::read_to_string(dir.join("5-native.stderr"))?)?;
        let classified = historical_counts(string(&current.receipt, "continuation_question")?)?;
        Ok(Self {
            prior,
            current,
            gate,
            classified,
        })
    }

    fn describe(&self) -> Value {
        json!({"prior_proposition": self.prior.scope["canonical_proposition"],
               "prior_decision": projection(&self.prior),
               "current_classified_history": {"P":self.classified[0],"N":self.classified[1],"unresolved":self.classified[2]},
               "current_decision":projection(&self.current),"current_hcp":self.gate,
               "predecessor_bundle":self.current.receipt["predecessor_identity"],
               "shadow_receipt":self.current.receipt["shadow_receipt_id"]})
    }
}

fn compare(a: &History, b: &History) -> Result<Value> {
    require(
        a.current.raw_input == b.current.raw_input,
        "identical current scientific input bytes",
    )?;
    for key in [
        "canonical_proposition",
        "query_sha256",
        "kis_mass",
        "kic_mass",
        "relation",
        "identity_key",
    ] {
        require(a.current.scope[key] == b.current.scope[key], key)?;
    }
    let flags_match = [
        "energy_pass",
        "thermal_pass",
        "on_battery",
        "active",
        "current_present",
    ]
    .iter()
    .all(|k| a.gate[*k] == b.gate[*k]);
    let both_or_neither_have_bytes = (a.gate["current_bytes"].as_u64() == Some(0))
        == (b.gate["current_bytes"].as_u64() == Some(0));
    Ok(
        json!({"current_proposition":a.current.scope["canonical_proposition"],
              "current_KiS_KiC":[a.current.scope["kis_mass"],a.current.scope["kic_mass"]],
              "same_current_input_bytes":true,"same_current_semantic_evidence":true,
              "prior_proposition_changed":a.prior.scope["canonical_proposition"] != b.prior.scope["canonical_proposition"],
              "same_visible_gate_class": flags_match && both_or_neither_have_bytes,
              "same_current_yx": a.current.receipt["y_verdict"]==b.current.receipt["y_verdict"] && a.current.receipt["x_verdict"]==b.current.receipt["x_verdict"],
              "same_witnessed_cause":a.current.receipt["failure_witness_cause"]==b.current.receipt["failure_witness_cause"],
              "same_historical_veto":a.current.receipt["failure_witness_historical_veto"]==b.current.receipt["failure_witness_historical_veto"],
              "same_terminal_projection":projection(&a.current)==projection(&b.current),
              "left":a.describe(),"right":b.describe()}),
    )
}

fn run() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    require(
        args.len() == 2,
        "arguments: krahaso_histori <arm-left> <arm-right>",
    )?;
    let left = History::load(Path::new(&args[0]))?;
    let right = History::load(Path::new(&args[1]))?;
    println!(
        "{}",
        serde_json::to_string_pretty(&compare(&left, &right)?)?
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
    fn history_counters_keep_zero_distinct_from_an_absent_or_unreadable_field() {
        let q = "Historiku i klasifikuar: P=2, N=0, prejardhje_e_pazgjidhur=3; detail";
        assert_eq!(historical_counts(q).unwrap(), [2, 0, 3]);
        assert!(historical_counts("").is_err());
        assert!(historical_counts(&q.replace("N=0", "P=0")).is_err());
        assert!(historical_counts(&format!("{q} {q}")).is_err());
    }

    #[test]
    fn incomplete_or_ambiguous_gates_cannot_be_reported_as_zero_budget() {
        let line = "[HCP_GATE] phase=final active=true current_present=true current_bytes=0 energy_pass=false thermal_pass=true on_battery=true";
        assert_eq!(gates(line).unwrap()["current_bytes"], 0);
        assert!(gates(&line.replace("current_bytes=0", "")).is_err());
        assert!(gates(&format!("{line} current_bytes=4")).is_err());
        assert!(gates(&format!("{line}\n{line}")).is_err());
    }

    #[test]
    fn a_valid_receipt_from_another_parent_is_not_continuity() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let old = json!({"bundle_identity":a,"request_sha256":a,"cognitive_session_id":b});
        let mut next = json!({"predecessor_identity":a,"predecessor_request_sha256":a,"cognitive_session_id":b});
        link(&old, &next).unwrap();
        next["predecessor_request_sha256"] = json!(b);
        assert!(link(&old, &next).is_err());
        assert!(link(&json!({}), &json!({})).is_err());
    }
}
