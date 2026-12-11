//! PoC001 local 0-NOI -> Light -> Shadow integration.
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "e3_reerole/inherited_noi/mod.rs"]
mod inherited_noi;
use inherited_noi::common;

#[rustfmt::skip]
#[path = "e3_reerole/inherited_shadow/lab_contracts/mod.rs"]
mod lab_contracts;
#[path = "e3_reerole/light.rs"]
mod light;
#[path = "e3_reerole/shadow_court.rs"]
mod shadow_court;

use common::{digest, valid_id};
use inherited_noi::authenticated::{AuthenticatedCatalog, AuthenticatedRegistry, TrustPolicy};
use inherited_noi::zero_noi::ZeroNoiInput;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, value::RawValue, Value};
use std::collections::BTreeMap;
use std::{
    env,
    error::Error,
    fs::File,
    io::Read,
    path::Path,
    process::ExitCode,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ROLE: &str = "FinalVerdictCourt";
const APPLICATION_ID: i64 = 0x45335232;
const MAX_JSON: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Work {
    duty: String,
    package: Value,
    after: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    trigger: ZeroNoiInput,
    work: Work,
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_JSON + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_JSON {
        return Err("JSON exceeds 4 MiB".into());
    }
    // A parse error may include part of an input or of the host's private policy.
    serde_json::from_slice(&bytes).map_err(|_| "invalid JSON or schema".into())
}

fn open_db(path: &Path, create: bool) -> Result<Connection> {
    if path.as_os_str().is_empty() || path == Path::new(":memory:") {
        return Err("persistent Shadow database required".into());
    }
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_secs(15))?;
    db.pragma_update(None, "synchronous", "FULL")?;
    db.pragma_update(None, "foreign_keys", true)?;
    Ok(db)
}

#[derive(serde::Serialize)]
#[serde(tag = "status")]
enum Reply {
    Initialized { role: &'static str },
    Executed { receipt: Box<RawValue> },
    Recovered { receipt: Box<RawValue> },
    Replayed { receipt: Box<RawValue> },
    Pending { receipt: () },
}

fn initialize(path: &Path, policy: &TrustPolicy) -> Result<Reply> {
    AuthenticatedCatalog::new(AuthenticatedRegistry { records: vec![] }, policy)?;
    let policy_id = digest("ESS-MAI/PoC001/E3/host-policy/v1", policy)?.hex();
    let mut db = open_db(path, true)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let app: i64 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let objects: i64 = tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
    if app == 0 && objects == 0 {
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
        tx.execute_batch(include_str!("e3_reerole/schema.sql"))?;
        tx.execute(
            "INSERT INTO host_policy(singleton, fingerprint) VALUES(1, ?1)",
            [&policy_id],
        )?;
    } else {
        check_policy(&tx, &policy_id)?;
    }
    ensure_result_schema(&tx)?;
    tx.commit()?;
    Ok(Reply::Initialized { role: ROLE })
}

fn check_policy(db: &Connection, expected: &str) -> Result<()> {
    let app: i64 = db.pragma_query_value(None, "application_id", |r| r.get(0))?;
    if app != APPLICATION_ID {
        return Err("uninitialized or foreign Shadow database".into());
    }
    let pinned: String = db.query_row(
        "SELECT fingerprint FROM host_policy WHERE singleton=1",
        [],
        |r| r.get(0),
    )?;
    if pinned != expected {
        return Err("host trust policy differs from provisioning".into());
    }
    Ok(())
}

// Version 0 has only the reservation and published receipt. A legacy NULL
// reservation cannot tell whether the court ever finished.
fn ensure_result_schema(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    match tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? {
        0 => {
            tx.execute_batch(include_str!("e3_reerole/shadow_results.sql"))?;
            tx.pragma_update(None, "user_version", 1)?;
        }
        1 => {}
        _ => return Err("unsupported Shadow ledger version".into()),
    }
    Ok(())
}

enum Admission {
    New,
    Pending,
    Completed(Box<RawValue>),
    Recovered(Box<RawValue>),
}

// Called with the owner's SQLite write lock. A stalled or terminated worker leaves
// its own reservation in place even if no receipt ever became available.
fn reserve(
    tx: &rusqlite::Transaction<'_>,
    order: &light::LightOrder,
    work: &Work,
    case: &str,
) -> Result<Admission> {
    let prior: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT obligation,receipt FROM duties WHERE case_key=?1 AND role=?2 AND duty=?3",
            params![case, ROLE, work.duty],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((obligation, receipt)) = prior {
        if obligation != order.obligation_id() {
            return Err("same duty has conflicting content or predecessor".into());
        }
        return match receipt {
            Some(data) => Ok(Admission::Completed(RawValue::from_string(data)?)),
            None => match publish_shadow_result(tx, order, work, case)? {
                Some(receipt) => Ok(Admission::Recovered(receipt)),
                None => Ok(Admission::Pending),
            },
        };
    }
    if let Some(parent) = &work.after {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM duties WHERE case_key=?1 AND role=?2 AND receipt_id=?3)",
            params![case, ROLE, parent],
            |r| r.get(0),
        )?;
        if !exists {
            return Err("no completed predecessor for this case and role".into());
        }
    } else {
        let started: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM duties WHERE case_key=?1 AND role=?2)",
            params![case, ROLE],
            |r| r.get(0),
        )?;
        if started {
            return Err("a further duty requires a predecessor receipt".into());
        }
    }
    tx.execute(
        "INSERT INTO duties(case_key,role,duty,obligation) VALUES(?1,?2,?3,?4)",
        params![case, ROLE, work.duty, order.obligation_id()],
    )?;
    Ok(Admission::New)
}

