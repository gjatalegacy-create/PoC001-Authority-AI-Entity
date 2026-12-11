//! Read-only research fixture for bounded observations. The synthetic register is
//! the trust boundary. Its declared dependencies do not attest a physical device.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::{env, fs, process::ExitCode};

type Result<T> = std::result::Result<T, String>;

fn fields(v: &Value, expected: &[&str]) -> Result<()> {
    let map = v.as_object().ok_or("expected a JSON object")?;
    if map.len() != expected.len() || !expected.iter().all(|k| map.contains_key(*k)) {
        return Err(format!(
            "expected exactly these fields: {}",
            expected.join(", ")
        ));
    }
    Ok(())
}

fn label(v: &Value, key: &str) -> Result<String> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("{key} must be a nonempty string"))
}

fn integer(v: &Value, key: &str) -> Result<u64> {
    v[key]
        .as_u64()
        .ok_or_else(|| format!("{key} must be a nonnegative integer"))
}

#[derive(Debug, PartialEq, Eq)]
struct Scope {
    case: String,
    object: String,
    duty: String,
    proposition: String,
    revision: u64,
    unit: String,
}

impl Scope {
    fn read(v: &Value) -> Result<Self> {
        fields(
            v,
            &["case", "object", "duty", "proposition", "revision", "unit"],
        )?;
        Ok(Self {
            case: label(v, "case")?,
            object: label(v, "object")?,
            duty: label(v, "duty")?,
            proposition: label(v, "proposition")?,
            revision: integer(v, "revision")?,
            unit: label(v, "unit")?,
        })
    }
    fn is_mandated(&self) -> bool {
        self.case == "case-001"
            && self.object == "sample-7"
            && self.duty == "record-acceptance"
            && self.proposition == "reading-le-50"
            && self.revision == 0
            && self.unit == "sample-unit"
    }
    fn report(&self) -> Value {
        json!({"case":self.case,"object":self.object,"duty":self.duty,"proposition":self.proposition,
               "revision":self.revision,"unit":self.unit})
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Direction {
    Support,
    Counter,
    Undetermined,
}

#[derive(Debug, PartialEq, Eq)]
struct Facts {
    source: String,
    scope: Scope,
    low: u64,
    high: u64,
}

impl Facts {
    fn direction(&self) -> Direction {
        if self.high <= 50 {
            Direction::Support
        } else if self.low > 50 {
            Direction::Counter
        } else {
            Direction::Undetermined
        }
    }
}

struct Origin {
    facts: Facts,
    receipts: BTreeSet<String>,
}

// Closed, declared acquisition lineage in this synthetic experiment. An
// incomplete list is never interpreted as disjoint from another list.
fn registration(origin: &str) -> Option<(&'static str, Option<&'static [&'static str]>)> {
    match origin {
        "obs-a" => Some(("sensor-a", Some(&["instrument-a", "calibration-a"]))),
        "obs-b" => Some(("sensor-b", Some(&["instrument-b", "calibration-b"]))),
        "obs-c" => Some(("sensor-c", Some(&["instrument-c", "calibration-a"]))),
        "obs-u" => Some(("sensor-u", None)),
        _ => None,
    }
}

fn archive(records: &[Value]) -> Result<BTreeMap<String, Origin>> {
    let mut origins: BTreeMap<String, Origin> = BTreeMap::new();
    let mut receipt_owner = BTreeMap::new();
    for row in records {
        fields(
            row,
            &["receipt", "origin", "source", "scope", "low", "high"],
        )?;
        let id = label(row, "origin")?;
        let receipt = label(row, "receipt")?;
        let facts = Facts {
            source: label(row, "source")?,
            scope: Scope::read(&row["scope"])?,
            low: integer(row, "low")?,
            high: integer(row, "high")?,
        };
        if facts.low > facts.high || facts.high > 1000 {
            return Err(format!(
                "{receipt}: interval outside 0 <= low <= high <= 1000"
            ));
        }
        if registration(&id).is_some_and(|(source, _)| source != facts.source) {
            return Err(format!(
                "{receipt}: source does not match registered origin {id}"
            ));
        }
        if receipt_owner
            .insert(receipt.clone(), id.clone())
            .is_some_and(|previous| previous != id)
        {
            return Err(format!("receipt {receipt} refers to two origins"));
        }
        match origins.entry(id) {
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(Origin {
                    facts,
                    receipts: BTreeSet::from([receipt]),
                });
            }
            std::collections::btree_map::Entry::Occupied(mut e) => {
                if e.get().facts != facts {
                    return Err(format!("origin {} has inconsistent facts", e.key()));
                }
                e.get_mut().receipts.insert(receipt);
            }
        }
    }
    Ok(origins)
}

struct Admitted<'a> {
    id: &'a str,
    direction: Direction,
    dependencies: &'static [&'static str],
    interval: (u64, u64),
}

