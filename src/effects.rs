//! Two local recording duties on one synthetic sample. The owner's SQLite
//! transaction binds each effect to its review and both mandate generations.
use crate::{label, last_review, record_issue, Result, State};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::{json, Value};

pub(crate) const ACCEPT: &str = "record-acceptance";
pub(crate) const EVIDENCE: &str = "record-evidence";

fn mandate(db: &Transaction<'_>, duty: &str) -> Result<(bool, i64)> {
    db.query_row(
        "SELECT enabled,epoch FROM effect_mandates WHERE duty=?1",
        [duty],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| "unknown recording duty".into())
}

pub(crate) fn scope(db: &Transaction<'_>, duty: &str, on: bool) -> Result<Value> {
    let (current, _) = mandate(db, duty)?;
    if current == on {
        return Ok(json!({"outcome":"ScopeUnchanged","duty":duty}));
    }
    db.execute(
        "UPDATE effect_mandates SET enabled=?1,epoch=epoch+1 WHERE duty=?2",
        params![on, duty],
    )?;
    Ok(json!({"outcome":"ScopeChanged","duty":duty}))
}

pub(crate) fn prepare(db: &Transaction<'_>, s: &State, ticket: &str, duty: &str) -> Result<Value> {
    label(ticket)?;
    let (enabled, duty_epoch) = mandate(db, duty)?;
    let prior: Option<String> = db
        .query_row("SELECT duty FROM permits WHERE name=?1", [ticket], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(existing) = prior {
        let outcome = if existing == duty {
            "PermitExists"
        } else {
            "PermitConflict"
        };
        return Ok(json!({"outcome":outcome,"duty":existing}));
    }
    let review = last_review(db)?;
    let reason = if !s.effect || !enabled {
        Some("EffectRevoked")
    } else {
        match review.as_ref() {
            None => Some("NoReview"),
            Some(r) if r.revision != s.revision => Some("StaleReview"),
            Some(r) if r.outcome != "Supported" => Some(r.outcome.as_str()),
            _ => None,
        }
    };
    if let Some(reason) = reason {
        let review_id = review.as_ref().map(|r| r.id).unwrap_or(0);
        let issue = if duty == ACCEPT && duty_epoch == 0 {
            // Preserve the identity of a previously witnessed schema-1 refusal.
            format!("prepare-{}-{}-{review_id}-{reason}", s.epoch, s.revision)
        } else {
            format!(
                "prepare-{duty}-{}-{duty_epoch}-{}-{review_id}-{reason}",
                s.epoch, s.revision
            )
        };
        record_issue(db, &issue, reason)?;
        return Ok(json!({"outcome":reason,"duty":duty,"issue":issue}));
    }
    let id = review.ok_or("eligible review missing")?.id;
    db.execute("INSERT INTO permits(name,duty,epoch,duty_epoch,revision,review_id) VALUES (?1,?2,?3,?4,?5,?6)",
        params![ticket,duty,s.epoch,duty_epoch,s.revision,id])?;
    Ok(json!({"outcome":"Prepared","review_id":id,"duty":duty}))
}

struct Permit {
    duty: String,
    epoch: i64,
    duty_epoch: i64,
    revision: i64,
    review_id: i64,
}

fn receipt(db: &Transaction<'_>, duty: &str, legacy: bool) -> Result<Option<Value>> {
    let query = if legacy {
        "SELECT case_id,object_id,duty,permit,epoch,0,revision,review_id FROM effects
         WHERE case_id='case-001' AND object_id='sample-7' AND duty=?1"
    } else {
        "SELECT case_id,object_id,duty,permit,epoch,duty_epoch,revision,review_id FROM effects
         WHERE case_id='case-001' AND object_id='sample-7' AND duty=?1"
    };
    Ok(db
        .query_row(query, [duty], |r| {
            Ok(json!({
                "case_id":r.get::<_,String>(0)?, "object_id":r.get::<_,String>(1)?,
                "duty":r.get::<_,String>(2)?, "permit":r.get::<_,String>(3)?,
                "epoch":r.get::<_,i64>(4)?, "duty_epoch":r.get::<_,i64>(5)?,
                "revision":r.get::<_,i64>(6)?, "review_id":r.get::<_,i64>(7)?
            }))
        })
        .optional()?)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Inspect,
    Commit,
}

pub(crate) fn resolve(
    db: &Transaction<'_>,
    s: &State,
    ticket: &str,
    action: Action,
    legacy: bool,
) -> Result<Value> {
    label(ticket)?;
    let query = if legacy {
        "SELECT 'record-acceptance',epoch,0,revision,review_id FROM permits WHERE name=?1"
    } else {
        "SELECT duty,epoch,duty_epoch,revision,review_id FROM permits WHERE name=?1"
    };
    let permit = db
        .query_row(query, [ticket], |r| {
            Ok(Permit {
                duty: r.get(0)?,
                epoch: r.get(1)?,
                duty_epoch: r.get(2)?,
                revision: r.get(3)?,
                review_id: r.get(4)?,
            })
        })
        .optional()?;
    let Some(p) = permit else {
        if action == Action::Commit {
            record_issue(
                db,
                &format!("unknown-{ticket}-{}-{}", s.epoch, s.revision),
                "UnknownPermit",
            )?;
        }
        return Ok(json!({"outcome":"UnknownPermit"}));
    };
    // A committed effect is a historical fact even if its mandate has since expired.
    if let Some(existing) = receipt(db, &p.duty, legacy)? {
        return Ok(
            json!({"outcome":"AlreadyRecorded","original_permit":existing["permit"],"receipt":existing}),
        );
    }
    let (enabled, generation) = if legacy {
        (true, 0)
    } else {
        mandate(db, &p.duty)?
    };
    let review = last_review(db)?.ok_or("permit lost its review")?;
    let reason = if !s.effect || !enabled || s.epoch != p.epoch || generation != p.duty_epoch {
        Some("StaleAuthority")
    } else if s.revision != p.revision {
        Some("StaleRevision")
    } else if review.id != p.review_id
        || review.revision != p.revision
        || review.outcome != "Supported"
    {
        Some("EvidenceChanged")
    } else {
        None
    };
    if let Some(reason) = reason {
        let issue = if p.duty == ACCEPT && generation == 0 {
            format!(
                "commit-{ticket}-{}-{}-{}-{reason}",
                s.epoch, s.revision, review.id
            )
        } else {
            format!(
                "commit-{}-{ticket}-{}-{generation}-{}-{}-{reason}",
                p.duty, s.epoch, s.revision, review.id
            )
        };
        if action == Action::Commit {
            record_issue(db, &issue, reason)?;
            return Ok(json!({"outcome":reason,"duty":p.duty,"issue":issue}));
        }
        return Ok(json!({"outcome":reason,"duty":p.duty}));
    }
    if action == Action::Inspect {
        return Ok(json!({"outcome":"Prepared","duty":p.duty,"review_id":p.review_id}));
    }
    db.execute(
        "INSERT INTO effects(case_id,object_id,duty,permit,epoch,duty_epoch,revision,review_id)
        VALUES ('case-001','sample-7',?1,?2,?3,?4,?5,?6)",
        params![
            p.duty,
            ticket,
            p.epoch,
            p.duty_epoch,
            p.revision,
            p.review_id
        ],
    )?;
    let original = receipt(db, &p.duty, false)?.ok_or("effect missing after insert")?;
    Ok(json!({"outcome":"Recorded","original_permit":ticket,"receipt":original}))
}
