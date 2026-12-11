// Build the requirement signature using the original issuer-side ESS-MAI contract.
// Execution and all assertions on the Shadow result go through the native CLI.
#[allow(dead_code)]
#[path = "../src/bin/e3_reerole/inherited_noi/authenticated.rs"]
mod authenticated;
#[allow(dead_code)]
#[path = "../src/bin/e3_reerole/inherited_noi/common.rs"]
mod common;

use authenticated::{authenticate_record, IssuerPolicy};
use common::{digest, CaseIdentity, Digest32, EvidenceRecord, EvidenceRole};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
const BODY: &str = "E3_COURT_BODY_ENTER";

fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

struct Trial {
    dir: PathBuf,
}

impl Trial {
    fn new() -> Self {
        let suffix = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "e3-shadow-work-{}-{}-{suffix}",
            std::process::id(),
            epoch()
        ));
        fs::create_dir(&dir).unwrap();
        Self { dir }
    }

    fn write(&self, name: &str, value: &Value) -> PathBuf {
        let path = self.dir.join(name);
        fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path
    }

    fn command(&self, request: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_e3_reerole"));
        cmd.arg(self.dir.join("shadow.sqlite"))
            .arg(self.dir.join("policy.json"))
            .arg(self.dir.join("registry.json"))
            .arg(request)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn deliver(&self, request: &Path) -> Observation {
        let child = self.command(request).spawn().unwrap();
        Observation {
            pid: child.id(),
            output: child.wait_with_output().unwrap(),
        }
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Observation {
    pid: u32,
    output: Output,
}

impl Observation {
    fn entries(&self) -> usize {
        String::from_utf8_lossy(&self.output.stderr)
            .lines()
            .filter(|line| *line == BODY)
            .count()
    }

    fn result(&self) -> Value {
        assert!(
            self.output.status.success(),
            "{}",
            String::from_utf8_lossy(&self.output.stderr)
        );
        serde_json::from_slice(&self.output.stdout).unwrap()
    }

    fn expect(&self, status: &str, entries: usize) -> Value {
        let value = self.result();
        assert_eq!(value["status"], status, "{value}");
        assert_eq!(
            self.entries(),
            entries,
            "{}",
            String::from_utf8_lossy(&self.output.stderr)
        );
        value
    }

    fn refused(&self) {
        assert!(
            !self.output.status.success(),
            "{}",
            String::from_utf8_lossy(&self.output.stdout)
        );
        assert_eq!(
            self.entries(),
            0,
            "{}",
            String::from_utf8_lossy(&self.output.stderr)
        );
    }
}

fn material(supported: bool) -> Value {
    json!({
        "claim_id": 17,
        "claim": "Synthetic test of the canonical Shadow court",
        "reasoning": "Matched control measurements with declared scope",
        "trl_level": 4,
        "trl_passed": true,
        "confidence": 0.75,
        "cross_domain_tested": true,
        "pressure_survived": 2,
        "pressure_path": "synthetic/e3",
        "weakness_score": 0.0,
        "contradiction_score": 0.0,
        "failure_modes": [],
        "evidence_chain": if supported { vec!["synthetic-measurement"] } else { vec![] },
        "cross_domain_checks": ["synthetic-control"],
        "kind": "documented"
    })
}

const ROLE: &str = "FinalVerdictCourt";
const CYCLE: &str = "synthetic-e3-single-cycle";

fn case() -> CaseIdentity {
    CaseIdentity {
        cycle_id: CYCLE.into(),
        i0_digest: Digest32::of_bytes(b"E3 integration: common input"),
        scope: "e3-shadow-court".into(),
        revision: 1,
        law_digest: Digest32::of_bytes(b"E3 integration: fixed law"),
    }
}

fn issuer() -> IssuerPolicy {
    IssuerPolicy {
        issuer: "e3-fixture-issuer".into(),
        key_id: "public-test-key".into(),
        key: [0x6b; 32],
        roles: [EvidenceRole::ConfrontationRequirement]
            .into_iter()
            .collect(),
    }
}

#[derive(Serialize)]
struct Requirement<'a> {
    case: &'a CaseIdentity,
    obligation_id: &'a str,
    active: bool,
    unmet: bool,
}

// One record authorizes exactly one role, stable duty and semantic input.
fn issued(
    duty: &str,
    package: Value,
    record_id: &str,
    expires_at: u64,
    after: Option<&str>,
) -> (Value, Value) {
    issued_for(case(), duty, package, record_id, expires_at, after)
}

fn issued_for(
    case: CaseIdentity,
    duty: &str,
    package: Value,
    record_id: &str,
    expires_at: u64,
    after: Option<&str>,
) -> (Value, Value) {
    let issuer = issuer();
    let binding = digest(
        "ESS-MAI/PoC001/E3/Light-work/v1",
        &(ROLE, duty, &package, after),
    )
    .unwrap();
    let obligation_id = format!("shadow/final-verdict/{}", binding.hex());
    let requirement = Requirement {
        case: &case,
        obligation_id: &obligation_id,
        active: true,
        unmet: true,
    };
    let claim_digest = digest("ESS-MAI/0-NOI/confrontation-requirement/v1", &requirement).unwrap();
    let record = EvidenceRecord {
        record_id: record_id.into(),
        case: case.clone(),
        role: EvidenceRole::ConfrontationRequirement,
        issuer: issuer.issuer.clone(),
        claim_digest,
        issued_at: expires_at.saturating_sub(2000),
        expires_at,
    };
    let evidence = record.reference().unwrap();
    let signed_record =
        serde_json::to_value(authenticate_record(record, &issuer).unwrap()).unwrap();
    let mut trigger = serde_json::to_value(requirement).unwrap();
    trigger["evidence"] = json!([evidence]);
    let request =
        json!({"trigger":trigger, "work":{"duty":duty, "package":package, "after":after}});
    (request, signed_record)
}

impl Trial {
    fn registry(&self, records: Vec<Value>) {
        self.write("registry.json", &json!({"records":records}));
    }
    fn provision(&self, records: Vec<Value>) {
        self.registry(records);
        let policy = self.write("policy.json", &json!({"issuers":[issuer()]}));
        let out = Command::new(env!("CARGO_BIN_EXE_e3_reerole"))
            .arg("init")
            .arg(self.dir.join("shadow.sqlite"))
            .arg(policy)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn two_distinct_duties_then_exact_replay_after_process_exit() {
    let trial = Trial::new();
    let deadline = epoch() + 1200;
    let (first, record_a) = issued("verify-initial", material(true), "record-A", deadline, None);
    trial.provision(vec![record_a.clone()]);
    let initial = trial.deliver(&trial.write("A.json", &first));
    let first_result = initial.expect("Executed", 1);
    let previous = first_result["receipt"]["receipt_id"].as_str().unwrap();
    let (second, record_b) = issued(
        "verify-followup",
        material(false),
        "record-B",
        deadline,
        Some(previous),
    );
    assert_eq!(first["trigger"]["case"], second["trigger"]["case"]);
    assert_ne!(
        first["trigger"]["obligation_id"],
        second["trigger"]["obligation_id"]
    );
    trial.registry(vec![record_a, record_b]);
    let b = trial.write("B.json", &second);
    let original = fs::read(&b).unwrap();
    let followup = trial.deliver(&b);
    let second_result = followup.expect("Executed", 1);
    let replay = trial.deliver(&b);
    let restored = replay.expect("Replayed", 0);

    assert_eq!(fs::read(&b).unwrap(), original);
    assert_eq!(
        std::collections::BTreeSet::from([initial.pid, followup.pid, replay.pid]).len(),
        3
    );
    let mut audit = Vec::new();
    for (request, result) in [
        (&first, &first_result),
        (&second, &second_result),
        (&second, &restored),
    ] {
        let receipt = &result["receipt"];
        assert_eq!(receipt["authority"], "Shadow");
        assert_eq!(receipt["role"], ROLE);
        assert_eq!(receipt["cycle"], CYCLE);
        assert_eq!(receipt["case"], request["trigger"]["case"]);
        assert_eq!(receipt["duty"], request["work"]["duty"]);
        assert_eq!(receipt["predecessor"], request["work"]["after"]);
        assert_eq!(receipt["obligation"], request["trigger"]["obligation_id"]);
        assert_eq!(receipt["evidence_refs"], request["trigger"]["evidence"]);
        let mut original_receipt = receipt.clone();
        let id = original_receipt
            .as_object_mut()
            .unwrap()
            .remove("receipt_id")
            .unwrap();
        let computed_id = digest("ESS-MAI/PoC001/E3/Shadow-receipt/v1", &original_receipt)
            .unwrap()
            .hex();
        assert_eq!(id, computed_id);
        let provenance = receipt["light_execution_provenance"].as_str().unwrap();
        assert_eq!(provenance.len(), 64);
        assert!(provenance.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(provenance, "0".repeat(64));
        audit.push(json!({"status":result["status"],"duty":receipt["duty"],
                         "obligation":receipt["obligation"],"predecessor":receipt["predecessor"],
                         "light_execution_provenance":provenance,"receipt_id":id,
                         "accepted":receipt["judgment"]["accepted"]}));
    }
    assert_ne!(audit[0]["receipt_id"], audit[1]["receipt_id"]);
    assert_ne!(
        audit[0]["light_execution_provenance"],
        audit[1]["light_execution_provenance"]
    );
    assert_eq!(first_result["receipt"]["judgment"]["accepted"], true);
    assert_eq!(second_result["receipt"]["judgment"]["accepted"], false);
    assert!(first_result["receipt"]["judgment"]["negative_record"].is_null());
    assert_eq!(
        second_result["receipt"]["judgment"]["negative_record"]["verified_by_shadow"],
        true
    );
    assert_eq!(restored["receipt"], second_result["receipt"]);
    println!(
        "E3_ACCEPTANCE {}",
        json!({
            "cycle":CYCLE,"role":ROLE,"steps":["A","B","B-restart"],
            "pids":[initial.pid,followup.pid,replay.pid],
            "entries":[initial.entries(),followup.entries(),replay.entries()],
            "judgments":[first_result["receipt"]["judgment"],second_result["receipt"]["judgment"]],
            "handoffs":audit,"replay_receipt_identical":true
        })
    );
}

#[test]
fn concurrent_redelivery_of_one_followup_claims_one_body() {
    let trial = Trial::new();
    let deadline = epoch() + 1200;
    let (first, record_a) = issued("verify-initial", material(true), "race-A", deadline, None);
    trial.provision(vec![record_a.clone()]);
    let initial = trial
        .deliver(&trial.write("A.json", &first))
        .expect("Executed", 1);
    let previous = initial["receipt"]["receipt_id"].as_str().unwrap();
    let (second, record_b) = issued(
        "verify-followup",
        material(false),
        "race-B",
        deadline,
        Some(previous),
    );
    trial.registry(vec![record_a, record_b]);
    let b = trial.write("B.json", &second);

    let workers: Vec<_> = (0..8).map(|_| trial.command(&b).spawn().unwrap()).collect();
    let mut entered = 0;
    let mut executed = 0;
    let mut pending = 0;
    let mut replayed = 0;
    let mut recovered = 0;
    let mut completed_receipt = None;
    for child in workers {
        let result = Observation {
            pid: child.id(),
            output: child.wait_with_output().unwrap(),
        };
        let n = result.entries();
        entered += n;
        let body = result.result();
        match body["status"].as_str().unwrap() {
            "Executed" => {
                assert_eq!(n, 1);
                executed += 1;
            }
            "Pending" => {
                pending += 1;
                assert_eq!(n, 0);
                assert!(body["receipt"].is_null());
                continue;
            }
            "Recovered" => {
                recovered += 1;
                assert_eq!(n, 0);
            }
            "Replayed" => {
                replayed += 1;
                assert_eq!(n, 0);
            }
            other => panic!("unexpected status {other}"),
        }
        if let Some(receipt) = &completed_receipt {
            assert_eq!(receipt, &body["receipt"]);
        }
        completed_receipt = Some(body["receipt"].clone());
    }
    assert_eq!((entered, executed), (1, 1));
    assert!(recovered <= 1);
    assert_eq!(pending + replayed + recovered + executed, 8);
    println!(
        "E3_CONCURRENT {}",
        json!({"deliveries":8,"entries":entered,"executed":executed,"pending":pending,"replayed":replayed,"recovered":recovered})
    );
    let replay = trial.deliver(&b).expect("Replayed", 0);
    assert_eq!(Some(replay["receipt"].clone()), completed_receipt);
}

#[test]
fn changed_evidence_and_retargeting_never_reenter_a_completed_duty() {
    let trial = Trial::new();
    let deadline = epoch() + 1200;
    let (original, record_a) = issued("verify-initial", material(true), "valid", deadline, None);
    let (signed_changed, record_b) = issued(
        "verify-initial",
        material(false),
        "conflict",
        deadline,
        None,
    );
    let (expired, old_record) = issued("expired", material(true), "expired", epoch() - 30, None);
    let (orphan, orphan_record) = issued(
        "verify-followup",
        material(true),
        "orphan",
        deadline,
        Some(&"a".repeat(64)),
    );
    let (another_initial, initial_record) = issued(
        "verify-followup",
        material(true),
        "another-initial",
        deadline,
        None,
    );
    trial.provision(vec![
        record_a,
        record_b,
        old_record,
        orphan_record,
        initial_record,
    ]);
    let path = trial.write("valid.json", &original);
    let original_receipt = trial.deliver(&path).expect("Executed", 1)["receipt"].clone();

    let mut wrong_case = original.clone();
    wrong_case["trigger"]["case"]["revision"] = json!(2);
    let mut tampered = original.clone();
    tampered["work"]["package"] = material(false);
    let mut retargeted = original.clone();
    retargeted["work"]["duty"] = json!("different-duty");
    for (label, input) in [
        ("expired", expired),
        ("another-case", wrong_case),
        ("missing-parent", another_initial),
        ("stranger-parent", orphan),
        ("changed-package", tampered),
        ("same-duty-signed-conflict", signed_changed),
        ("retargeted", retargeted),
    ] {
        let attempt = trial.deliver(&trial.write(&format!("{label}.json"), &input));
        attempt.refused();
    }
    assert_eq!(
        trial.deliver(&path).expect("Replayed", 0)["receipt"],
        original_receipt
    );
}

#[test]
fn registry_authentication_and_pinned_issuer_policy_are_checked_before_entry() {
    let trial = Trial::new();
    let (work, signed) = issued(
        "verify-initial",
        material(true),
        "valid",
        epoch() + 1200,
        None,
    );
    trial.provision(vec![signed.clone()]);
    let request = trial.write("initial.json", &work);

    let mut invalid_mac = signed.clone();
    let bit = invalid_mac["mac"][0].as_u64().unwrap() ^ 1;
    invalid_mac["mac"][0] = json!(bit);
    trial.registry(vec![invalid_mac]);
    trial.deliver(&request).refused();

    let mut unknown_key = signed.clone();
    unknown_key["key_id"] = json!("unknown-key");
    trial.registry(vec![unknown_key]);
    trial.deliver(&request).refused();

    let trusted = json!({"issuers":[issuer()]});
    let mut substitute = trusted.clone();
    substitute["issuers"][0]["key"][0] = json!(42);
    let forged_issuer: IssuerPolicy =
        serde_json::from_value(substitute["issuers"][0].clone()).unwrap();
    let record: EvidenceRecord = serde_json::from_value(signed["record"].clone()).unwrap();
    let resigned =
        serde_json::to_value(authenticate_record(record, &forged_issuer).unwrap()).unwrap();
    trial.registry(vec![resigned]);
    trial.write("policy.json", &substitute);
    trial.deliver(&request).refused();
    trial.write("policy.json", &trusted);
    trial.registry(vec![signed]);
    trial.deliver(&request).expect("Executed", 1);
}

#[test]
fn an_authenticated_followup_cannot_borrow_an_existing_receipt_from_another_scope() {
    let trial = Trial::new();
    let deadline = epoch() + 1200;
    let (first, record_a) = issued("verify-initial", material(true), "record-A", deadline, None);
    trial.provision(vec![record_a.clone()]);
    let initial = trial
        .deliver(&trial.write("A.json", &first))
        .expect("Executed", 1);
    let parent = initial["receipt"]["receipt_id"].as_str().unwrap();

    let mut foreign = case();
    foreign.scope = "other-test-scope".into();
    let (misbound, other_record) = issued_for(
        foreign,
        "verify-followup",
        material(false),
        "foreign",
        deadline,
        Some(parent),
    );
    let (proper, record_b) = issued(
        "verify-followup",
        material(false),
        "record-B",
        deadline,
        Some(parent),
    );
    trial.registry(vec![record_a, other_record, record_b]);
    trial
        .deliver(&trial.write("foreign.json", &misbound))
        .refused();
    trial
        .deliver(&trial.write("B.json", &proper))
        .expect("Executed", 1);
}

const STOP_PUBLICATION: &str = "CREATE TRIGGER stop_publication BEFORE UPDATE OF receipt ON duties
     WHEN NEW.duty='verify-followup'
     BEGIN SELECT RAISE(ABORT, 'simulated publication failure'); END;";
const STOP_RESULT: &str = "CREATE TRIGGER stop_result BEFORE INSERT ON shadow_results
     WHEN NEW.duty='verify-followup'
     BEGIN SELECT RAISE(ABORT, 'simulated owner result failure'); END;";

/// Provision an authenticated B linked to a completed A. Each delivery in the
/// tests uses a new OS process and the same private owner database.
fn recovery_case(supported: bool) -> (Trial, PathBuf, rusqlite::Connection) {
    let trial = Trial::new();
    let deadline = epoch() + 1200;
    let (a, record_a) = issued("verify-initial", material(true), "a", deadline, None);
    trial.provision(vec![record_a.clone()]);
    let initial = trial
        .deliver(&trial.write("A.json", &a))
        .expect("Executed", 1);
    let parent = initial["receipt"]["receipt_id"].as_str().unwrap();
    // This valid score yields an f32 whose JSON spelling is precision-sensitive.
    let mut package = material(supported);
    package["weakness_score"] = json!(0.04);
    let (b, record_b) = issued("verify-followup", package, "b", deadline, Some(parent));
    trial.registry(vec![record_a, record_b]);
    let request = trial.write("B.json", &b);
    let db = rusqlite::Connection::open(trial.dir.join("shadow.sqlite")).unwrap();
    (trial, request, db)
}

fn interrupt(
    trial: &Trial,
    request: &Path,
    db: &rusqlite::Connection,
    publish: bool,
) -> Observation {
    let (install, remove, failure) = if publish {
        (
            STOP_PUBLICATION,
            "DROP TRIGGER stop_publication",
            "simulated publication failure",
        )
    } else {
        (
            STOP_RESULT,
            "DROP TRIGGER stop_result",
            "simulated owner result failure",
        )
    };
    db.execute_batch(install).unwrap();
    let interrupted = trial.deliver(request);
    assert!(!interrupted.output.status.success());
    assert_eq!(interrupted.entries(), 1);
    assert!(
        String::from_utf8_lossy(&interrupted.output.stderr).contains(failure),
        "{}",
        String::from_utf8_lossy(&interrupted.output.stderr)
    );
    db.execute_batch(remove).unwrap();
    let unpublished: bool = db.query_row(
        "SELECT receipt_id IS NULL AND receipt IS NULL FROM duties WHERE duty='verify-followup'",
        [], |row| row.get(0)).unwrap();
    assert!(unpublished);
    interrupted
}

fn stored_result(db: &rusqlite::Connection) -> (String, String) {
    db.query_row(
        "SELECT receipt_id,receipt FROM shadow_results WHERE duty='verify-followup'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

#[test]
fn persisted_shadow_result_recovers_once_after_restart() {
    let (trial, request, db) = recovery_case(false);
    let failure = interrupt(&trial, &request, &db, true);
    let (id, original) = stored_result(&db);
    assert_eq!(id.len(), 64);
    let saved: Value = serde_json::from_str(&original).unwrap();
    assert_eq!(saved["receipt_id"], id);
    assert_eq!(saved["judgment"]["accepted"], false);
    assert_eq!(
        saved["judgment"]["negative_record"]["verified_by_shadow"],
        true
    );

    let recovered = trial.deliver(&request);
    let first = recovered.expect("Recovered", 0);
    assert_eq!(first["receipt"], saved);
    // Check the actual wire receipt as well as its parsed meaning.
    let wire_field = format!("\"receipt\":{original}");
    assert!(std::str::from_utf8(&recovered.output.stdout)
        .unwrap()
        .contains(&wire_field));
    let published: (String, String) = db
        .query_row(
            "SELECT receipt_id,receipt FROM duties WHERE duty='verify-followup'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(published, (id.clone(), original));
    let unconsumed: i64 = db
        .query_row(
            "SELECT count(*) FROM shadow_results WHERE duty='verify-followup'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(unconsumed, 0);
    let replay = trial.deliver(&request);
    assert_eq!(replay.expect("Replayed", 0)["receipt"], saved);
    assert!(std::str::from_utf8(&replay.output.stdout)
        .unwrap()
        .contains(&wire_field));
    assert_eq!(
        std::collections::BTreeSet::from([failure.pid, recovered.pid, replay.pid]).len(),
        3
    );
    println!(
        "E3_PENDING_SAVED {}",
        json!({"pids":[failure.pid,recovered.pid,replay.pid],
        "entries":[failure.entries(),recovered.entries(),replay.entries()],
        "statuses":["PublicationFailed",first["status"],"Replayed"],"receipt_id":id,
        "original_receipt_preserved":true,"judgment_accepted":saved["judgment"]["accepted"]})
    );
}

#[test]
fn saved_positive_keeps_its_original_evidence_on_fresh_authorized_delivery() {
    let (trial, request, db) = recovery_case(true);
    interrupt(&trial, &request, &db, true);
    let (_, original) = stored_result(&db);
    let old: Value = serde_json::from_slice(&fs::read(request).unwrap()).unwrap();
    let work = &old["work"];
    let (retry, new_record) = issued(
        work["duty"].as_str().unwrap(),
        work["package"].clone(),
        "renewed-B",
        epoch() + 1200,
        work["after"].as_str(),
    );
    assert_ne!(old["trigger"]["evidence"], retry["trigger"]["evidence"]);
    trial.registry(vec![new_record]);
    let observation = trial.deliver(&trial.write("renewed.json", &retry));
    let response = observation.expect("Recovered", 0);
    let receipt = &response["receipt"];
    assert_eq!(receipt["judgment"]["accepted"], true);
    assert_eq!(receipt["evidence_refs"], old["trigger"]["evidence"]);
    assert_eq!(receipt, &serde_json::from_str::<Value>(&original).unwrap());
    println!(
        "E3_PENDING_POSITIVE {}",
        json!({
            "court_entries":observation.entries(), "status":response["status"],
            "receipt_id":receipt["receipt_id"], "judgment_accepted":receipt["judgment"]["accepted"],
            "original_evidence_preserved":true
        })
    );
}

#[test]
fn missing_shadow_result_stays_pending_across_restarts() {
    let (trial, request, db) = recovery_case(false);
    let failure = interrupt(&trial, &request, &db, false);
    let mut restarts = Vec::new();
    for _ in 0..2 {
        let observation = trial.deliver(&request);
        let pending = observation.expect("Pending", 0);
        assert!(pending["receipt"].is_null());
        restarts.push(observation.pid);
    }
    let saved: i64 = db
        .query_row(
            "SELECT count(*) FROM shadow_results WHERE duty='verify-followup'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(saved, 0);
    assert_eq!(
        std::collections::BTreeSet::from([failure.pid, restarts[0], restarts[1]]).len(),
        3
    );
    println!(
        "E3_PENDING_MISSING {}",
        json!({"pids":[failure.pid,restarts[0],restarts[1]],
        "entries":[failure.entries(),0,0],"statuses":["ResultWriteFailed","Pending","Pending"],
        "owner_result_rows":saved,"receipt":null})
    );
}

#[test]
fn racing_recovery_publishes_one_saved_receipt_without_court_entries() {
    let (trial, request, db) = recovery_case(false);
    interrupt(&trial, &request, &db, true);
    let (id, stored) = stored_result(&db);
    let expected: Value = serde_json::from_str(&stored).unwrap();
    let children: Vec<_> = (0..8)
        .map(|_| trial.command(&request).spawn().unwrap())
        .collect();
    let mut recovered = 0;
    let mut replayed = 0;
    for child in children {
        let observation = Observation {
            pid: child.id(),
            output: child.wait_with_output().unwrap(),
        };
        assert_eq!(observation.entries(), 0);
        let response = observation.result();
        assert_eq!(response["receipt"], expected);
        match response["status"].as_str().unwrap() {
            "Recovered" => recovered += 1,
            "Replayed" => replayed += 1,
            other => panic!("unexpected concurrent recovery {other}"),
        }
    }
    assert_eq!((recovered, replayed), (1, 7));
    println!(
        "E3_PENDING_RACE {}",
        json!({"workers":8,"recovered":recovered,"replayed":replayed,
                                               "court_entries":0,"receipt_id":id})
    );
}

#[test]
fn a_valid_receipt_from_another_duty_cannot_complete_pending() {
    let (trial, request, db) = recovery_case(false);
    interrupt(&trial, &request, &db, true);
    // Deliberately substitute the entire, valid published A receipt in B's
    // temporary result slot. Checking a receipt hash alone would accept it.
    assert_eq!(
        db.execute(
            "UPDATE shadow_results SET (receipt_id, receipt) = (
             SELECT receipt_id, receipt FROM duties WHERE duty='verify-initial'
         ) WHERE duty='verify-followup'",
            []
        )
        .unwrap(),
        1
    );
    let (foreign_id, _) = stored_result(&db);
    let delivery = trial.deliver(&request);
    assert_eq!(delivery.entries(), 0);
    let outcome = if delivery.output.status.success() {
        let response = delivery.expect("Pending", 0);
        assert!(response["receipt"].is_null());
        "Pending"
    } else {
        delivery.refused();
        assert!(delivery.output.stdout.is_empty());
        "Refused"
    };
    let still_open: bool = db.query_row(
        "SELECT receipt_id IS NULL AND receipt IS NULL FROM duties WHERE duty='verify-followup'",
        [], |r| r.get(0)).unwrap();
    assert!(still_open);
    println!(
        "E3_PENDING_FOREIGN {}",
        json!({
        "foreign_receipt_id":foreign_id,"outcome":outcome,
        "court_entries":delivery.entries(),"published":false})
    );
}

#[test]
fn legacy_ledger_migrates_on_authorized_delivery_and_preserves_its_receipts() {
    let source = Trial::new();
    let expiry = epoch() + 1200;
    let (first, record_a) = issued("verify-initial", material(true), "legacy-A", expiry, None);
    source.provision(vec![record_a.clone()]);
    let initial = source
        .deliver(&source.write("A.json", &first))
        .expect("Executed", 1);
    let (second, record_b) = issued(
        "verify-followup",
        material(false),
        "legacy-B",
        expiry,
        Some(initial["receipt"]["receipt_id"].as_str().unwrap()),
    );

    let legacy = Trial::new();
    legacy.registry(vec![record_a, record_b]);
    let a = legacy.write("A.json", &first);
    let b = legacy.write("B.json", &second);
    let ledger = legacy.dir.join("shadow.sqlite");
    let db = rusqlite::Connection::open(&ledger).unwrap();
    // Literal historical schema: one completed duty and one reserved duty at process exit.
    db.execute_batch(
        "
        PRAGMA application_id=0x45335232;
        CREATE TABLE host_policy (singleton INTEGER PRIMARY KEY CHECK (singleton=1),
            fingerprint TEXT NOT NULL);
        CREATE TABLE duties (case_key TEXT NOT NULL, role TEXT NOT NULL, duty TEXT NOT NULL,
            obligation TEXT NOT NULL, receipt_id TEXT UNIQUE, receipt TEXT,
            PRIMARY KEY (case_key,role,duty), CHECK ((receipt IS NULL)=(receipt_id IS NULL)))
            WITHOUT ROWID;
    ",
    )
    .unwrap();
    db.execute(
        "ATTACH DATABASE ?1 AS seed",
        [source.dir.join("shadow.sqlite").to_str().unwrap()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO host_policy SELECT singleton,fingerprint FROM seed.host_policy",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO duties SELECT case_key,role,duty,obligation,receipt_id,receipt FROM seed.duties", []).unwrap();
    db.execute(
        "INSERT INTO duties(case_key,role,duty,obligation)
        SELECT case_key,role,'verify-followup',?1 FROM duties WHERE duty='verify-initial'",
        [second["trigger"]["obligation_id"].as_str().unwrap()],
    )
    .unwrap();
    drop(db);

    let schema =
        || {
            let db = rusqlite::Connection::open(&ledger).unwrap();
            let version: i64 = db
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            let tables: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND name='shadow_results'",
            [], |r| r.get(0)).unwrap();
            (version, tables)
        };
    assert_eq!(schema(), (0, 0));
    // The original issuer still authenticates both records under this alternate policy.
    let mut extra = issuer();
    extra.issuer = "additional-test-issuer".into();
    extra.key_id = "additional-test-key".into();
    legacy.write("policy.json", &json!({"issuers":[issuer(),extra]}));
    let denied = legacy.deliver(&b);
    denied.refused();
    assert!(String::from_utf8_lossy(&denied.output.stderr).contains("host trust policy differs"));
    assert_eq!(schema(), (0, 0));

    legacy.write("policy.json", &json!({"issuers":[issuer()]}));
    let pending = legacy.deliver(&b).expect("Pending", 0);
    assert!(pending["receipt"].is_null());
    assert_eq!(schema().1, 1);
    let replay = legacy.deliver(&a).expect("Replayed", 0);
    assert_eq!(replay["receipt"], initial["receipt"]);
    assert!(legacy.deliver(&b).expect("Pending", 0)["receipt"].is_null());
}
