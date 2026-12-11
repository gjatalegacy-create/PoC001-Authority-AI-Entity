//! The PoC's Light entry receives a verified requirement and checks the job binding.
//! Shadow owns durable admission and all verification results.
use crate::common::{CaseIdentity, Digest32};
use crate::inherited_noi::authenticated::AuthenticatedCatalog;
use crate::inherited_noi::zero_noi::{
    activate, handoff_checked, LightAcknowledgement, LightTriggerConsumer, ZeroNoiInput,
    ZeroNoiOutcome, ZeroNoiTrigger,
};

/// Only a completed, revalidated handoff in this module can produce this order.
pub(super) struct LightOrder {
    acknowledgement: LightAcknowledgement,
    obligation_id: String,
}

impl LightOrder {
    pub(super) fn case(&self) -> &CaseIdentity {
        &self.acknowledgement.case
    }

    pub(super) fn execution_provenance(&self) -> Digest32 {
        self.acknowledgement.execution_provenance
    }

    pub(super) fn obligation_id(&self) -> &str {
        &self.obligation_id
    }
}

/// The caller derives this binding from the addressed court, duty and exact input.
struct LightIntake<'a> {
    expected_obligation: &'a str,
}

impl LightTriggerConsumer for LightIntake<'_> {
    type Error = &'static str;

    fn receive_trigger(
        &mut self,
        trigger: &ZeroNoiTrigger,
    ) -> Result<LightAcknowledgement, Self::Error> {
        if trigger.obligation_id() != self.expected_obligation {
            return Err("LIGHT_DUTY_BINDING_MISMATCH");
        }
        Ok(LightAcknowledgement {
            case: trigger.case().clone(),
            execution_provenance: trigger.execution_provenance(),
        })
    }
}

pub(super) fn admit(
    input: &ZeroNoiInput,
    catalog: &AuthenticatedCatalog,
    now: u64,
    expected_obligation: &str,
) -> Result<LightOrder, String> {
    let trigger = match activate(input, catalog, now) {
        ZeroNoiOutcome::Triggered(trigger) => trigger,
        ZeroNoiOutcome::Refused(reason) => return Err(format!("ZERO_NOI_REFUSED {reason:?}")),
    };
    let mut intake = LightIntake {
        expected_obligation,
    };
    let acknowledgement = handoff_checked(&trigger, input, catalog, now, &mut intake)
        .map_err(|reason| format!("LIGHT_HANDOFF_REFUSED {reason:?}"))?;
    Ok(LightOrder {
        acknowledgement,
        obligation_id: trigger.obligation_id().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{EvidenceRecord, EvidenceRole};
    use crate::inherited_noi::authenticated::{
        authenticate_record, AuthenticatedRegistry, IssuerPolicy, TrustPolicy,
    };
    use crate::inherited_noi::zero_noi::requirement_claim;
    use std::collections::BTreeSet;

    // A test-only issuer signs the assignment. It never supplies a Shadow conclusion.
    fn fixture() -> (ZeroNoiInput, AuthenticatedCatalog) {
        let issuer = IssuerPolicy {
            issuer: "test-authority".into(),
            key_id: "test-key".into(),
            key: [19; 32],
            roles: BTreeSet::from([EvidenceRole::ConfrontationRequirement]),
        };
        let mut input = ZeroNoiInput {
            case: CaseIdentity {
                cycle_id: "test-cycle".into(),
                scope: "test-shadow".into(),
                revision: 0,
                i0_digest: Digest32::of_bytes(b"original"),
                law_digest: Digest32::of_bytes(b"law"),
            },
            obligation_id: "test-duty-A".into(),
            active: true,
            unmet: true,
            evidence: vec![],
        };
        let record = EvidenceRecord {
            record_id: "authorized-assignment".into(),
            case: input.case.clone(),
            role: EvidenceRole::ConfrontationRequirement,
            issuer: issuer.issuer.clone(),
            claim_digest: requirement_claim(&input).unwrap(),
            issued_at: 10,
            expires_at: 20,
        };
        input.evidence.push(record.reference().unwrap());
        let signed = authenticate_record(record, &issuer).unwrap();
        let catalog = AuthenticatedCatalog::new(
            AuthenticatedRegistry {
                records: vec![signed],
            },
            &TrustPolicy {
                issuers: vec![issuer],
            },
        )
        .unwrap();
        (input, catalog)
    }

    #[test]
    fn light_receives_only_the_duty_bound_by_the_caller() {
        let (input, catalog) = fixture();
        let admitted = admit(&input, &catalog, 10, "test-duty-A").unwrap();
        assert_eq!(admitted.case(), &input.case);
        assert_eq!(admitted.obligation_id(), input.obligation_id);
        assert!(!admitted.execution_provenance().is_zero());
        assert!(matches!(admit(&input, &catalog, 12, "test-duty-B"),
            Err(reason) if reason.contains("LIGHT_DUTY_BINDING_MISMATCH")));
    }

    #[test]
    fn expired_or_retargeted_evidence_never_yields_a_light_order() {
        let (mut input, catalog) = fixture();
        assert!(matches!(admit(&input, &catalog, 20, "test-duty-A"),
            Err(reason) if reason.starts_with("ZERO_NOI_REFUSED")));
        input.case.revision += 1;
        assert!(matches!(admit(&input, &catalog, 11, "test-duty-A"),
            Err(reason) if reason.starts_with("ZERO_NOI_REFUSED")));
    }
}
