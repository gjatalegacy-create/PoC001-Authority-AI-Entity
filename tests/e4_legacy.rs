use rusqlite::Connection;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicUsize = AtomicUsize::new(0);

// A real v1 disk database, independent of the current "init" and migration paths.
struct Legacy {
    dir: PathBuf,
    path: PathBuf,
}

impl Legacy {
    fn seeded(already_recorded: bool) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "poc001-e4-v1-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("owner.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("../src/schema.sql")).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             BEGIN;
             INSERT INTO reviews VALUES (12,1,'sample-7',30,'Supported');
             INSERT INTO reviews VALUES (17,2,'sample-7',40,'Supported');
             INSERT INTO permits VALUES ('original',3,1,12),('stale',6,2,17);
             INSERT INTO issues VALUES ('old-issue','EffectRevoked');
             INSERT INTO witnesses VALUES ('old-issue');
             INSERT INTO measurements VALUES (1,17,5,12,1);
             UPDATE state SET revision=2,epoch=7,last_issue='old-issue' WHERE id=1;
             COMMIT;",
        )
        .unwrap();
        if already_recorded {
            db.execute("INSERT INTO effects VALUES ('case-001','sample-7','record-acceptance','original',3,1,12)", []).unwrap();
        }
        let ledger = Self { dir, path };
        assert_eq!(ledger.version(), 1);
        ledger
    }

    fn version(&self) -> i64 {
        Connection::open(&self.path)
            .unwrap()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_poc001-authority"))
            .arg(&self.path)
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

impl Drop for Legacy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn v1_readers_do_not_migrate_and_first_write_preserves_the_original_effect() {
    let ledger = Legacy::seeded(true);
    let before = fs::read(&ledger.path).unwrap();
    let status = ledger.ok(&["status"]);
    assert_eq!(status["effects"], 1);
    assert_eq!(status["reviews"], 2);
    assert_eq!(status["witnesses"], 1);
    assert_eq!(status["measurements"], 1);
    let receipt = ledger.ok(&["receipt", "original"]);
    assert_eq!(receipt["outcome"], "AlreadyRecorded");
    assert_eq!(receipt["original_permit"], "original");
    assert_eq!(
        receipt["receipt"],
        serde_json::json!({
            "case_id": "case-001", "object_id": "sample-7", "duty": "record-acceptance",
            "permit": "original", "epoch": 3, "duty_epoch": 0, "revision": 1, "review_id": 12
        })
    );

    assert_eq!(ledger.version(), 1);
    assert_eq!(fs::read(&ledger.path).unwrap(), before);

    // A rejected command must also roll back a migration it attempted.
    let rejected = ledger.run(&["prepare", "not a valid ticket"]);
    assert!(!rejected.status.success());
    assert_eq!(ledger.version(), 1);
    assert_eq!(fs::read(&ledger.path).unwrap(), before);

    // The pre-E4 two-word prepare command remains valid and chooses the original duty.
    assert_eq!(
        ledger.ok(&["prepare", "legacy-alias"])["outcome"],
        "Prepared"
    );
    assert_eq!(ledger.version(), 2);
    let after = ledger.ok(&["receipt", "original"]);
    assert_eq!(receipt["receipt"], after["receipt"]);
    let replay = ledger.ok(&["commit", "legacy-alias"]);
    assert_eq!(replay["outcome"], "AlreadyRecorded");
    assert_eq!(replay["original_permit"], "original");
    assert_eq!(replay["effects"], 1);
    let witness = ledger.ok(&["witness"]);
    assert_eq!(witness["outcome"], "WitnessReplayed");
    assert_eq!(witness["reason"], "EffectRevoked");

    let db = Connection::open(&ledger.path).unwrap();
    let original: (String, String, String, i64, i64, i64) = db.query_row(
        "SELECT case_id,object_id,duty,epoch,revision,review_id FROM effects WHERE permit='original'",
        [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))
    ).unwrap();
    assert_eq!(
        original,
        (
            "case-001".into(),
            "sample-7".into(),
            "record-acceptance".into(),
            3,
            1,
            12
        )
    );
    let state: (i64, i64) = db
        .query_row("SELECT epoch,revision FROM state WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(state, (7, 2));
    let broken_links: i64 = db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(broken_links, 0);
}

#[test]
fn stale_v1_permit_and_global_revocation_remain_effective_after_migration() {
    let ledger = Legacy::seeded(false);
    let legacy_key = "commit-stale-7-2-17-StaleAuthority";
    let db = Connection::open(&ledger.path).unwrap();
    db.execute(
        "INSERT INTO issues(key,reason) VALUES (?1,'StaleAuthority')",
        [legacy_key],
    )
    .unwrap();
    db.execute("INSERT INTO witnesses(issue) VALUES (?1)", [legacy_key])
        .unwrap();
    drop(db);
    let stale = ledger.ok(&["commit", "stale"]);
    assert_eq!(stale["issue"], legacy_key);
    assert_eq!(ledger.ok(&["witness"])["outcome"], "WitnessReplayed");
    assert_eq!(ledger.version(), 2);
    assert_eq!(stale["outcome"], "StaleAuthority");
    assert_eq!(stale["effects"], 0);

    assert_eq!(ledger.ok(&["prepare", "new"])["outcome"], "Prepared");
    assert_eq!(
        ledger.ok(&["scope", "effect", "off"])["outcome"],
        "ScopeChanged"
    );
    assert_eq!(
        ledger.ok(&["scope", "effect", "on"])["outcome"],
        "ScopeChanged"
    );
    let old_generation = ledger.ok(&["commit", "new"]);
    assert_eq!(old_generation["outcome"], "StaleAuthority");
    assert_eq!(old_generation["effects"], 0);
    assert_eq!(ledger.ok(&["prepare", "fresh"])["outcome"], "Prepared");
    assert_eq!(ledger.ok(&["commit", "fresh"])["effects"], 1);
}

#[test]
fn unknown_ledger_versions_are_rejected_without_writes() {
    for version in [0, 3] {
        let ledger = Legacy::seeded(true);
        let db = Connection::open(&ledger.path).unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        drop(db);
        let before = fs::read(&ledger.path).unwrap();
        for args in [
            &["status"][..],
            &["receipt", "original"],
            &["prepare", "new"],
        ] {
            let response = ledger.run(args);
            assert!(
                !response.status.success(),
                "{args:?} ran against schema {version}"
            );
            assert!(response.stdout.is_empty());
            assert!(
                serde_json::from_slice::<Value>(&response.stderr).unwrap()["error"].is_string()
            );
            assert_eq!(ledger.version(), version);
            assert_eq!(fs::read(&ledger.path).unwrap(), before);
        }
    }
}
