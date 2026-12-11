//! Host authentication. A MAC authenticates a record under a configured key;
//! it does not establish scientific truth or independence of its issuer.
//! Provision the policy separately from untrusted requests. All holders of an
//! HMAC key can issue records: this is a shared-trust adapter, not a signature PKI.
use crate::common::*;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::{BTreeMap, BTreeSet};

const DOMAIN: &[u8] = b"ESS-MAI/authenticated-evidence/hmac-sha256/v1";

/// Do not log this value. The host must supply a protected, separately provisioned
/// policy file. `key` must contain 32 cryptographically random bytes in deployment.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IssuerPolicy {
    pub issuer: String,
    pub key_id: String,
    pub key: [u8; 32],
    pub roles: BTreeSet<EvidenceRole>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrustPolicy {
    pub issuers: Vec<IssuerPolicy>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatedRecord {
    pub key_id: String,
    pub record: EvidenceRecord,
    pub mac: Digest32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatedRegistry {
    pub records: Vec<AuthenticatedRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticationError {
    InvalidPolicy,
    UnknownKey,
    RoleNotAuthorized,
    InvalidMac,
    Evidence(EvidenceError),
}
impl std::fmt::Display for AuthenticationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for AuthenticationError {}
impl From<EvidenceError> for AuthenticationError {
    fn from(value: EvidenceError) -> Self {
        Self::Evidence(value)
    }
}

fn policy_valid(p: &IssuerPolicy) -> bool {
    valid_id(&p.issuer) && valid_id(&p.key_id) && p.key != [0; 32] && !p.roles.is_empty()
}

fn record_mac(
    record: &EvidenceRecord,
    key_id: &str,
    key: &[u8; 32],
) -> Result<Hmac<Sha256>, AuthenticationError> {
    record.validate()?;
    let mut mac =
        Hmac::<Sha256>::new_from_slice(key).map_err(|_| AuthenticationError::InvalidPolicy)?;
    mac.update(DOMAIN);
    mac.update(
        &digest(
            "ESS-MAI/authenticated-evidence/payload/v1",
            &(key_id, record),
        )?
        .0,
    );
    Ok(mac)
}

/// Issuer-side utility. Authentication is not scientific review. Call only after
/// the authorized source has completed its independent checks.
pub fn authenticate_record(
    record: EvidenceRecord,
    policy: &IssuerPolicy,
) -> Result<AuthenticatedRecord, AuthenticationError> {
    if !policy_valid(policy) || record.issuer != policy.issuer {
        return Err(AuthenticationError::InvalidPolicy);
    }
    if !policy.roles.contains(&record.role) {
        return Err(AuthenticationError::RoleNotAuthorized);
    }
    let mac = record_mac(&record, &policy.key_id, &policy.key)?
        .finalize()
        .into_bytes();
    Ok(AuthenticatedRecord {
        key_id: policy.key_id.clone(),
        record,
        mac: Digest32(mac.into()),
    })
}

/// Immutable authenticated snapshot. Rebuild on policy rotation/revocation;
/// an already-created snapshot cannot observe external policy changes.
pub struct AuthenticatedCatalog {
    catalog: EvidenceCatalog,
}
impl AuthenticatedCatalog {
    pub fn new(
        registry: AuthenticatedRegistry,
        policy: &TrustPolicy,
    ) -> Result<Self, AuthenticationError> {
        if policy.issuers.is_empty()
            || policy.issuers.len() > MAX_ITEMS
            || registry.records.len() > MAX_RECORDS
        {
            return Err(AuthenticationError::InvalidPolicy);
        }
        let mut keys = BTreeMap::new();
        let mut issuers = BTreeSet::new();
        for p in &policy.issuers {
            if !policy_valid(p)
                || keys
                    .insert((p.issuer.as_str(), p.key_id.as_str()), p)
                    .is_some()
            {
                return Err(AuthenticationError::InvalidPolicy);
            }
            issuers.insert(p.issuer.clone());
        }
        let mut records = Vec::with_capacity(registry.records.len());
        for authenticated in registry.records {
            let p = keys
                .get(&(
                    authenticated.record.issuer.as_str(),
                    authenticated.key_id.as_str(),
                ))
                .ok_or(AuthenticationError::UnknownKey)?;
            if !p.roles.contains(&authenticated.record.role) {
                return Err(AuthenticationError::RoleNotAuthorized);
            }
            record_mac(&authenticated.record, &authenticated.key_id, &p.key)?
                .verify_slice(&authenticated.mac.0)
                .map_err(|_| AuthenticationError::InvalidMac)?;
            records.push(authenticated.record);
        }
        Ok(Self {
            catalog: EvidenceCatalog::new(records, issuers)?,
        })
    }
}
impl EvidenceVerifier for AuthenticatedCatalog {
    fn verify(
        &self,
        reference: &EvidenceRef,
        case: &CaseIdentity,
        role: EvidenceRole,
        claim: Digest32,
        now: u64,
    ) -> Result<(), EvidenceError> {
        self.catalog.verify(reference, case, role, claim, now)
    }
}
