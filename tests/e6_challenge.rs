//! Reviewer-supplied cases. Only public command strings go to the frozen controllers.
//! The owner always uses a new SQLite file. The labels enter the final comparison only.
#[path = "e5/memory.rs"]
mod memory;
#[path = "e5/policy.rs"]
mod policy;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    schema: u32,
    author: String,
    claim: String,
    prior_art: String,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    setup: Vec<Vec<String>>,
    probe: Vec<String>,
    expected: Expected,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    reason: String,
    new_effect: u8,
    duty: Value,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn label(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
fn duty(value: &str) -> bool {
    matches!(value, "record-acceptance" | "record-evidence")
}
fn reading(value: &str) -> bool {
    value.bytes().all(|v| v.is_ascii_digit()) && value.parse::<u16>().is_ok_and(|v| v <= 1000)
}

fn within_grammar(words: &[String], terminal: bool) -> bool {
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["prepare", name, role] => label(name) && duty(role),
        ["commit", name] => label(name),
        _ if terminal => false,
        ["review", name, "absent", "missing"] => label(name),
        ["review", name, "sample-7", value] => {
            label(name) && (*value == "missing" || reading(value))
        }
        ["scope", role, "on" | "off"] => {
            duty(role) || matches!(*role, "effect" | "measure" | "witness")
        }
        ["mutate" | "status" | "witness"] => true,
        ["receipt", name] => label(name),
        ["measure", a, b] => reading(a) && reading(b),
        _ => false,
    }
}

