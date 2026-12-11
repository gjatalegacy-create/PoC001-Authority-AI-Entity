mod effects;
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use serde_json::{json, Value};
use std::{
    env,
    error::Error,
    io::{self, Write},
    path::Path,
    process::ExitCode,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ENTITY: &str = "authority-001";
const USAGE: &str = "poc001-authority <db> init | status | review <delivery> <absent|sample-7> <missing|0..1000> | scope <effect|witness|measure|record-acceptance|record-evidence> <on|off> | witness | measure <a> <b> | prepare <permit> [record-acceptance|record-evidence] | commit <permit> | receipt <permit> | mutate";

struct State {
    revision: i64,
    epoch: i64,
    effect: bool,
    witness: bool,
    measure: bool,
}

fn state(db: &Transaction<'_>) -> Result<State> {
    Ok(db.query_row(
        "SELECT revision, epoch, effect_on, witness_on, measure_on FROM state WHERE id=1 AND entity=?1",
        [ENTITY],
        |r| Ok(State { revision:r.get(0)?, epoch:r.get(1)?, effect:r.get(2)?, witness:r.get(3)?, measure:r.get(4)? }),
    )?)
}

fn reading(s: &str) -> Result<i64> {
    let v: i64 = s.parse()?;
    if !(0..=1000).contains(&v) {
        return Err("reading must be in 0..1000".into());
    }
    Ok(v)
}

fn label(s: &str) -> Result<()> {
    if s.is_empty()
        || s.len() > 64
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("label must be 1..64 ASCII letters, digits, '_' or '-'".into());
    }
    Ok(())
}

struct Review {
    id: i64,
    revision: i64,
    object: String,
    reading: Option<i64>,
    outcome: String,
}

fn last_review(db: &Transaction<'_>) -> Result<Option<Review>> {
    Ok(db
        .query_row(
            "SELECT id,revision,object,reading,outcome FROM reviews ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok(Review {
                    id: r.get(0)?,
                    revision: r.get(1)?,
                    object: r.get(2)?,
                    reading: r.get(3)?,
                    outcome: r.get(4)?,
                })
            },
        )
        .optional()?)
}

// A witness cites a persisted observation. Recording one never sets an epistemic verdict.
fn record_issue(db: &Transaction<'_>, key: &str, reason: &str) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO issues(key,reason) VALUES (?1,?2)",
        params![key, reason],
    )?;
    db.execute("UPDATE state SET last_issue=?1 WHERE id=1", [key])?;
    Ok(())
}

fn review(db: &Transaction<'_>, s: &State, object: &str, value: &str) -> Result<Value> {
    let value = if value == "missing" {
        None
    } else {
        Some(reading(value)?)
    };
    let outcome = match (object, value) {
        ("absent", None) => "HoldMissingObject",
        ("sample-7", None) => "FailedMissingEvidence",
        ("sample-7", Some(v)) if v <= 50 => "Supported",
        ("sample-7", Some(_)) => "Counterproof",
        ("absent", Some(_)) => return Err("an absent object cannot have a reading".into()),
        _ => return Err("object outside fixture scope".into()),
    };
    if let Some(previous) = last_review(db)? {
        if previous.revision == s.revision && previous.object == object && previous.reading == value
        {
            return Ok(
                json!({"outcome":"ReviewReplayed","assessment":previous.outcome,"review_id":previous.id}),
            );
        }
    }
    db.execute(
        "INSERT INTO reviews(revision,object,reading,outcome) VALUES (?1,?2,?3,?4)",
        params![s.revision, object, value, outcome],
    )?;
    let id = db.last_insert_rowid();
    if outcome != "Supported" {
        record_issue(db, &format!("review-{id}"), outcome)?;
    }
    Ok(json!({"outcome":outcome,"assessment":outcome,"review_id":id}))
}

fn change_scope(db: &Transaction<'_>, s: &State, duty: &str, mode: &str) -> Result<Value> {
    let on = match mode {
        "on" => true,
        "off" => false,
        _ => return Err("scope must be on or off".into()),
    };
    let (current, sql) = match duty {
        "effect" => (
            s.effect,
            "UPDATE state SET effect_on=?1,epoch=epoch+1 WHERE id=1",
        ),
        "witness" => (s.witness, "UPDATE state SET witness_on=?1 WHERE id=1"),
        "measure" => (s.measure, "UPDATE state SET measure_on=?1 WHERE id=1"),
        effects::ACCEPT | effects::EVIDENCE => return effects::scope(db, duty, on),
        _ => return Err("unknown duty".into()),
    };
    if current == on {
        return Ok(json!({"outcome":"ScopeUnchanged","duty":duty}));
    }
    db.execute(sql, [on])?;
    Ok(json!({"outcome":"ScopeChanged","duty":duty}))
}

