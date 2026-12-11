//! Converts an admitted E3 evidence record into the phase 015 Shadow court's typed input.
use crate::lab_contracts::{
    evidence::{EvidenceKind, EvidencePackage},
    pressure::{PressureReport, PressureSource},
    trl::TrlEvidence,
    trust::TrustContext,
    verdict::LabVerdict,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "inherited_shadow/shadow_courts.rs"]
mod shadow_courts;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProofKind {
    Reasoned,
    Documented,
    Operational,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CourtInput {
    pub(crate) claim_id: u64,
    pub(crate) claim: String,
    pub(crate) reasoning: String,
    pub(crate) trl_level: u8,
    pub(crate) trl_passed: bool,
    pub(crate) confidence: f32,
    pub(crate) cross_domain_tested: bool,
    pub(crate) pressure_survived: u8,
    pub(crate) pressure_path: String,
    pub(crate) weakness_score: f32,
    pub(crate) contradiction_score: f32,
    pub(crate) failure_modes: Vec<String>,
    pub(crate) evidence_chain: Vec<String>,
    pub(crate) cross_domain_checks: Vec<String>,
    pub(crate) kind: ProofKind,
}

impl CourtInput {
    pub(crate) fn validate(&self) -> Result<(), String> {
        fn valid_text(value: &str, limit: usize) -> bool {
            !value.trim().is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
        }
        if !valid_text(&self.claim, 1024) || !valid_text(&self.reasoning, 4096) {
            return Err("invalid claim or reasoning".into());
        }
        // The parent court accepts absent pressure as evidence of an unmet condition.
        if !self.pressure_path.is_empty() && !valid_text(&self.pressure_path, 1024) {
            return Err("invalid pressure reference".into());
        }
        if self.trl_level > 4 || self.pressure_survived > 3 {
            return Err("evidence level outside the parent contract".into());
        }
        if [
            self.confidence,
            self.weakness_score,
            self.contradiction_score,
        ]
        .iter()
        .any(|score| !(0.0..=1.0).contains(score))
        {
            return Err("evidence score outside [0,1]".into());
        }
        for rows in [
            &self.failure_modes,
            &self.evidence_chain,
            &self.cross_domain_checks,
        ] {
            if rows.len() > 32 || rows.iter().any(|value| !valid_text(value, 512)) {
                return Err("invalid evidence list".into());
            }
        }
        Ok(())
    }

    /// The caller supplies the authenticated review digest and the host timestamp.
    /// Empty history and unused TRL fields retain their parent defaults.
    pub(crate) fn adjudicate(&self, evidence_digest: [u8; 32], recorded_at: u64) -> Value {
        let mut trl = TrlEvidence::pending(self.claim_id);
        trl.trl_level = self.trl_level;
        trl.trl_passed = self.trl_passed;
        trl.cross_domain_tested = self.cross_domain_tested;
        trl.confidence = self.confidence;
        trl.pressure_applied = !self.pressure_path.is_empty();
        trl.evidence_hash = evidence_digest;

        let mut pressure = PressureReport::none(self.claim_id, PressureSource::QuantumNpro);
        pressure.pressure_path = self.pressure_path.clone();
        pressure.survived_level = self.pressure_survived;
        pressure.weakness_score = self.weakness_score;
        pressure.contradiction_score = self.contradiction_score;
        pressure.failure_modes = self.failure_modes.clone();

        let evidence = EvidencePackage {
            claim_id: self.claim_id,
            claim: self.claim.clone(),
            reasoning: self.reasoning.clone(),
            trl_evidence: trl,
            trust_context: TrustContext::empty(self.claim_id, "poc001-e3".into()),
            pressure_report: pressure,
            evidence_chain: self.evidence_chain.clone(),
            cross_domain_checks: self.cross_domain_checks.clone(),
            kind: match self.kind {
                ProofKind::Reasoned => EvidenceKind::Reasoned,
                ProofKind::Documented => EvidenceKind::Documented,
                ProofKind::Operational => EvidenceKind::Operational,
            },
        };
        let result = shadow_courts::FinalVerdictCourt::adjudicate(&evidence, recorded_at);
        let ledger = &result.ledger_entry;
        let verdict = match &result.verdict {
            LabVerdict::Accepted { trl, state, reason } => json!({
                "status": result.verdict.label(), "trl": trl, "state": state.label(), "reason": reason
            }),
            LabVerdict::Rejected { reason, weaknesses } => json!({
                "status": result.verdict.label(), "reason": reason, "weaknesses": weaknesses
            }),
            LabVerdict::NeedsMoreEvidence { missing } => json!({
                "status": result.verdict.label(), "missing": missing
            }),
        };
        let negative = result.negative_record.as_ref().map(|record| {
            json!({
                "claim_id": record.claim_id, "failure_reason": record.failure_reason,
                "pressure_path": record.pressure_path, "verified_by_shadow": record.verified_by_shadow,
                "access_count": record.access_count, "recorded_at": record.recorded_at
            })
        });
        json!({
            "accepted": result.verdict.is_accepted(),
            "state": result.state.label(),
            "verdict": verdict,
            "ledger": {
                "claim_id": ledger.claim_id, "state": ledger.state.label(),
                "evidence_hash": ledger.evidence_hash, "pressure_score": ledger.pressure_score,
                "cross_domain_score": ledger.cross_domain_score,
                "final_verdict": ledger.final_verdict, "recorded_at": ledger.recorded_at
            },
            "negative_record": negative
        })
    }
}