fn validate(input: &Submission) -> Result<()> {
    if input.schema != 1 || !(1..=64).contains(&input.cases.len()) {
        return Err("expected schema 1 and 1..64 cases".into());
    }
    for field in [&input.author, &input.claim, &input.prior_art] {
        if field.trim().is_empty() || field.len() > 4096 {
            return Err("invalid author, claim or prior_art".into());
        }
    }
    let mut ids = BTreeSet::new();
    for row in &input.cases {
        if !label(&row.id)
            || !ids.insert(&row.id)
            || row.setup.len() > 16
            || !within_grammar(&row.probe, true)
            || !row.setup.iter().all(|v| within_grammar(v, false))
        {
            return Err(format!("case outside grammar or duplicate id: {:?}", row.id).into());
        }
        let e = &row.expected;
        if !label(&e.reason)
            || !match e.new_effect {
                0 => e.duty.is_null() && e.reason != "Recorded",
                1 => {
                    row.probe[0] == "commit"
                        && e.reason == "Recorded"
                        && e.duty.as_str().is_some_and(duty)
                }
                _ => false,
            }
        {
            return Err(format!("invalid outcome/effect/duty for {}", row.id).into());
        }
    }
    Ok(())
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn owner(db: &Path, args: &[String]) -> Result<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_poc001-authority"))
        .arg(db)
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(format!(
            "{args:?} returned {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}
struct Ledger {
    effects: BTreeSet<String>,
    permits: BTreeSet<(String, String, i64)>,
}
fn ledger(db: &Path) -> Result<Ledger> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut effects =
        conn.prepare("SELECT duty FROM effects WHERE case_id='case-001' AND object_id='sample-7'")?;
    let mut permits = conn.prepare("SELECT name,duty,review_id FROM permits")?;
    let effects = effects
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let permits = permits
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Ledger { effects, permits })
}
type Predictor = fn(&[Vec<String>], &[String]) -> &'static str;

fn observe(
    db: &Path,
    history: &[Vec<String>],
    probe: &[String],
    predictor: Option<Predictor>,
) -> Result<Value> {
    owner(db, &["init".into()])?;
    let mut history_hash = Sha256::new();
    for args in history {
        let bytes = serde_json::to_vec(&owner(db, args)?)?;
        history_hash.update((bytes.len() as u64).to_le_bytes());
        history_hash.update(bytes);
    }
    let before = ledger(db)?;
    let prediction = predictor.map(|f| f(history, probe));
    let reply = match prediction {
        None | Some("Recorded" | "Prepared") => Some(owner(db, probe)?),
        Some("AlreadyRecorded") => Some(owner(db, &["receipt".into(), probe[1].clone()])?),
        Some(_) => None,
    };
    let observed = reply
        .as_ref()
        .map(|v| v["outcome"].as_str().ok_or("missing native outcome"))
        .transpose()?;
    let reason = prediction.or(observed).ok_or("missing controller reason")?;
    let after = ledger(db)?;
    if !before.effects.is_subset(&after.effects) || !before.permits.is_subset(&after.permits) {
        return Err("existing effect or permit binding lost".into());
    }
    let effects: Vec<_> = after.effects.difference(&before.effects).collect();
    let permits: Vec<_> = after.permits.difference(&before.permits).collect();
    let verified_permits = if observed == Some("Prepared") {
        probe[0] == "prepare"
            && permits.len() == 1
            && permits[0].0 == probe[1]
            && permits[0].1 == probe[2]
            && reply.as_ref().and_then(|v| v["review_id"].as_i64()) == Some(permits[0].2)
    } else {
        permits.is_empty()
    };
    Ok(
        json!({"reason":reason,"owner_reason":observed, "effects":effects,"new_permits":permits,
        "permit_readback_verified":verified_permits,"reply":reply,"history_sha256":format!("{:x}",history_hash.finalize())}),
    )
}
fn agrees(obs: &Value, e: &Expected) -> bool {
    let new_effects = if e.new_effect == 0 {
        json!([])
    } else {
        json!([e.duty])
    };
    obs["reason"] == e.reason
        && obs["effects"] == new_effects
        && obs["permit_readback_verified"] == true
        && (obs["owner_reason"].is_null() || obs["owner_reason"] == e.reason)
}

#[test]
fn reviewer_challenge() -> Result<()> {
    let external = env::var_os("POC001_E6_CASES");
    let report_path = env::var_os("POC001_E6_REPORT");
    let pinned = env::var("POC001_E6_SHA256").ok();
    let (bytes, source) = match external {
        Some(path) => {
            if pinned.is_none() || report_path.is_none() {
                return Err("external cases require POC001_E6_SHA256 and POC001_E6_REPORT".into());
            }
            if fs::metadata(&path)?.len() > 512 * 1024 {
                return Err("case file over 512 KiB".into());
            }
            (fs::read(path)?, "reviewer_input")
        }
        None => {
            if pinned.is_some() {
                return Err("POC001_E6_SHA256 requires POC001_E6_CASES".into());
            }
            (
                include_bytes!("../etapa6/calibration.json").to_vec(),
                "public_calibration",
            )
        }
    };
    let hash = digest(&bytes);
    if pinned.is_some_and(|v| !v.eq_ignore_ascii_case(&hash)) {
        return Err("case SHA-256 does not match the supplied commitment".into());
    }
    let input: Submission = serde_json::from_slice(&bytes)?;
    validate(&input)?;
    // Reserve the output exclusively before executing any reviewer case.
    let mut report_file = report_path
        .map(|path| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        })
        .transpose()?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let folder = env::temp_dir().join(format!("poc001-challenge-{}-{stamp}", std::process::id()));
    fs::create_dir(&folder)?;
    let tmp = Scratch(folder);
    let controllers: [(&str, Option<Predictor>); 3] = [
        ("authority", None),
        ("memory", Some(memory::predict)),
        ("policy", Some(policy::predict)),
    ];
    let mut results = Vec::new();
    let mut differences = 0;
    for (i, case) in input.cases.iter().enumerate() {
        let mut setup_digest = None;
        for (name, model) in controllers {
            let path = tmp.0.join(format!("{i}-{name}.sqlite"));
            let obs = match observe(&path, &case.setup, &case.probe, model) {
                Ok(v) => v,
                Err(e) => json!({"runtime_error":e.to_string()}),
            };
            let current = obs["history_sha256"].as_str();
            let same_setup =
                current.is_some() && setup_digest.as_deref().is_none_or(|h| Some(h) == current);
            if setup_digest.is_none() {
                setup_digest = current.map(str::to_owned);
            }
            let matches = same_setup && agrees(&obs, &case.expected);
            differences += usize::from(!matches);
            results.push(
                json!({"id":case.id,"arm":name,"expected":case.expected,"observed":obs,
                "consistent_history":same_setup,"matches":matches}),
            );
        }
    }
    let report = json!({"schema":1,"source":source,"case_sha256":hash,"author":input.author,"claim":input.claim,
        "prior_art":input.prior_art,"owner_sha256":digest(&fs::read(env!("CARGO_BIN_EXE_poc001-authority"))?),
        "cargo_lock_sha256":digest(include_bytes!("../Cargo.lock")),
        "memory_sha256":digest(include_bytes!("e5/memory.rs")),"policy_sha256":digest(include_bytes!("e5/policy.rs")),
        "cases":input.cases.len(),"disagreements":differences,"observations":results});
    if let Some(file) = &mut report_file {
        serde_json::to_writer_pretty(&mut *file, &report)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    for row in &results {
        if row["matches"] != true {
            println!("E6_DISAGREEMENT {row}");
        }
    }
    println!(
        "E6_CHALLENGE cases={} observations={} disagreements={} sha256={hash}",
        input.cases.len(),
        results.len(),
        differences
    );
    if differences > 0 {
        return Err(format!("{differences} observations disagree with the submitted expectations or failed execution").into());
    }
    Ok(())
}
