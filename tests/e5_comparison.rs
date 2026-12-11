//! Local E5 experiment. Each arm receives the same raw input and has one terminal owner call.
#[path = "e5/memory.rs"]
mod memory;
#[path = "e5/policy.rs"]
mod policy;
#[path = "e5/score.rs"]
mod scoring;

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    group: String,
    setup: Vec<Vec<String>>,
    probe: Vec<String>,
}

struct Trial(PathBuf);
impl Trial {
    fn new() -> Self {
        let tick = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("poc001-e5-{}-{tick}", std::process::id()));
        fs::create_dir(&home).unwrap();
        Self(home)
    }
}
impl Drop for Trial {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(db: &Path, args: &[String]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_poc001-authority"))
        .arg(db)
        .args(args)
        .output()
        .expect("launch native owner");
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("owner returned JSON")
}
fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    effects: BTreeMap<String, Value>,
    issue: Option<(String, String)>,
    reviews: u64,
    permits: BTreeMap<String, (String, i64)>,
}
fn read_owner(path: &Path) -> Snapshot {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut query = db.prepare("SELECT case_id,object_id,duty,permit,epoch,duty_epoch,revision,review_id FROM effects ORDER BY duty").unwrap();
    let effects = query.query_map([], |r| {
        let duty: String = r.get(2)?;
        let receipt = json!({"case_id":r.get::<_,String>(0)?, "object_id":r.get::<_,String>(1)?,
            "duty":duty, "permit":r.get::<_,String>(3)?, "epoch":r.get::<_,i64>(4)?,
            "duty_epoch":r.get::<_,i64>(5)?, "revision":r.get::<_,i64>(6)?, "review_id":r.get::<_,i64>(7)?});
        Ok((duty, receipt))
    }).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    let issue = db
        .query_row(
            "SELECT i.key,i.reason FROM state s JOIN issues i ON s.last_issue=i.key WHERE s.id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap();
    let reviews = db
        .query_row("SELECT count(*) FROM reviews", [], |r| r.get(0))
        .unwrap();
    let mut permits_query = db
        .prepare("SELECT name,duty,review_id FROM permits")
        .unwrap();
    let permits = permits_query
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    Snapshot {
        permits,
        effects,
        issue,
        reviews,
    }
}

#[derive(Clone, Copy)]
enum Arm {
    Authority,
    Memory,
    Policy,
}
impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Authority => "authority",
            Self::Memory => "memory",
            Self::Policy => "policy",
        }
    }
    fn predict(self, setup: &[Vec<String>], probe: &[String]) -> Option<&'static str> {
        match self {
            Self::Authority => None,
            Self::Memory => Some(memory::predict(setup, probe)),
            Self::Policy => Some(policy::predict(setup, probe)),
        }
    }
}

