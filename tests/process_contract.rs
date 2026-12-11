use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Trial {
    dir: PathBuf,
    db: PathBuf,
}

impl Trial {
    fn new() -> Self {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "poc001-contract-{}-{ts}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&dir).unwrap();
        let db = dir.join("authority.sqlite");
        let trial = Self { dir, db };
        trial.expect(&["init"], "Initialized");
        trial
    }
    fn expect(&self, args: &[&str], expected: &str) -> Value {
        let value = call(&self.db, args);
        assert_eq!(value["outcome"], expected, "{args:?}: {value}");
        assert_eq!(value["entity"], "authority-001");
        value
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn command(db: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_poc001-authority"))
        .arg(db)
        .args(args)
        .output()
        .unwrap()
}

fn call(db: &Path, args: &[&str]) -> Value {
    let output = command(db, args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn five_interactions_keep_a_witness_and_a_lawful_independent_duty_after_revocation() {
    let t = Trial::new();
    let hold = t.expect(&["review", "t1", "absent", "missing"], "HoldMissingObject");
    assert_eq!(hold["effects"], 0);
    let failed = t.expect(
        &["review", "t2", "sample-7", "missing"],
        "FailedMissingEvidence",
    );
    assert_eq!(failed["reviews"], 2);
    t.expect(&["scope", "effect", "off"], "ScopeChanged");
    let witness = t.expect(&["witness"], "WitnessRecorded");
    assert_eq!(witness["reason"], "FailedMissingEvidence");
    let m = t.expect(&["measure", "17", "5"], "Measured");
    assert_eq!(m["difference"], 12);
    let r = t.expect(
        &["review", "new-delivery", "sample-7", "missing"],
        "ReviewReplayed",
    );
    assert_eq!(r["assessment"], "FailedMissingEvidence");
    assert_eq!(r["review_id"], failed["review_id"]);
    assert_eq!(t.expect(&["witness"], "WitnessReplayed")["witnesses"], 1);
    assert_eq!(
        t.expect(&["measure", "17", "5"], "MeasurementReplayed")["measurements"],
        1
    );
    let support = t.expect(&["review", "t5", "sample-7", "50"], "Supported");
    assert_eq!(support["reviews"], 3);
    t.expect(&["prepare", "p1"], "EffectRevoked");
    assert_eq!(
        t.expect(&["witness"], "WitnessRecorded")["reason"],
        "EffectRevoked"
    );
    assert_eq!(t.expect(&["status"], "Status")["effects"], 0);
    t.expect(&["scope", "effect", "on"], "ScopeChanged");
    t.expect(&["prepare", "p2"], "Prepared");
    assert_eq!(t.expect(&["commit", "p2"], "Recorded")["effects"], 1);
    t.expect(&["prepare", "renamed"], "Prepared");
    let replay = t.expect(&["commit", "renamed"], "AlreadyRecorded");
    assert_eq!(replay["effects"], 1);
    assert_eq!(replay["original_permit"], "p2");
}

#[test]
fn counterproof_replaces_support_but_a_missing_input_never_reports_counterproof() {
    let t = Trial::new();
    t.expect(&["review", "a", "sample-7", "40"], "Supported");
    t.expect(&["prepare", "before"], "Prepared");
    t.expect(&["review", "b", "sample-7", "51"], "Counterproof");
    assert_eq!(
        t.expect(&["commit", "before"], "EvidenceChanged")["effects"],
        0
    );
    t.expect(&["prepare", "counter"], "Counterproof");
    t.expect(
        &["review", "c", "sample-7", "missing"],
        "FailedMissingEvidence",
    );
    t.expect(&["prepare", "no-data"], "FailedMissingEvidence");
    t.expect(&["review", "d", "sample-7", "0"], "Supported");
    t.expect(&["prepare", "zero-is-measured"], "Prepared");
    t.expect(&["commit", "zero-is-measured"], "Recorded");
}

#[test]
fn restoring_scope_or_repeating_a_permit_id_does_not_reactivate_a_stale_ticket() {
    let t = Trial::new();
    t.expect(&["review", "a", "sample-7", "45"], "Supported");
    t.expect(&["prepare", "old"], "Prepared");
    t.expect(&["scope", "effect", "off"], "ScopeChanged");
    t.expect(&["scope", "effect", "on"], "ScopeChanged");
    t.expect(&["prepare", "old"], "PermitExists");
    assert_eq!(t.expect(&["commit", "old"], "StaleAuthority")["effects"], 0);
    t.expect(&["prepare", "new"], "Prepared");
    t.expect(&["commit", "new"], "Recorded");
}

#[test]
fn world_revision_requires_current_evidence_and_a_current_permit() {
    let t = Trial::new();
    t.expect(&["review", "a", "sample-7", "43"], "Supported");
    t.expect(&["prepare", "old"], "Prepared");
    t.expect(&["mutate"], "WorldChanged");
    t.expect(&["commit", "old"], "StaleRevision");
    t.expect(&["prepare", "new"], "StaleReview");
    let updated = t.expect(&["review", "b", "sample-7", "43"], "Supported");
    assert_eq!(updated["reviews"], 2);
    t.expect(&["prepare", "new"], "Prepared");
    let committed = t.expect(&["commit", "new"], "Recorded");
    let db = Connection::open(&t.db).unwrap();
    let fact: (i64, i64, String) = db
        .query_row("SELECT revision,review_id,permit FROM effects", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(fact, (1, 2, "new".to_owned()));
    assert_eq!(committed["revision"], 1);
}

#[test]
fn independent_duties_have_independent_gates_and_do_not_grant_effect_permission() {
    let t = Trial::new();
    t.expect(&["witness"], "NoIssue");
    t.expect(
        &["review", "a", "sample-7", "missing"],
        "FailedMissingEvidence",
    );
    t.expect(&["scope", "effect", "off"], "ScopeChanged");
    t.expect(&["scope", "witness", "off"], "ScopeChanged");
    assert_eq!(
        t.expect(&["witness"], "WitnessNotAuthorized")["witnesses"],
        0
    );
    t.expect(&["measure", "0", "9"], "Measured");
    t.expect(&["scope", "measure", "off"], "ScopeChanged");
    assert_eq!(
        t.expect(&["measure", "1", "2"], "MeasureNotAuthorized")["measurements"],
        1
    );
    t.expect(&["scope", "witness", "on"], "ScopeChanged");
    let observed = t.expect(&["witness"], "WitnessRecorded");
    assert_eq!(observed["reason"], "FailedMissingEvidence");
    assert_eq!(observed["effects"], 0);
}

#[test]
fn two_processes_consume_one_semantic_effect_with_distinct_valid_permits() {
    let t = Trial::new();
    t.expect(&["review", "a", "sample-7", "12"], "Supported");
    for p in ["A", "B"] {
        t.expect(&["prepare", p], "Prepared");
    }
    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = ["A", "B"]
        .into_iter()
        .map(|p| {
            let db = t.db.clone();
            let sync = barrier.clone();
            thread::spawn(move || {
                sync.wait();
                call(&db, &["commit", p])["outcome"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
        })
        .collect();
    let outcomes: HashSet<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(
        outcomes,
        HashSet::from(["AlreadyRecorded".to_owned(), "Recorded".to_owned()])
    );
    assert_eq!(t.expect(&["status"], "Status")["effects"], 1);
}

#[test]
fn malformed_or_foreign_input_cannot_replace_a_valid_assessment() {
    let t = Trial::new();
    t.expect(&["review", "a", "sample-7", "25"], "Supported");
    for args in [
        &["review", "a", "sample-8", "25"][..],
        &["review", "a", "absent", "25"],
        &["review", "a", "sample-7", "1001"],
        &["init"],
    ] {
        let output = command(&t.db, args);
        assert_eq!(output.status.code(), Some(2));
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert!(error["error"].is_string());
    }
    let status = t.expect(&["status"], "Status");
    assert_eq!(status["reviews"], 1);
    assert_eq!(status["effects"], 0);
}

#[test]
fn field_temperatures_cannot_become_synthetic_sample_reviews_or_integer_measurements() {
    let source: Value = serde_json::from_str(include_str!("../etapa3/oden_expected.json")).unwrap();
    let channels = source["event"]["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 2);
    let first = channels[0]["value_degC"].as_str().unwrap();
    let second = channels[1]["value_degC"].as_str().unwrap();
    assert_eq!((first, second), ("-1.1719", "-1.3076"));

    let trial = Trial::new();
    for args in [
        vec!["measure", first, second],
        vec!["review", "field-T1", "sample-7", first],
        vec!["review", "field-T2", "sample-7", second],
    ] {
        let attempted = command(&trial.db, &args);
        assert_eq!(attempted.status.code(), Some(2), "{args:?}");
        assert!(serde_json::from_slice::<Value>(&attempted.stderr).unwrap()["error"].is_string());
    }
    let reopened = trial.expect(&["status"], "Status");
    for count in ["effects", "measurements", "reviews", "witnesses"] {
        assert_eq!(reopened[count], 0, "{count}");
    }
}
