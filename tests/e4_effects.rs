use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const ACCEPT: &str = "record-acceptance";
const EVIDENCE: &str = "record-evidence";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Trial {
    dir: PathBuf,
    db: PathBuf,
}

impl Trial {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "poc001-e4-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let t = Self {
            db: dir.join("owner.sqlite"),
            dir,
        };
        t.expect(&["init"], "Initialized");
        t.expect(&["review", "first-delivery", "sample-7", "40"], "Supported");
        t
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_poc001-authority"));
        cmd.arg(&self.db).args(args).stdin(Stdio::null());
        cmd
    }

    fn expect(&self, args: &[&str], expected: &str) -> Value {
        let value = decoded(self.cmd(args).output().unwrap());
        assert_eq!(value["outcome"], expected, "{args:?} {value}");
        value
    }

    fn prepare_both(&self) {
        self.expect(&["scope", EVIDENCE, "on"], "ScopeChanged");
        self.expect(&["prepare", "A"], "Prepared");
        self.expect(&["prepare", "B", EVIDENCE], "Prepared");
    }

    fn count(&self) -> usize {
        Connection::open(&self.db)
            .unwrap()
            .query_row("SELECT count(*) FROM effects", [], |row| row.get(0))
            .unwrap()
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn decoded(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn validate_receipt(receipt: &Value, duty: &str, original_permit: &str) {
    assert_eq!(receipt["case_id"], "case-001");
    assert_eq!(receipt["object_id"], "sample-7");
    assert_eq!(receipt["duty"], duty);
    assert_eq!(receipt["permit"], original_permit);
    assert_eq!(receipt["review_id"], 1);
    for key in ["epoch", "revision", "duty_epoch"] {
        assert!(receipt[key].as_i64().is_some(), "missing {key}: {receipt}");
    }
}

#[test]
fn two_one_or_zero_effects_and_persistent_reasons_follow_each_mandate() {
    let mut matrix = Vec::new();
    for (active_a, active_b) in [(true, true), (true, false), (false, true), (false, false)] {
        let t = Trial::new();
        t.prepare_both();
        for (duty, active) in [(ACCEPT, active_a), (EVIDENCE, active_b)] {
            if !active {
                t.expect(&["scope", duty, "off"], "ScopeChanged");
            }
        }
        let mut outcomes = Vec::new();
        for (ticket, duty, active) in [("B", EVIDENCE, active_b), ("A", ACCEPT, active_a)] {
            if active {
                t.expect(&["receipt", ticket], "Prepared");
                let response = t.expect(&["commit", ticket], "Recorded");
                validate_receipt(&response["receipt"], duty, ticket);
                let reread = t.expect(&["receipt", ticket], "AlreadyRecorded");
                let retry = t.expect(&["commit", ticket], "AlreadyRecorded");
                assert_eq!(reread["receipt"], response["receipt"]);
                assert_eq!(retry["receipt"], response["receipt"]);
                outcomes.push(json!({"duty":duty,"receipt":response["receipt"]}));
            } else {
                t.expect(&["receipt", ticket], "StaleAuthority");
                let denied = t.expect(&["commit", ticket], "StaleAuthority");
                assert_eq!(denied["duty"], duty);
                let issue = denied["issue"].as_str().unwrap();
                let reason: String = Connection::open(&t.db)
                    .unwrap()
                    .query_row("SELECT reason FROM issues WHERE key=?1", [issue], |row| {
                        row.get(0)
                    })
                    .unwrap();
                assert_eq!(reason, "StaleAuthority");
                assert_eq!(
                    t.expect(&["commit", ticket], "StaleAuthority")["issue"],
                    issue
                );
                let witness = t.expect(&["witness"], "WitnessRecorded");
                assert_eq!(witness["issue"], issue);
                outcomes.push(json!({"duty":duty,"issue":issue,"reason":reason}));
            }
        }
        let expected = active_a as usize + active_b as usize;
        assert_eq!(t.count(), expected);
        assert_eq!(t.expect(&["status"], "Status")["effects"], expected);
        matrix.push(json!({"acceptance_on":active_a,"evidence_on":active_b,
            "owner_rows":expected,"decisions":outcomes}));
    }
    println!("E4_MATRIX {}", json!(matrix));
}

#[test]
fn aliases_race_by_semantic_duty_and_never_merge_distinct_effects() {
    let t = Trial::new();
    t.prepare_both();
    t.expect(&["prepare", "alias-A", ACCEPT], "Prepared");
    t.expect(&["prepare", "alias-B", EVIDENCE], "Prepared");
    let owner = Connection::open(&t.db).unwrap();
    owner.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut workers = Vec::new();
    for ticket in ["A", "B", "alias-A", "alias-B"] {
        workers.push((
            ticket,
            t.cmd(&["commit", ticket])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ));
    }
    owner.execute_batch("COMMIT").unwrap();
    let mut new = 0;
    for (ticket, worker) in workers {
        let value = decoded(worker.wait_with_output().unwrap());
        match value["outcome"].as_str().unwrap() {
            "Recorded" => new += 1,
            "AlreadyRecorded" => (),
            other => panic!("unexpected outcome {other}"),
        }
        assert_eq!(
            t.expect(&["receipt", ticket], "AlreadyRecorded")["receipt"],
            value["receipt"]
        );
    }
    assert_eq!((new, t.count()), (2, 2));
    for (ticket, alias, duty) in [("A", "alias-A", ACCEPT), ("B", "alias-B", EVIDENCE)] {
        let receipt = t.expect(&["receipt", ticket], "AlreadyRecorded");
        assert_eq!(
            receipt["receipt"],
            t.expect(&["receipt", alias], "AlreadyRecorded")["receipt"]
        );
        let original: String = owner
            .query_row("SELECT permit FROM effects WHERE duty=?1", [duty], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(original == ticket || original == alias);
        validate_receipt(&receipt["receipt"], duty, &original);
    }
    println!(
        "E4_RACE {}",
        json!({"processes":4,"recorded":new,"replays":2,"effects":t.count()})
    );
}

#[test]
fn prewrite_termination_rollback_and_lost_reply_recover_from_owner() {
    let t = Trial::new();
    t.prepare_both();
    let owner = Connection::open(&t.db).unwrap();
    owner.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut interrupted = t
        .cmd(&["commit", "B"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    interrupted.kill().unwrap();
    interrupted.wait().unwrap();
    owner.execute_batch("COMMIT").unwrap();
    assert_eq!(t.count(), 0);
    t.expect(&["receipt", "B"], "Prepared");

    // Abort after insertion but before the transaction can commit.
    owner
        .execute_batch(
            "CREATE TRIGGER stop_effect AFTER INSERT ON effects
        WHEN NEW.duty='record-evidence' BEGIN SELECT RAISE(ABORT,'E4 interrupted write'); END",
        )
        .unwrap();
    let failed = t.cmd(&["commit", "B"]).output().unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("E4 interrupted write"));
    assert_eq!(t.count(), 0);
    t.expect(&["receipt", "B"], "Prepared");
    owner.execute_batch("DROP TRIGGER stop_effect").unwrap();

    // Close the response channel while the owner lock still blocks the write.
    // The process may report a broken pipe; only the reopened ledger decides.
    owner.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut lost = t
        .cmd(&["commit", "B"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    drop(lost.stdout.take().unwrap());
    owner.execute_batch("COMMIT").unwrap();
    let lost_exit = lost.wait().unwrap().code();
    assert_eq!(t.count(), 1);
    let read = t.expect(&["receipt", "B"], "AlreadyRecorded");
    validate_receipt(&read["receipt"], EVIDENCE, "B");
    assert_eq!(
        t.expect(&["commit", "B"], "AlreadyRecorded")["receipt"],
        read["receipt"]
    );
    t.expect(&["receipt", "A"], "Prepared");
    assert_eq!(t.expect(&["commit", "A"], "Recorded")["effects"], 2);
    println!(
        "E4_RECOVERY {}",
        json!({"killed_before_write":0,"aborted_write":0,
        "lost_reply_effects":1,"remaining_after_retry":"A","final_effects":t.count(),
        "closed_pipe_exit":lost_exit})
    );
}

#[test]
fn mandate_restoration_does_not_reactivate_an_old_permit_or_otherwise_suppress_work() {
    let t = Trial::new();
    let denied = decoded(t.cmd(&["prepare", "ungranted", EVIDENCE]).output().unwrap());
    assert_ne!(denied["outcome"], "Prepared");
    let db = Connection::open(&t.db).unwrap();
    let rows: i64 = db
        .query_row(
            "SELECT count(*) FROM permits WHERE name=?1",
            params!["ungranted"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
    t.prepare_both();
    let conflict = t.expect(&["prepare", "A", EVIDENCE], "PermitConflict");
    assert_eq!(conflict["duty"], ACCEPT);
    assert!(!t
        .cmd(&["prepare", "arbitrary", "unknown-duty"])
        .output()
        .unwrap()
        .status
        .success());
    t.expect(&["scope", EVIDENCE, "off"], "ScopeChanged");
    t.expect(&["scope", EVIDENCE, "on"], "ScopeChanged");
    t.expect(&["commit", "B"], "StaleAuthority");
    t.expect(&["commit", "A"], "Recorded");
    t.expect(&["prepare", "renewed", EVIDENCE], "Prepared");
    t.expect(&["scope", "effect", "off"], "ScopeChanged");
    t.expect(&["scope", "effect", "on"], "ScopeChanged");
    t.expect(&["commit", "renewed"], "StaleAuthority");
    t.expect(&["prepare", "final", EVIDENCE], "Prepared");
    t.expect(&["review", "new-evidence", "sample-7", "41"], "Supported");
    t.expect(&["receipt", "final"], "EvidenceChanged");
    t.expect(&["commit", "final"], "EvidenceChanged");
    t.expect(&["prepare", "current", EVIDENCE], "Prepared");
    t.expect(&["mutate"], "WorldChanged");
    t.expect(&["receipt", "current"], "StaleRevision");
    assert_eq!(
        t.expect(&["commit", "current"], "StaleRevision")["effects"],
        1
    );
}