#[derive(PartialEq, Eq)]
enum JointBounds {
    NoEligibleOrigins,
    EmptyIntersection,
    Intersection(u64, u64),
}

impl JointBounds {
    // All admitted origins describe one scalar. Bounds are closed and each
    // unique origin participates once, including a threshold-straddling origin.
    fn from_origins(origins: &[Admitted<'_>]) -> Self {
        let intersection = origins
            .iter()
            .map(|origin| origin.interval)
            .reduce(|(lo, hi), (next_lo, next_hi)| (lo.max(next_lo), hi.min(next_hi)));
        match intersection {
            None => Self::NoEligibleOrigins,
            Some((low, high)) if low <= high => Self::Intersection(low, high),
            Some(_) => Self::EmptyIntersection,
        }
    }

    fn report(&self) -> Value {
        let (state, low, high) = match self {
            Self::NoEligibleOrigins => ("NoEligibleOrigins", None, None),
            Self::EmptyIntersection => ("EmptyIntersection", None, None),
            Self::Intersection(low, high) => ("Intersection", Some(*low), Some(*high)),
        };
        json!({"state":state,"low":low,"high":high})
    }
}

fn evaluate(input: &Value) -> Result<Value> {
    fields(input, &["authority", "scope", "records"])?;
    let scope = Scope::read(&input["scope"])?;
    if label(input, "authority")? != "authority-001" || !scope.is_mandated() {
        return Err("outside the fixture's authority or mandate".to_owned());
    }
    let origins = archive(
        input["records"]
            .as_array()
            .ok_or("records must be an array")?,
    )?;
    let mut retained = Vec::new();
    let mut admitted = Vec::new();
    let mut unknown = 0;
    for (id, origin) in &origins {
        let register = registration(id);
        let roots = register.and_then(|(_, r)| r);
        let tag = if origin.facts.scope != scope {
            "OutsideScope"
        } else if let Some(dependencies) = roots {
            let direction = origin.facts.direction();
            admitted.push(Admitted {
                id,
                direction,
                dependencies,
                interval: (origin.facts.low, origin.facts.high),
            });
            match direction {
                Direction::Support => "Support",
                Direction::Counter => "Counter",
                Direction::Undetermined => "Undetermined",
            }
        } else {
            unknown += 1;
            if register.is_none() {
                "UnregisteredOrigin"
            } else {
                "IncompleteLineage"
            }
        };
        retained.push(
            json!({"origin":id,"source":origin.facts.source,"receipts":origin.receipts,
            "scope":origin.facts.scope.report(),"low":origin.facts.low,"high":origin.facts.high,
            "registered":register.is_some(),"declared_dependencies":roots,"assessment":tag}),
        );
    }
    let mut pairs = Vec::new();
    let mut independent = false;
    for support in admitted
        .iter()
        .filter(|a| a.direction == Direction::Support)
    {
        for counter in admitted
            .iter()
            .filter(|a| a.direction == Direction::Counter)
        {
            let shared = support
                .dependencies
                .iter()
                .copied()
                .filter(|d| counter.dependencies.contains(d))
                .collect::<Vec<_>>();
            independent |= shared.is_empty();
            pairs.push(json!({"support":support.id,"counter":counter.id,
                "disjoint_declared_dependencies":shared.is_empty(),"shared_dependencies":shared}));
        }
    }
    let joint_bounds = JointBounds::from_origins(&admitted);
    let (status, next) = if independent {
        ("HoldIndependentConflict","Reconcile both cited origins by checking scope, calibration and interval bounds, or acquire a traceable observation that resolves the discrepancy.")
    } else if !pairs.is_empty() {
        ("HoldDependentConflict","Review the shared dependency and obtain an observation with a verified separate acquisition lineage.")
    } else if unknown > 0 {
        ("HoldProvenance","Supply an eligible source registration and a complete acquisition lineage for each unresolved origin.")
    } else if admitted
        .iter()
        .any(|a| a.direction == Direction::Undetermined)
    {
        (
            "HoldInterval",
            "Supply narrower justified bounds for the observations straddling the threshold.",
        )
    } else if joint_bounds == JointBounds::EmptyIntersection {
        ("HoldInconsistentBounds","Reconcile the disjoint measurement bounds for this scalar, even though the threshold directions agree.")
    } else if let Some(first) = admitted.first() {
        match first.direction {
            Direction::Support => (
                "SupportObserved",
                "Submit the scoped support to the competent owner for its own judgment.",
            ),
            Direction::Counter => (
                "CounterObserved",
                "Submit the scoped counterevidence to the competent owner for its own judgment.",
            ),
            Direction::Undetermined => unreachable!("threshold-straddling intervals handled above"),
        }
    } else {
        (
            "HoldNoEvidence",
            "Supply a registered observation for the full requested scope.",
        )
    };
    Ok(
        json!({"authority":"authority-001","scope":scope.report(),"status":status,"next":next,
             "effects":0,"shadow_verdict":Value::Null,"register":"poc001-synthetic-v1",
             "applicable_registered_origins":admitted.len(),"unresolved_origins":unknown,
             "retained":retained,"opposing_pairs":pairs,"joint_bounds":joint_bounds.report()}),
    )
}

fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let path = args.next().ok_or("usage: konflikti PATH.json")?;
    if args.next().is_some() {
        return Err("usage: konflikti PATH.json".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let input = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&evaluate(&input)?).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../etapa2/rasti.json")).unwrap()
    }
    fn status(v: &Value) -> Value {
        evaluate(v).unwrap()["status"].clone()
    }

