//! E3 observer. The caller authenticates the archive and passes the decoded Shadow
//! record. This separate local SQLite ledger binds one role admission to one
//! native attempt in one case. The record ID and contents bind its trace. It does not write to Shadow or count its internal court calls.
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::{error::Error, io::Read, path::Path, process::ExitCode, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const AUTHORITY: &str = "poc001-e3-local-observer";
const APPLICATION: i32 = 0x4533524c;
const IDENTITY: &str = "a8b05f3ef1b7fe91b9f7c60ec21010fed399df1a8da181fccdcd5c489378b584";
const ATTEMPT3: &str = "T3_d3864d4c92384a91_P000091c4_18f0024adea22360";
const ATTEMPT4: &str = "T3_4ab341385d71a5e2_P00008c44_18f003a41f7d15fc";
const THIRD: &str = "16b99338d65bcfe38fedb5bc2f1a8af10b274d8c09f85fef9913f929f481ef1f";
const FOURTH: &str = "0c0cbdf3780971ff03ee83a411804356d861dc7a694017d8c779adba59b2191b";
const SECOND: &str = "6d9b73ce6740e9ff5d57ab9779f7482d505b610b537a9a785a70992826db3c0d";
const TEXT3: &str = "CTD sensor. At 9.0 dbar the published T1-T2 is +0.1357 degC. Any common convex average of paired T1-T2 in raw frames 4211..4283 is below -0.0017 degC. Which scans, time mapping, filters and channel weights produced this bin? Its inputs are unverified. Oden AO25 st01 cast01, DOI 10.5281/zenodo.17530624, row SHA256 af3f7f59bb86854da07059b48d99f6acdf1dc05e353d638ca80e48a7096c99de. Apply the documented transformations to those inputs and compare both outputs with the published row.";
const TEXT4: &str = "CTD sensor. For the two rounded indications at 9.0 dbar, their midpoint is in [-1.23980,-1.23970] degC. If both represent one temperature, at least one differs from it by >= 0.06780 degC. Conditional reasoning only. No independent reference is supplied. Which traceable, independent, co-located reference and uncertainty apply to this water and time? AO25 st01 cast01 row SHA256 af3f7f59bb86854da07059b48d99f6acdf1dc05e353d638ca80e48a7096c99de.";
const LIMIT: u64 = 1024 * 1024;

fn validate(role: &str, record: &Value) -> Result<&'static str> {
    if !matches!(role, "custody" | "frontier") {
        return Err("unknown observer role".into());
    }
    let (attempt, previous, input) =
        match (record["revision"].as_u64(), record["record_id"].as_str()) {
            (Some(3), Some(THIRD)) => (ATTEMPT3, SECOND, TEXT3),
            (Some(4), Some(FOURTH)) => (ATTEMPT4, THIRD, TEXT4),
            _ => return Err("outside the two archived E3 revisions".into()),
        };
    if record["identity_key"] != IDENTITY
        || record["native_attempt"] != attempt
        || record["previous_record"] != previous
        || record["status"] != "OperationalNoVerdict"
        || record["missing"] != "Both"
        || record["knowledge_write"].as_u64() != Some(0)
        || record.get("knowledge_verdict") != Some(&Value::Null)
        || record["hold"] != true
        || record["authority_transferred"] != false
        || record["actual_light_i0"].as_str() != Some(input)
    {
        return Err("different E3 chain, row or owner semantics".into());
    }
    Ok(attempt)
}

fn open(path: &Path) -> Result<Connection> {
    if path.as_os_str().is_empty() || path == Path::new(":memory:") {
        return Err("a persistent audit database is required".into());
    }
    // No SQLite URI interpretation or caller-selected volatile journal modes.
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_CREATE;
    let mut db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_secs(15))?;
    db.pragma_update(None, "synchronous", "FULL")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let app: i32 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
    if app != APPLICATION {
        let objects: i64 = tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        if app != 0 || objects != 0 {
            return Err("existing database belongs to another application".into());
        }
        tx.pragma_update(None, "application_id", APPLICATION)?;
        tx.execute_batch(
            "CREATE TABLE role_calls (
            authority TEXT NOT NULL, role TEXT NOT NULL, cycle_key TEXT NOT NULL,
            original TEXT NOT NULL, result TEXT,
            PRIMARY KEY (authority,role,cycle_key)
        ) WITHOUT ROWID;",
        )?;
    }
    tx.commit()?;
    Ok(db)
}

enum Claim {
    New,
    Pending,
    Replayed(Value),
}