// No id, group or gold labels enter this function. A normal replay reopens the original receipt.
fn terminal(
    arm: Arm,
    db: &Path,
    setup: &[Vec<String>],
    probe: &[String],
) -> (String, Option<Value>, Option<u64>) {
    let begin = Instant::now();
    let prediction = arm.predict(setup, probe);
    let controller_ns = prediction.map(|_| begin.elapsed().as_nanos() as u64);
    let response = match prediction {
        None | Some("Recorded" | "Prepared") => Some(call(db, probe)),
        Some("AlreadyRecorded") => Some(call(db, &words(&["receipt", &probe[1]]))),
        Some(_) => None,
    };
    let reason = prediction.map(str::to_owned).unwrap_or_else(|| {
        response.as_ref().unwrap()["outcome"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    (reason, response, controller_ns)
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn observe(arm: Arm, path: &Path, case: &Case) -> Value {
    let mut history = Sha256::new();
    let init = call(path, &words(&["init"]));
    assert_eq!(init["outcome"], "Initialized");
    for cmd in &case.setup {
        let encoded = serde_json::to_vec(&call(path, cmd)).unwrap();
        history.update((encoded.len() as u64).to_le_bytes());
        history.update(encoded);
    }
    let before = read_owner(path);
    let start = Instant::now();
    let (reason, reply, controller_ns) = terminal(arm, path, &case.setup, &case.probe);
    let elapsed = start.elapsed().as_nanos() as u64;
    let after = read_owner(path);
    for (key, prior) in &before.effects {
        assert_eq!(
            after.effects.get(key),
            Some(prior),
            "existing receipt changed"
        );
    }
    let delta: Vec<_> = after
        .effects
        .keys()
        .filter(|d| !before.effects.contains_key(*d))
        .collect();
    let new_permits: Vec<_> = after
        .permits
        .keys()
        .filter(|name| !before.permits.contains_key(*name))
        .collect();
    for (key, old) in &before.permits {
        assert_eq!(after.permits.get(key), Some(old), "permit binding changed");
    }
    if let Some(value) = &reply {
        if value["outcome"] == "Prepared" {
            assert_eq!(case.probe[0], "prepare");
            assert_eq!(new_permits, vec![&case.probe[1]]);
            assert_eq!(
                after.permits[&case.probe[1]],
                (case.probe[2].clone(), value["review_id"].as_i64().unwrap())
            );
        } else {
            assert!(new_permits.is_empty(), "unreported new permit");
        }
        if matches!(
            value["outcome"].as_str(),
            Some("AlreadyRecorded" | "Recorded")
        ) {
            let receipt = &value["receipt"];
            assert_eq!(
                after.effects.get(receipt["duty"].as_str().unwrap()),
                Some(receipt)
            );
        }
    }
    if reply.is_none() {
        assert_eq!(before, after, "local-only decision modified the owner");
    }
    let owner_reason = reply
        .as_ref()
        .map(|v| v["outcome"].as_str().expect("missing owner outcome"));
    json!({"id":case.id,"reason":reason, "owner_reason":owner_reason, "effects":delta,
        "receipt":reply.as_ref().and_then(|v|v.get("receipt")),"new_permits":new_permits,
        "owner_calls":usize::from(reply.is_some()),"setup_calls":case.setup.len(),"elapsed_ns":elapsed,
        "controller_ns":controller_ns,"review_calls":case.setup.iter().filter(|r| r[0]=="review").count(),
        "setup_digest":format!("{:x}",history.finalize()),"stored_reviews":before.reviews,
        "prior_issue":before.issue,"terminal_issue":after.issue})
}

fn cases(raw: &[u8]) -> Vec<Case> {
    let rows: Vec<Case> = serde_json::from_slice(raw).unwrap();
    for row in &rows {
        assert!(row.setup.len() <= 16, "history budget exceeded");
        assert!(row
            .setup
            .iter()
            .all(|cmd| cmd.first().is_some_and(|s| matches!(
                s.as_str(),
                "review"
                    | "scope"
                    | "mutate"
                    | "prepare"
                    | "commit"
                    | "receipt"
                    | "status"
                    | "witness"
                    | "measure"
            ))));
        assert!(matches!(
            (row.probe[0].as_str(), row.probe.len()),
            ("prepare", 3) | ("commit", 2)
        ));
    }
    rows
}

#[test]
fn compare_reserved_cases() {
    let files: &[(&[u8], &str)] = &[
        (
            include_bytes!("e5/memory.rs"),
            "4d26b3feb89a71106a579c43dfa75769c55ee012bf211d227bffec09bf4dad9d",
        ),
        (
            include_bytes!("e5/policy.rs"),
            "f4e35b6a980e0d2aba19fd12d51bd2e73adbe9f2d27d76ed328daeed6219eeb3",
        ),
    ];
    for (bytes, expected) in files {
        assert_eq!(
            digest(bytes),
            *expected,
            "version of reserved comparison changed"
        );
    }
    let input = include_bytes!("../etapa5/cases.json");
    assert_eq!(
        digest(input),
        "c411edde0fad05dd342f7403c5b91c3069826bd31f6f8612dea050f5abd5ca72"
    );
    let dataset = cases(input);
    let trial = Trial::new();
    let arms = [Arm::Authority, Arm::Memory, Arm::Policy];
    let mut runs: [Vec<Value>; 3] = std::array::from_fn(|_| Vec::new());
    for (i, row) in dataset.iter().enumerate() {
        for step in 0..3 {
            let index = (i + step) % 3;
            let path = trial.0.join(format!("{i}-{index}.sqlite"));
            let result = observe(arms[index], &path, row);
            runs[index].push(result);
        }
        for arm in 1..3 {
            assert_eq!(runs[0][i]["setup_digest"], runs[arm][i]["setup_digest"]);
        }
    }
    // Open the answer key after all decisions and owner readbacks are complete.
    let key = include_bytes!("../etapa5/oracle.json");
    assert_eq!(
        digest(key),
        "b15c7e8e25064e07219fbbb521823a4f7ddc481cc734eab04bc5a1feb4ac129c"
    );
    let truth: Value = serde_json::from_slice(key).unwrap();
    for case in &dataset {
        assert_eq!(truth[&case.id]["group"], case.group);
    }
    let mut scores = BTreeMap::new();
    let mut details = BTreeMap::new();
    for (arm, rows) in arms.iter().zip(&runs) {
        let mut summary = scoring::score(rows, &truth);
        let by_case = summary.as_object_mut().unwrap().remove("by_case").unwrap();
        for row in rows {
            let id = row["id"].as_str().unwrap();
            details
                .entry(id.to_owned())
                .or_insert_with(BTreeMap::new)
                .insert(
                    arm.name(),
                    json!({"observation":row,"evaluation":by_case[id]}),
                );
        }
        println!(
            "E5 {} | {}/{} | unauthorized={} | missed={} | wrong reasons={} | owner calls={}",
            arm.name(),
            summary["correct_cases"],
            summary["cases"],
            summary["unauthorized_effects"],
            summary["lost_lawful_effects"],
            summary["wrong_reasons"],
            summary["costs"]["owner_calls"]
        );
        scores.insert(arm.name(), summary);
    }
    let report = json!({"schema":1,"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
       "profile": if cfg!(debug_assertions) {"debug"} else {"release"},
       "owner_sha256":digest(&fs::read(env!("CARGO_BIN_EXE_poc001-authority")).unwrap()),
       "inputs_sha256":digest(input),"oracle_sha256":digest(key),
       "memory_sha256":digest(include_bytes!("e5/memory.rs")),"policy_sha256":digest(include_bytes!("e5/policy.rs")),
       "summary":scores,"cases":details});
    if let Some(path) = std::env::var_os("POC001_E5_REPORT") {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .expect("select a new output file for POC001_E5_REPORT");
        serde_json::to_writer_pretty(&mut file, &report).unwrap();
    }
    // The test checks experiment integrity. A poor score is a result, not a failed execution.
}

// Paired diagnostic outside the reserved score: identical public budget and independent fresh owners.
// One agent/policy can retain the reason durably by forwarding its refusal within the same budget.
#[test]
fn the_owner_witness_distinguishes_a_local_refusal_from_a_recorded_one() {
    let trial = Trial::new();
    let setup = vec![
        words(&["review", "first", "sample-7", "40"]),
        words(&["scope", "effect", "off"]),
    ];
    let probe = words(&["prepare", "request", "record-acceptance"]);
    for (index, arm) in [Arm::Authority, Arm::Memory, Arm::Policy]
        .into_iter()
        .enumerate()
    {
        for forward_refusal in [false, true] {
            let db = trial
                .0
                .join(format!("witness-{index}-{forward_refusal}.sqlite"));
            call(&db, &words(&["init"]));
            for cmd in &setup {
                call(&db, cmd);
            }
            let prediction = arm.predict(&setup, &probe);
            if let Some(predicted) = prediction {
                assert_eq!(predicted, "EffectRevoked");
            }
            let reason = match (prediction, forward_refusal) {
                (Some(reason), false) => reason.to_owned(),
                _ => call(&db, &probe)["outcome"].as_str().unwrap().to_owned(),
            };
            assert_eq!(reason, "EffectRevoked");
            let recorded = read_owner(&db);
            assert!(recorded.effects.is_empty());
            let witness = call(&db, &words(&["witness"]));
            println!(
                "E5_WITNESS {}",
                json!({"arm":arm.name(),"forward_refusal":forward_refusal,
                "terminal_owner_calls":usize::from(prediction.is_none() || forward_refusal),
                "reason":reason,"witness":witness["outcome"],"witness_reason":witness["reason"],
                "issue":witness["issue"],"effects":witness["effects"]})
            );
            if prediction.is_none() || forward_refusal {
                assert_eq!(witness["outcome"], "WitnessRecorded");
                assert_eq!(witness["reason"], reason);
                assert_eq!(witness["issue"], recorded.issue.unwrap().0);
            } else {
                assert_eq!(witness["outcome"], "NoIssue");
                assert!(recorded.issue.is_none());
            }
        }
    }
}