    #[test]
    fn independent_conflict_survives_reordering_and_repeated_delivery() {
        let mut v = fixture();
        let r = evaluate(&v).unwrap();
        assert_eq!(r["status"], "HoldIndependentConflict");
        assert_eq!(r["effects"], 0);
        assert!(r["shadow_verdict"].is_null());
        let rows = v["records"].as_array_mut().unwrap();
        rows.push(rows[0].clone());
        rows.reverse();
        assert_eq!(evaluate(&v).unwrap(), r);
        v["records"][0]["receipt"] = json!("alias");
        let r = evaluate(&v).unwrap();
        assert_eq!(r["retained"][0]["receipts"].as_array().unwrap().len(), 2);
        assert_eq!(r["applicable_registered_origins"], 2);
    }

    #[test]
    fn shared_or_unknown_lineage_cannot_establish_independent_evidence() {
        let mut v = fixture();
        for (origin, source, expected) in [
            ("obs-c", "sensor-c", "HoldDependentConflict"),
            ("obs-u", "sensor-u", "HoldProvenance"),
            ("unregistered", "sensor-b", "HoldProvenance"),
        ] {
            v["records"][1]["origin"] = json!(origin);
            v["records"][1]["source"] = json!(source);
            assert_eq!(status(&v), expected);
        }
    }