fn claim(db: &mut Connection, role: &str, cycle: &str, original: &str) -> Result<Claim> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let inserted = tx.execute(
        "INSERT INTO role_calls(authority,role,cycle_key,original) VALUES (?1,?2,?3,?4)
         ON CONFLICT(authority,role,cycle_key) DO NOTHING",
        params![AUTHORITY, role, cycle, original],
    )?;
    let reservation = if inserted == 1 {
        Claim::New
    } else {
        let (saved, result): (String, Option<String>) = tx.query_row(
            "SELECT original,result FROM role_calls WHERE authority=?1 AND role=?2 AND cycle_key=?3",
            params![AUTHORITY, role, cycle], |row| Ok((row.get(0)?, row.get(1)?))
        )?;
        if saved != original {
            return Err("different record content for an admitted role and cycle".into());
        }
        match result {
            Some(text) => Claim::Replayed(serde_json::from_str(&text)?),
            None => Claim::Pending,
        }
    };
    tx.commit()?;
    Ok(reservation)
}

fn observe(
    db: &mut Connection,
    role: &str,
    record: &Value,
    body: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    let attempt = validate(role, record)?;
    let cycle = format!("{IDENTITY}/{attempt}");
    let original = serde_json::to_string(record)?;
    let (status, result) = match claim(db, role, &cycle, &original)? {
        Claim::New => {
            // Commit the claim before entering the role body. A crash here, in
            // the body, or before saving the result leaves the role Pending.
            let result = body()?;
            let saved = db.execute(
                "UPDATE role_calls SET result=?4 WHERE authority=?1 AND role=?2 AND cycle_key=?3 AND result IS NULL",
                params![AUTHORITY, role, cycle, serde_json::to_string(&result)?],
            )?;
            if saved != 1 {
                return Err("role claim lost before completion".into());
            }
            ("Executed", result)
        }
        Claim::Pending => ("Pending", Value::Null),
        Claim::Replayed(result) => ("Replayed", result),
    };
    Ok(json!({"status":status,"role":role,"record_id":record["record_id"],"result":result}))
}

fn project(role: &str, r: &Value) -> Result<Value> {
    match role {
        "custody" => Ok(
            json!({"record_id":r["record_id"],"revision":r["revision"],"previous_record":r["previous_record"]}),
        ),
        "frontier" => Ok(
            json!({"hold":r["hold"],"missing":r["missing"],"knowledge_write":r["knowledge_write"],
            "knowledge_verdict":r["knowledge_verdict"],"authority_transferred":r["authority_transferred"]}),
        ),
        _ => Err("unknown observer role".into()),
    }
}

fn run() -> Result<Value> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .ok_or("usage: e3_cycle_role DB ROLE < decoded_record.json")?;
    let role = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or("missing role")?;
    if args.next().is_some() {
        return Err("unexpected extra argument".into());
    }
    let mut buf = Vec::new();
    std::io::stdin().take(LIMIT + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > LIMIT {
        return Err("record exceeds input limit".into());
    }
    let record: Value = serde_json::from_slice(&buf)?;
    validate(&role, &record)?;
    let mut db = open(Path::new(&path))?;
    observe(&mut db, &role, &record, || project(&role, &record))
}