// Only the authority's post-judgment path can stage a result. This commit
// survives a failed later publication. It supplies the entire original receipt,
// including the original evidence and Light execution provenance.
fn save_shadow_result(
    db: &Connection,
    order: &light::LightOrder,
    work: &Work,
    case: &str,
    receipt_id: &str,
    receipt: &RawValue,
) -> Result<()> {
    let saved = db.execute(
        "INSERT INTO shadow_results(case_key,role,duty,obligation,receipt_id,receipt)
         SELECT case_key,role,duty,obligation,?5,?6 FROM duties
         WHERE case_key=?1 AND role=?2 AND duty=?3 AND obligation=?4 AND receipt IS NULL",
        params![
            case,
            ROLE,
            work.duty,
            order.obligation_id(),
            receipt_id,
            receipt.get()
        ],
    )?;
    if saved != 1 {
        return Err("Shadow reservation missing before result commit".into());
    }
    Ok(())
}

// Publish and retire the saved result in the same IMMEDIATE transaction.
// Failure or process exit before commit leaves the result available at restart.
fn publish_shadow_result(
    tx: &rusqlite::Transaction<'_>,
    order: &light::LightOrder,
    work: &Work,
    case: &str,
) -> Result<Option<Box<RawValue>>> {
    let stored: Option<(String, String, String)> = tx
        .query_row(
            "SELECT obligation,receipt_id,receipt FROM shadow_results
         WHERE case_key=?1 AND role=?2 AND duty=?3",
            params![case, ROLE, work.duty],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((bound_obligation, id, original)) = stored else {
        return Ok(None);
    };
    // The original digest covered the sorted fields before receipt_id was attached.
    // Keep each field's original JSON bytes, including the court's decimal scores.
    let mut signed_fields: BTreeMap<&str, &RawValue> = serde_json::from_str(&original)?;
    signed_fields.remove("receipt_id");
    let receipt: Value = serde_json::from_str(&original)?;
    if bound_obligation != order.obligation_id()
        || receipt["receipt_id"].as_str() != Some(id.as_str())
        || digest("ESS-MAI/PoC001/E3/Shadow-receipt/v1", &signed_fields)?.hex() != id
        || receipt["authority"] != "Shadow"
        || receipt["role"] != ROLE
        || receipt["case"] != serde_json::to_value(order.case())?
        || receipt["cycle"] != order.case().cycle_id
        || receipt["duty"] != work.duty
        || receipt["obligation"] != bound_obligation
        || receipt["predecessor"] != serde_json::to_value(&work.after)?
        || receipt["package_sha256"]
            != digest("ESS-MAI/PoC001/E3/Shadow-package/v1", &work.package)?.hex()
    {
        return Err("saved Shadow result does not match its reservation".into());
    }
    let changed = tx.execute(
        "UPDATE duties SET receipt_id=?5, receipt=?6
         WHERE case_key=?1 AND role=?2 AND duty=?3 AND obligation=?4 AND receipt IS NULL",
        params![case, ROLE, work.duty, bound_obligation, id, original],
    )?;
    let retired = tx.execute(
        "DELETE FROM shadow_results WHERE case_key=?1 AND role=?2 AND duty=?3 AND receipt_id=?4",
        params![case, ROLE, work.duty, id],
    )?;
    if changed != 1 || retired != 1 {
        return Err("Shadow result publication incomplete".into());
    }
    Ok(Some(RawValue::from_string(original)?))
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn deliver(
    db: &mut Connection,
    policy: &TrustPolicy,
    catalog: &AuthenticatedCatalog,
    request: Request,
) -> Result<Reply> {
    let work = &request.work;
    if !valid_id(&work.duty) {
        return Err("invalid duty identifier".into());
    }
    if let Some(parent) = &work.after {
        if parent.len() != 64
            || !parent
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid predecessor receipt identifier".into());
        }
    }
    let package: shadow_court::CourtInput = serde_json::from_value(work.package.clone())?;
    package.validate()?;
    let work_hash = digest(
        "ESS-MAI/PoC001/E3/Light-work/v1",
        &(ROLE, &work.duty, &work.package, &work.after),
    )?;
    let expected = format!("shadow/final-verdict/{}", work_hash.hex());
    let policy_id = digest("ESS-MAI/PoC001/E3/host-policy/v1", policy)?.hex();
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_policy(&tx, &policy_id)?;
    // Check expiry after lock acquisition so waiting for another worker does not
    // let it admit stale evidence. Only the typed Light handoff enters Shadow.
    let admitted_at = now()?;
    let order = light::admit(&request.trigger, catalog, admitted_at, &expected)?;
    ensure_result_schema(&tx)?;
    let case = serde_json::to_string(order.case())?;
    let admission = reserve(&tx, &order, work, &case)?;
    tx.commit()?;
    match admission {
        Admission::Completed(receipt) => return Ok(Reply::Replayed { receipt }),
        Admission::Pending => return Ok(Reply::Pending { receipt: () }),
        Admission::Recovered(receipt) => return Ok(Reply::Recovered { receipt }),
        Admission::New => {}
    }
    let package_digest = digest("ESS-MAI/PoC001/E3/Shadow-package/v1", &work.package)?;
    let judgment = package.adjudicate(package_digest.0, admitted_at);
    let mut receipt = json!({
        "authority":"Shadow","role":ROLE,"duty":work.duty,"cycle":order.case().cycle_id,
        "case":order.case(),"obligation":order.obligation_id(),"predecessor":work.after,
        "light_execution_provenance":order.execution_provenance().hex(),
        "evidence_refs":request.trigger.evidence,"package_sha256":package_digest.hex(),
        "judgment":judgment
    });
    let receipt_id = digest("ESS-MAI/PoC001/E3/Shadow-receipt/v1", &receipt)?.hex();
    receipt["receipt_id"] = json!(receipt_id);
    let receipt = serde_json::value::to_raw_value(&receipt)?;
    save_shadow_result(db, &order, work, &case, &receipt_id, &receipt)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // An authenticated retry can publish between the two transactions. In both
    // cases the worker that entered the court reports its own exact receipt.
    match reserve(&tx, &order, work, &case)? {
        Admission::Recovered(saved) | Admission::Completed(saved)
            if saved.get() == receipt.get() => {}
        _ => return Err("Shadow result missing or changed during publication".into()),
    }
    tx.commit()?;
    Ok(Reply::Executed { receipt })
}

fn run() -> Result<Reply> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [init, db, policy] if init == "init" => {
            initialize(Path::new(db), &read_json(Path::new(policy))?)
        }
        [db, policy, registry, request] => {
            let policy: TrustPolicy = read_json(Path::new(policy))?;
            let catalog = AuthenticatedCatalog::new(read_json(Path::new(registry))?, &policy)?;
            deliver(
                &mut open_db(Path::new(db), false)?,
                &policy,
                &catalog,
                read_json(Path::new(request))?,
            )
        }
        _ => Err("usage: e3_reerole init DB POLICY | e3_reerole DB POLICY REGISTRY REQUEST".into()),
    }
}

fn main() -> ExitCode {
    match run().and_then(|reply| Ok(serde_json::to_string(&reply)?)) {
        Ok(result) => {
            println!("{result}");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("E3 refused: {reason}");
            ExitCode::FAILURE
        }
    }
}