fn witness(db: &Transaction<'_>, s: &State) -> Result<Value> {
    if !s.witness {
        return Ok(json!({"outcome":"WitnessNotAuthorized"}));
    }
    let issue:Option<(String,String)>=db.query_row("SELECT key,reason FROM issues JOIN state ON state.last_issue=issues.key WHERE state.id=1",
        [],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((key, reason)) = issue else {
        return Ok(json!({"outcome":"NoIssue"}));
    };
    let inserted = db.execute("INSERT OR IGNORE INTO witnesses(issue) VALUES (?1)", [&key])?;
    let outcome = if inserted == 1 {
        "WitnessRecorded"
    } else {
        "WitnessReplayed"
    };
    Ok(json!({"outcome":outcome,"issue":key,"reason":reason}))
}

fn dispatch(db: &Transaction<'_>, args: &[&str], legacy: bool) -> Result<Value> {
    let s = state(db)?;
    match args {
        ["status"] => Ok(json!({"outcome":"Status"})),
        ["review", delivery, object, v] => {
            label(delivery)?;
            review(db, &s, object, v)
        }
        ["scope", duty, on] => change_scope(db, &s, duty, on),
        ["prepare", ticket] => effects::prepare(db, &s, ticket, effects::ACCEPT),
        ["prepare", ticket, duty] => effects::prepare(db, &s, ticket, duty),
        ["commit", ticket] => effects::resolve(db, &s, ticket, effects::Action::Commit, false),
        ["receipt", ticket] => effects::resolve(db, &s, ticket, effects::Action::Inspect, legacy),
        ["witness"] => witness(db, &s),
        ["measure", a, b] => {
            let (a, b) = (reading(a)?, reading(b)?);
            if !s.measure {
                return Ok(json!({"outcome":"MeasureNotAuthorized"}));
            }
            let delta = (a - b).abs();
            let inserted = db.execute(
                "INSERT INTO measurements(value_a,value_b,absolute_difference,revision) VALUES (?1,?2,?3,?4) ON CONFLICT(revision,value_a,value_b) DO NOTHING",
                params![a, b, delta, s.revision],
            )?;
            let outcome = if inserted == 1 {
                "Measured"
            } else {
                "MeasurementReplayed"
            };
            Ok(json!({"outcome":outcome,"difference":delta}))
        }
        ["mutate"] => {
            db.execute("UPDATE state SET revision=revision+1 WHERE id=1", [])?;
            Ok(json!({"outcome":"WorldChanged"}))
        }
        _ => Err(USAGE.into()),
    }
}

fn run(path: &Path, args: &[&str]) -> Result<Value> {
    let initialize = args == ["init"];
    let read_only = matches!(args, ["status"] | ["receipt", _]);
    let flags = if initialize {
        OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_READ_WRITE
    } else if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let mut db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_secs(15))?;
    db.pragma_update(None, "foreign_keys", true)?;
    let tx = db.transaction_with_behavior(if read_only {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    })?;
    let mut report = if initialize {
        let count: i64 = tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        if count != 0 {
            return Err("init requires an empty database".into());
        }
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute_batch(include_str!("e4_schema.sql"))?;
        json!({"outcome":"Initialized"})
    } else {
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version {
            1 if !read_only => {
                state(&tx)?; // Verify the local owner identity before migration.
                tx.execute_batch(include_str!("e4_schema.sql"))?;
            }
            1 | 2 => (),
            _ => return Err("expected a PoC001 database with schema 1 or 2".into()),
        }
        dispatch(&tx, args, version == 1 && read_only)?
    };
    let s = state(&tx)?;
    let counts: (i64, i64, i64, i64) = tx.query_row(
        "SELECT (SELECT count(*) FROM effects),(SELECT count(*) FROM reviews),
        (SELECT count(*) FROM witnesses),(SELECT count(*) FROM measurements)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    report["entity"] = json!(ENTITY);
    report["revision"] = json!(s.revision);
    report["epoch"] = json!(s.epoch);
    report["effects"] = json!(counts.0);
    report["reviews"] = json!(counts.1);
    report["witnesses"] = json!(counts.2);
    report["measurements"] = json!(counts.3);
    report["scopes"] = json!({"effect":s.effect,"witness":s.witness,"measure":s.measure});
    tx.commit()?;
    Ok(report)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((path, rest)) if !rest.is_empty() => run(
            Path::new(path),
            &rest.iter().map(String::as_str).collect::<Vec<_>>(),
        ),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(value) => match writeln!(io::stdout().lock(), "{value}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => {
                // The owner committed before attempting this reply.
                eprintln!("{}", json!({"error":"response delivery failed"}));
                ExitCode::from(2)
            }
        },
        Err(error) => {
            eprintln!("{}", json!({"error":error.to_string()}));
            ExitCode::from(2)
        }
    }
}