fn main() -> ExitCode {
    match run() {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
        sync::Barrier,
        thread,
    };

    struct Store(PathBuf);
    impl Store {
        fn new() -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let p = std::env::temp_dir().join(format!(
                "e3-role-{}-{}-{}.sqlite",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            Self(p)
        }
    }
    impl Drop for Store {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    // These unit records exercise the local guard; archive verification is upstream.
    fn fixture() -> Value {
        json!({"record_id":FOURTH,"previous_record":THIRD,"identity_key":IDENTITY,"revision":4,"native_attempt":ATTEMPT4,
            "actual_light_i0":TEXT4,"hold":true,"knowledge_write":0,
            "authority_transferred":false,"status":"OperationalNoVerdict","missing":"Both","knowledge_verdict":null})
    }

    #[test]
    fn preclaim_and_failure_stay_pending_after_reopen() {
        let store = Store::new();
        let r = fixture();
        let mut db = open(&store.0).unwrap();
        assert!(matches!(
            claim(
                &mut db,
                "custody",
                &format!("{IDENTITY}/{ATTEMPT4}"),
                &r.to_string()
            )
            .unwrap(),
            Claim::New
        ));
        let calls = AtomicUsize::new(0);
        assert!(observe(&mut db, "frontier", &r, || {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("interrupted body".into())
        })
        .is_err());
        drop(db);
        let mut reopened = open(&store.0).unwrap();
        for role in ["custody", "frontier"] {
            let output = observe(&mut reopened, role, &r, || panic!("second invocation")).unwrap();
            assert_eq!(output["status"], "Pending");
            assert!(output["result"].is_null());
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    // The branch below exists only in the Cargo test binary. The child exits
    // inside the real role body, after its durable reservation has committed.
    #[test]
    fn process_exit_during_custody_preserves_frontier() {
        const CHILD_DB: &str = "POC001_E3_TEST_CHILD_DB";
        let r = fixture();
        if let Some(path) = std::env::var_os(CHILD_DB) {
            let mut db = open(Path::new(&path)).unwrap();
            let _ = observe(&mut db, "custody", &r, || std::process::exit(73));
            panic!("child must terminate during the admitted role");
        }
        let store = Store::new();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::process_exit_during_custody_preserves_frontier",
            ])
            .env(CHILD_DB, &store.0)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73));
        let mut db = open(&store.0).unwrap();
        let pending = observe(&mut db, "custody", &r, || {
            panic!("uncertain work re-entered")
        })
        .unwrap();
        assert_eq!(pending["status"], "Pending");
        assert!(pending["result"].is_null());
        let sibling = observe(&mut db, "frontier", &r, || project("frontier", &r)).unwrap();
        assert_eq!(sibling["status"], "Executed");
        assert_eq!(sibling["result"]["hold"], true);
    }

    #[test]
    fn competing_connections_admit_one_role_body() {
        let store = Store::new();
        let barrier = Barrier::new(8);
        let calls = AtomicUsize::new(0);
        let r = fixture();
        thread::scope(|scope| {
            let tasks: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        let mut db = open(&store.0).unwrap();
                        observe(&mut db, "custody", &r, || {
                            calls.fetch_add(1, Ordering::SeqCst);
                            project("custody", &r)
                        })
                        .unwrap()
                    })
                })
                .collect();
            let executions = tasks
                .into_iter()
                .map(|t| t.join().unwrap())
                .filter(|o| o["status"] == "Executed")
                .count();
            assert_eq!(executions, 1);
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn foreign_database_is_untouched_and_invalid_first_text_cannot_claim() {
        let foreign = Store::new();
        let original = Connection::open(&foreign.0).unwrap();
        original
            .execute_batch(
                "CREATE TABLE owner (evidence TEXT); INSERT INTO owner VALUES ('retained');",
            )
            .unwrap();
        drop(original);
        let old_bytes = std::fs::read(&foreign.0).unwrap();
        assert!(open(&foreign.0).is_err());
        assert_eq!(std::fs::read(&foreign.0).unwrap(), old_bytes);
        let own = Store::new();
        let mut db = open(&own.0).unwrap();
        let mut r = fixture();
        r["actual_light_i0"] = json!("altered input");
        assert!(observe(&mut db, "custody", &r, || panic!(
            "invalid first invocation"
        ))
        .is_err());
        let n: i64 = db
            .query_row("SELECT count(*) FROM role_calls", [], |row| row.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn full_input_bound_and_role_inputs_checked() {
        let store = Store::new();
        let r = fixture();
        let mut db = open(&store.0).unwrap();
        let first = observe(&mut db, "custody", &r, || project("custody", &r)).unwrap();
        let replay = observe(&mut db, "custody", &r, || panic!("second invocation")).unwrap();
        assert_eq!(first["result"], replay["result"]);
        assert_eq!(replay["status"], "Replayed");
        let mut mismatched = r.clone();
        mismatched["native_attempt"] = json!(ATTEMPT3);
        assert!(observe(&mut db, "frontier", &mismatched, || panic!(
            "wrong native cycle"
        ))
        .is_err());
        let mut changed = r.clone();
        changed["extra"] = json!(1);
        assert!(observe(&mut db, "custody", &changed, || panic!("changed content")).is_err());
        assert!(observe(&mut db, "foreign", &r, || panic!("unknown role")).is_err());
        changed["previous_record"] = json!(SECOND);
        assert!(observe(&mut db, "frontier", &changed, || panic!(
            "wrong predecessor"
        ))
        .is_err());
        let changed = observe(&mut db, "frontier", &r, || project("frontier", &r)).unwrap();
        assert_eq!(changed["status"], "Executed");
        assert_ne!(first["result"], changed["result"]);
    }
}