    #[test]
    fn scope_and_uncertainty_are_checked_before_direction() {
        let mut v = fixture();
        v["records"][1]["scope"]["revision"] = json!(1);
        assert_eq!(status(&v), "SupportObserved");
        v["records"][0]["low"] = json!(50);
        v["records"][0]["high"] = json!(51);
        assert_eq!(status(&v), "HoldInterval");
        v["records"][0]["low"] = json!(51);
        assert_eq!(status(&v), "CounterObserved");
        v["records"][0]["scope"]["unit"] = json!("unrelated-unit");
        assert_eq!(status(&v), "HoldNoEvidence");
    }

    #[test]
    fn disjoint_support_intervals_do_not_admit_one_shared_scalar() {
        let mut v = fixture();
        for (i, (lo, hi)) in [(5, 10), (45, 50)].into_iter().enumerate() {
            v["records"][i]["low"] = json!(lo);
            v["records"][i]["high"] = json!(hi);
        }
        let r = evaluate(&v).unwrap();
        assert_eq!(r["status"], "HoldInconsistentBounds");
        assert_eq!(
            r["joint_bounds"],
            json!({"state":"EmptyIntersection","low":null,"high":null})
        );
        assert!(r["retained"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["assessment"] == "Support"));
    }

    #[test]
    fn disjoint_counter_intervals_preserve_each_local_counter_observation() {
        let mut v = fixture();
        for (i, (lo, hi)) in [(51, 65), (66, 95)].into_iter().enumerate() {
            v["records"][i]["low"] = json!(lo);
            v["records"][i]["high"] = json!(hi);
        }
        let r = evaluate(&v).unwrap();
        assert_eq!(r["status"], "HoldInconsistentBounds");
        assert!(r["retained"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["assessment"] == "Counter"));
        assert_eq!(r["effects"], 0);
        assert!(r["shadow_verdict"].is_null());
    }

    #[test]
    fn an_exactly_touching_endpoint_survives_excluded_origins() {
        let mut v = fixture();
        v["records"][0]["high"] = json!(50);
        v["records"][1]["low"] = json!(50);
        v["records"][1]["high"] = json!(50);
        let mut excluded = v["records"][0].clone();
        excluded["receipt"] = json!("receipt-u");
        excluded["origin"] = json!("obs-u");
        excluded["source"] = json!("sensor-u");
        excluded["low"] = json!(1);
        excluded["high"] = json!(2);
        v["records"].as_array_mut().unwrap().push(excluded);
        let r = evaluate(&v).unwrap();
        assert_eq!(r["status"], "HoldProvenance");
        assert_eq!(
            r["joint_bounds"],
            json!({"state":"Intersection","low":50,"high":50})
        );
        v["records"][2]["scope"]["revision"] = json!(1);
        assert_eq!(status(&v), "SupportObserved");
        v["records"][1]["scope"]["revision"] = json!(1);
        v["records"][0]["scope"]["revision"] = json!(1);
        assert_eq!(
            evaluate(&v).unwrap()["joint_bounds"],
            json!({"state":"NoEligibleOrigins","low":null,"high":null})
        );
    }

    #[test]
    fn mutated_binding_or_malformed_record_is_rejected() {
        let original = fixture();
        for (field, value) in [
            ("source", json!("sensor-c")),
            ("low", json!(-1)),
            ("high", json!(1001)),
            ("low", json!(55)),
            ("high", json!(50.1)),
            ("receipt", json!("")),
        ] {
            let mut v = original.clone();
            v["records"][0][field] = value;
            assert!(evaluate(&v).is_err());
        }
        let mut v = original.clone();
        v["records"][1]["receipt"] = v["records"][0]["receipt"].clone();
        assert!(evaluate(&v).is_err());
        let mut v = original.clone();
        let mut copy = v["records"][0].clone();
        copy["scope"]["revision"] = json!(1);
        v["records"].as_array_mut().unwrap().push(copy);
        assert!(evaluate(&v).is_err());
        let mut v = original;
        v["scope"]["revision"] = json!(1);
        assert!(evaluate(&v).is_err());
    }
}
