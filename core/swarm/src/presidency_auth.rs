//! Signed presidency decisions; trusted verification keys are supplied by the caller.
use crate::{proposal, Database};
use chrono::Utc;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::Serialize;
use sqlx::{Row, Sqlite, Transaction};

const DOMAIN: &[u8] = b"ale-swarm-presidency-decision-v1\0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Rejected,
    RevisionRequested,
}

impl Decision {
    fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::RevisionRequested => "revision_requested",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            "revision_requested" => Some(Self::RevisionRequested),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecisionClaims {
    pub proposal_id: String,
    pub revision: i64,
    pub fingerprint: String,
    pub decision: Decision,
    pub operator: String,
    pub reason: String,
    pub decided_at: i64,
    pub expires_at: Option<i64>,
    pub environment: String,
}

#[derive(Debug, Clone)]
pub struct SignedDecision {
    pub claims: DecisionClaims,
    pub signature: [u8; 64],
}

#[derive(Debug, thiserror::Error)]
pub enum PresidencyAuthError {
    #[error("Invalid presidency decision: {0}")]
    Invalid(&'static str),
    #[error("Decision signature is invalid or signer is not trusted")]
    Unauthorized,
    #[error("Proposal is missing, changed, already decided, or not current")]
    Conflict,
    #[error("Proposal content integrity check failed")]
    Integrity,
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("Proposal content cannot be decoded: {0}")]
    Serialization(#[from] serde_json::Error),
}

/// Signing is kept separate from authorization; callers must hold the key outside SQLite.
pub struct DecisionSigner {
    operator: String,
    environment: String,
    key: SigningKey,
}

impl DecisionSigner {
    pub fn new(
        operator: impl Into<String>,
        environment: impl Into<String>,
        key: SigningKey,
    ) -> Result<Self, PresidencyAuthError> {
        let operator = operator.into();
        let environment = environment.into();
        validate_text(&operator, 128)?;
        validate_text(&environment, 128)?;
        Ok(Self {
            operator,
            environment,
            key,
        })
    }

    pub fn sign(&self, claims: DecisionClaims) -> Result<SignedDecision, PresidencyAuthError> {
        validate_claims(&claims, Utc::now().timestamp())?;
        if claims.operator != self.operator || claims.environment != self.environment {
            return Err(PresidencyAuthError::Unauthorized);
        }
        let signature = self.key.sign(&payload(&claims));
        Ok(SignedDecision {
            claims,
            signature: signature.to_bytes(),
        })
    }
}

/// The trusted operator/key pair is configuration supplied outside the database.
pub struct DecisionVerifier {
    operator: String,
    environment: String,
    key: VerifyingKey,
}

impl DecisionVerifier {
    pub fn new(
        operator: impl Into<String>,
        environment: impl Into<String>,
        key: VerifyingKey,
    ) -> Result<Self, PresidencyAuthError> {
        let operator = operator.into();
        let environment = environment.into();
        validate_text(&operator, 128)?;
        validate_text(&environment, 128)?;
        Ok(Self {
            operator,
            environment,
            key,
        })
    }

    pub async fn record(
        &self,
        db: &Database,
        signed: &SignedDecision,
    ) -> Result<(), PresidencyAuthError> {
        let claims = &signed.claims;
        validate_claims(claims, Utc::now().timestamp())?;
        if claims.operator != self.operator || claims.environment != self.environment {
            return Err(PresidencyAuthError::Unauthorized);
        }
        let signature = Signature::from_bytes(&signed.signature);
        self.key
            .verify_strict(&payload(claims), &signature)
            .map_err(|_| PresidencyAuthError::Unauthorized)?;

        let mut tx = db.pool().begin().await?;
        let row = sqlx::query(
            "SELECT fingerprint, content FROM proposals
             WHERE id = ? AND revision = ?
             AND revision = (SELECT MAX(revision) FROM proposals WHERE id = ?)",
        )
        .bind(&claims.proposal_id)
        .bind(claims.revision)
        .bind(&claims.proposal_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(PresidencyAuthError::Conflict)?;
        let stored_fingerprint: String = row.try_get("fingerprint")?;
        let content: String = row.try_get("content")?;
        if stored_fingerprint != claims.fingerprint
            || proposal::fingerprint(&claims.proposal_id, claims.revision, &content)
                != stored_fingerprint
        {
            return Err(PresidencyAuthError::Integrity);
        }
        let content: proposal::ProposalContent = serde_json::from_str(&content)?;
        if claims.operator == content.agent_id
            || content
                .involved_agents
                .iter()
                .any(|agent| agent == &claims.operator)
        {
            return Err(PresidencyAuthError::Unauthorized);
        }

        let updated = sqlx::query(
            "UPDATE proposals SET state = ?, expires_at = ?
             WHERE id = ? AND revision = ? AND fingerprint = ? AND state = 'pending'
             AND revision = (SELECT MAX(revision) FROM proposals WHERE id = ?)",
        )
        .bind(claims.decision.as_str())
        .bind(claims.expires_at)
        .bind(&claims.proposal_id)
        .bind(claims.revision)
        .bind(&claims.fingerprint)
        .bind(&claims.proposal_id)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(PresidencyAuthError::Conflict);
        }

        sqlx::query(
            "INSERT INTO signed_proposal_decisions
             (proposal_id, revision, fingerprint, decision, operator, reason, decided_at,
              expires_at, environment, signature)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&claims.proposal_id)
        .bind(claims.revision)
        .bind(&claims.fingerprint)
        .bind(claims.decision.as_str())
        .bind(&claims.operator)
        .bind(&claims.reason)
        .bind(claims.decided_at)
        .bind(claims.expires_at)
        .bind(&claims.environment)
        .bind(signed.signature.as_slice())
        .execute(&mut *tx)
        .await?;

        let details = serde_json::to_string(&AuditDetails {
            proposal_id: &claims.proposal_id,
            revision: claims.revision,
            fingerprint: &claims.fingerprint,
            decision: claims.decision.as_str(),
            operator: &claims.operator,
            reason: &claims.reason,
            decided_at: claims.decided_at,
            expires_at: claims.expires_at,
            environment: &claims.environment,
            signature: hex::encode(signed.signature),
        })?;
        sqlx::query(
            "INSERT INTO audit_log
             (timestamp, from_node, to_node, event_type, message_id, details)
             VALUES (?, ?, NULL, 'presidency_decision_signed', ?, ?)",
        )
        .bind(Utc::now().to_rfc3339())
        .bind(&claims.operator)
        .bind(format!("{}:{}", claims.proposal_id, claims.revision))
        .bind(details)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Advisory verification using its own transaction. The result does not
    /// protect a subsequent operation from changes to the approval.
    pub async fn verify_current_approval(
        &self,
        db: &Database,
        proposal_id: &str,
    ) -> Result<DecisionClaims, PresidencyAuthError> {
        validate_text(proposal_id, 128)?;
        let mut tx = db.pool().begin().await?;
        let claims = self
            .verify_current_approval_in_tx(&mut tx, proposal_id)
            .await?;
        tx.commit().await?;
        Ok(claims)
    }

    /// Verifies the current signed, unexpired approval within the caller's
    /// transaction. The caller retains responsibility for locking, subsequent
    /// operations, and committing or rolling back the transaction.
    pub async fn verify_current_approval_in_tx(
        &self,
        tx: &mut Transaction<'_, Sqlite>,
        proposal_id: &str,
    ) -> Result<DecisionClaims, PresidencyAuthError> {
        validate_text(proposal_id, 128)?;

        let proposal_row = sqlx::query(
            "SELECT p.revision, p.fingerprint, p.content, p.state, p.expires_at
             FROM proposals p
             WHERE p.id = ?
             AND p.revision = (SELECT MAX(revision) FROM proposals WHERE id = ?)",
        )
        .bind(proposal_id)
        .bind(proposal_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(PresidencyAuthError::Conflict)?;

        let revision: i64 = proposal_row.try_get("revision")?;
        let fingerprint: String = proposal_row.try_get("fingerprint")?;
        let content: String = proposal_row.try_get("content")?;
        let state: String = proposal_row.try_get("state")?;
        let proposal_expires_at: Option<i64> = proposal_row.try_get("expires_at")?;
        if revision <= 0 || proposal::fingerprint(proposal_id, revision, &content) != fingerprint {
            return Err(PresidencyAuthError::Integrity);
        }
        let content: proposal::ProposalContent = serde_json::from_str(&content)?;
        if state != "approved" {
            return Err(PresidencyAuthError::Conflict);
        }
        let has_legacy_decision: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM proposal_decisions
             WHERE proposal_id = ? AND revision = ?)",
        )
        .bind(proposal_id)
        .bind(revision)
        .fetch_one(&mut **tx)
        .await?;
        if has_legacy_decision {
            return Err(PresidencyAuthError::Integrity);
        }

        let decision_rows = sqlx::query(
            "SELECT fingerprint, decision, operator, reason, decided_at, expires_at,
                    environment, signature
             FROM signed_proposal_decisions
             WHERE proposal_id = ? AND revision = ?",
        )
        .bind(proposal_id)
        .bind(revision)
        .fetch_all(&mut **tx)
        .await?;
        if decision_rows.len() != 1 {
            return Err(PresidencyAuthError::Integrity);
        }

        let decision_row = &decision_rows[0];
        let signed_fingerprint: String = decision_row.try_get("fingerprint")?;
        let decision: String = decision_row.try_get("decision")?;
        let operator: String = decision_row.try_get("operator")?;
        let reason: String = decision_row.try_get("reason")?;
        let decided_at: i64 = decision_row.try_get("decided_at")?;
        let expires_at: Option<i64> = decision_row.try_get("expires_at")?;
        let environment: String = decision_row.try_get("environment")?;
        let signature: Vec<u8> = decision_row.try_get("signature")?;

        if signed_fingerprint != fingerprint
            || decision != Decision::Approved.as_str()
            || proposal_expires_at != expires_at
        {
            return Err(PresidencyAuthError::Integrity);
        }
        if operator != self.operator || environment != self.environment {
            return Err(PresidencyAuthError::Unauthorized);
        }
        if operator == content.agent_id
            || content
                .involved_agents
                .iter()
                .any(|agent| agent == &operator)
        {
            return Err(PresidencyAuthError::Unauthorized);
        }

        let claims = DecisionClaims {
            proposal_id: proposal_id.to_owned(),
            revision,
            fingerprint,
            decision: Decision::parse(&decision).ok_or(PresidencyAuthError::Integrity)?,
            operator,
            reason,
            decided_at,
            expires_at,
            environment,
        };
        validate_claims(&claims, Utc::now().timestamp())
            .map_err(|_| PresidencyAuthError::Integrity)?;
        let signature: [u8; 64] = signature
            .as_slice()
            .try_into()
            .map_err(|_| PresidencyAuthError::Integrity)?;
        self.key
            .verify_strict(&payload(&claims), &Signature::from_bytes(&signature))
            .map_err(|_| PresidencyAuthError::Integrity)?;

        Ok(claims)
    }
}

#[derive(Serialize)]
struct AuditDetails<'a> {
    proposal_id: &'a str,
    revision: i64,
    fingerprint: &'a str,
    decision: &'a str,
    operator: &'a str,
    reason: &'a str,
    decided_at: i64,
    expires_at: Option<i64>,
    environment: &'a str,
    signature: String,
}

fn validate_text(value: &str, max_len: usize) -> Result<(), PresidencyAuthError> {
    if value.trim().is_empty() || value.len() > max_len || value.contains('\0') {
        return Err(PresidencyAuthError::Invalid(
            "missing or oversized text field",
        ));
    }
    Ok(())
}

fn validate_claims(claims: &DecisionClaims, now: i64) -> Result<(), PresidencyAuthError> {
    validate_text(&claims.proposal_id, 128)?;
    validate_text(&claims.operator, 128)?;
    validate_text(&claims.reason, 4096)?;
    validate_text(&claims.environment, 128)?;
    if claims.revision <= 0
        || claims.fingerprint.len() != 64
        || hex::decode(&claims.fingerprint).is_err()
        || claims.decided_at > now
    {
        return Err(PresidencyAuthError::Invalid(
            "invalid proposal revision, SHA256 fingerprint or decision time",
        ));
    }
    if claims.decision == Decision::Approved
        && !claims.expires_at.is_some_and(|expires_at| expires_at > now)
    {
        return Err(PresidencyAuthError::Invalid(
            "approval requires a future expiration",
        ));
    }
    if claims.decision != Decision::Approved && claims.expires_at.is_some() {
        return Err(PresidencyAuthError::Invalid(
            "expiration is only valid for approvals",
        ));
    }
    Ok(())
}

fn payload(claims: &DecisionClaims) -> Vec<u8> {
    fn add_text(payload: &mut Vec<u8>, value: &str) {
        payload.extend_from_slice(&(value.len() as u64).to_be_bytes());
        payload.extend_from_slice(value.as_bytes());
    }

    let mut payload = DOMAIN.to_vec();
    add_text(&mut payload, &claims.proposal_id);
    payload.extend_from_slice(&claims.revision.to_be_bytes());
    add_text(&mut payload, &claims.fingerprint);
    add_text(&mut payload, claims.decision.as_str());
    add_text(&mut payload, &claims.operator);
    add_text(&mut payload, &claims.reason);
    payload.extend_from_slice(&claims.decided_at.to_be_bytes());
    match claims.expires_at {
        Some(expires_at) => {
            payload.push(1);
            payload.extend_from_slice(&expires_at.to_be_bytes());
        }
        None => payload.push(0),
    }
    add_text(&mut payload, &claims.environment);
    payload
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{proposal, Database, Registry};
    use rand::RngCore;

    async fn setup() -> (Database, proposal::Proposal) {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db.clone());
        let project = registry.create_project("test").await.unwrap();
        let agent = registry.register_agent(&project.id, "test").await.unwrap();
        let proposal = proposal::submit(
            &db,
            proposal::ProposalContent {
                agent_id: agent.id,
                project_id: project.id,
                involved_agents: Vec::new(),
                objective: "objective".into(),
                motivation: "motivation".into(),
                risks: "risks".into(),
                paths: vec!["/example".into()],
                actions: vec!["review".into()],
            },
            None,
        )
        .await
        .unwrap();
        (db, proposal)
    }

    fn signer_verifier() -> (DecisionSigner, DecisionVerifier, SigningKey) {
        let signing_key = temporary_signing_key();
        let verifying_key = signing_key.verifying_key();
        (
            DecisionSigner::new("trusted-operator", "test", signing_key.clone()).unwrap(),
            DecisionVerifier::new("trusted-operator", "test", verifying_key).unwrap(),
            signing_key,
        )
    }

    fn temporary_signing_key() -> SigningKey {
        let mut bytes = [0; 32];
        let mut rng = rand::rngs::OsRng;
        rng.fill_bytes(&mut bytes);
        SigningKey::from_bytes(&bytes)
    }

    fn claims(proposal: &proposal::Proposal) -> DecisionClaims {
        DecisionClaims {
            proposal_id: proposal.id.clone(),
            revision: proposal.revision,
            fingerprint: proposal.fingerprint.clone(),
            decision: Decision::Approved,
            operator: "trusted-operator".into(),
            reason: "reviewed".into(),
            decided_at: Utc::now().timestamp(),
            expires_at: Some(Utc::now().timestamp() + 300),
            environment: "test".into(),
        }
    }

    #[tokio::test]
    async fn signed_decision_and_audit_are_recorded_atomically() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        verifier.record(&db, &signed).await.unwrap();

        let rows: (i64, i64) = sqlx::query_as(
            "SELECT
                (SELECT COUNT(*) FROM signed_proposal_decisions),
                (SELECT COUNT(*) FROM audit_log WHERE event_type = 'presidency_decision_signed')",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(rows, (1, 1));
        assert_eq!(
            proposal::get(&db, &proposal.id).await.unwrap().state,
            "unverified_approved"
        );
    }

    #[tokio::test]
    async fn verifies_only_current_approval_signed_by_the_trusted_key() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        verifier.record(&db, &signed).await.unwrap();

        let verified = verifier
            .verify_current_approval(&db, &proposal.id)
            .await
            .unwrap();
        assert_eq!(verified.decision, Decision::Approved);
        assert_eq!(verified.fingerprint, proposal.fingerprint);
        assert_eq!(verified.environment, "test");

        let untrusted = DecisionVerifier::new(
            "trusted-operator",
            "test",
            temporary_signing_key().verifying_key(),
        )
        .unwrap();
        assert!(untrusted
            .verify_current_approval(&db, &proposal.id)
            .await
            .is_err());
        let wrong_environment =
            DecisionVerifier::new("trusted-operator", "production", verifier.key).unwrap();
        assert!(wrong_environment
            .verify_current_approval(&db, &proposal.id)
            .await
            .is_err());

        sqlx::query("UPDATE proposals SET state = 'rejected' WHERE id = ?")
            .bind(&proposal.id)
            .execute(db.pool())
            .await
            .unwrap();
        assert!(verifier
            .verify_current_approval(&db, &proposal.id)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn transactional_verification_leaves_caller_changes_for_rollback() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        verifier
            .record(&db, &signer.sign(claims(&proposal)).unwrap())
            .await
            .unwrap();

        let mut tx = db.pool().begin().await.unwrap();
        sqlx::query(
            "INSERT INTO audit_log (timestamp, from_node, event_type, message_id)
             VALUES ('test', 'test', 'transaction_test', ?)",
        )
        .bind(&proposal.id)
        .execute(&mut *tx)
        .await
        .unwrap();

        let verified = verifier
            .verify_current_approval_in_tx(&mut tx, &proposal.id)
            .await
            .unwrap();
        assert_eq!(verified.fingerprint, proposal.fingerprint);
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log WHERE event_type = 'transaction_test'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(count, 1);
        tx.rollback().await.unwrap();

        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_log WHERE event_type = 'transaction_test'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(count, 0);
        verifier
            .verify_current_approval(&db, &proposal.id)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn transactional_verification_sees_uncommitted_changes_and_preserves_transaction() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        verifier
            .record(&db, &signer.sign(claims(&proposal)).unwrap())
            .await
            .unwrap();

        let mut tx = db.pool().begin().await.unwrap();
        sqlx::query("UPDATE proposals SET state = 'rejected' WHERE id = ?")
            .bind(&proposal.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(matches!(
            verifier
                .verify_current_approval_in_tx(&mut tx, &proposal.id)
                .await,
            Err(PresidencyAuthError::Conflict)
        ));
        sqlx::query("UPDATE proposals SET state = 'approved' WHERE id = ?")
            .bind(&proposal.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        verifier
            .verify_current_approval_in_tx(&mut tx, &proposal.id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        verifier
            .verify_current_approval(&db, &proposal.id)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn verification_rejects_sqlite_tampering_and_expired_approval() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        verifier.record(&db, &signed).await.unwrap();

        sqlx::query(
            "UPDATE signed_proposal_decisions SET reason = 'modified' WHERE proposal_id = ?",
        )
        .bind(&proposal.id)
        .execute(db.pool())
        .await
        .unwrap();
        assert!(matches!(
            verifier.verify_current_approval(&db, &proposal.id).await,
            Err(PresidencyAuthError::Integrity)
        ));

        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        verifier.record(&db, &signed).await.unwrap();
        sqlx::query("UPDATE proposals SET content = '{}' WHERE id = ?")
            .bind(&proposal.id)
            .execute(db.pool())
            .await
            .unwrap();
        assert!(matches!(
            verifier.verify_current_approval(&db, &proposal.id).await,
            Err(PresidencyAuthError::Integrity)
        ));

        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        verifier.record(&db, &signed).await.unwrap();
        let expired_at = Utc::now().timestamp() - 1;
        sqlx::query("UPDATE proposals SET expires_at = ? WHERE id = ?")
            .bind(expired_at)
            .bind(&proposal.id)
            .execute(db.pool())
            .await
            .unwrap();
        sqlx::query("UPDATE signed_proposal_decisions SET expires_at = ? WHERE proposal_id = ?")
            .bind(expired_at)
            .bind(&proposal.id)
            .execute(db.pool())
            .await
            .unwrap();
        assert!(verifier
            .verify_current_approval(&db, &proposal.id)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn verification_rejects_a_newer_proposal_revision() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        verifier.record(&db, &signed).await.unwrap();

        let content = serde_json::to_string(&proposal.content).unwrap();
        let fingerprint = proposal::fingerprint(&proposal.id, 2, &content);
        sqlx::query(
            "INSERT INTO proposals
             (id, revision, fingerprint, content, state, created_at)
             VALUES (?, 2, ?, ?, 'pending', ?)",
        )
        .bind(&proposal.id)
        .bind(fingerprint)
        .bind(content)
        .bind(Utc::now().timestamp())
        .execute(db.pool())
        .await
        .unwrap();

        assert!(verifier
            .verify_current_approval(&db, &proposal.id)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn forged_expired_and_duplicate_signatures_are_rejected() {
        let (db, proposal) = setup().await;
        let (signer, verifier, _) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        let mut forged = signed.clone();
        forged.claims.reason = "changed after signing".into();
        assert!(verifier.record(&db, &forged).await.is_err());

        let mut expired_claims = claims(&proposal);
        expired_claims.expires_at = Some(Utc::now().timestamp() - 1);
        let expired = SignedDecision {
            signature: signer.key.sign(&payload(&expired_claims)).to_bytes(),
            claims: expired_claims,
        };
        assert!(verifier.record(&db, &expired).await.is_err());

        verifier.record(&db, &signed).await.unwrap();
        assert!(verifier.record(&db, &signed).await.is_err());
    }

    #[tokio::test]
    async fn wrong_trust_key_self_approval_and_audit_failure_are_rejected() {
        let (db, proposal) = setup().await;
        let (signer, _, signing_key) = signer_verifier();
        let signed = signer.sign(claims(&proposal)).unwrap();
        let untrusted = DecisionVerifier::new(
            "trusted-operator",
            "test",
            temporary_signing_key().verifying_key(),
        )
        .unwrap();
        assert!(untrusted.record(&db, &signed).await.is_err());
        assert!(DecisionVerifier::new(
            "trusted-operator",
            "production",
            signing_key.verifying_key()
        )
        .unwrap()
        .record(&db, &signed)
        .await
        .is_err());

        let mut self_claims = claims(&proposal);
        self_claims.operator = proposal.content.agent_id.clone();
        let self_signer =
            DecisionSigner::new(self_claims.operator.clone(), "test", signing_key.clone()).unwrap();
        let self_signed = self_signer.sign(self_claims).unwrap();
        let self_verifier = DecisionVerifier::new(
            proposal.content.agent_id.clone(),
            "test",
            signing_key.verifying_key(),
        )
        .unwrap();
        assert!(self_verifier.record(&db, &self_signed).await.is_err());

        sqlx::query(
            "CREATE TRIGGER reject_presidency_audit BEFORE INSERT ON audit_log
             WHEN NEW.event_type = 'presidency_decision_signed'
             BEGIN SELECT RAISE(ABORT, 'audit unavailable'); END",
        )
        .execute(db.pool())
        .await
        .unwrap();
        assert!(
            DecisionVerifier::new("trusted-operator", "test", signing_key.verifying_key())
                .unwrap()
                .record(&db, &signed)
                .await
                .is_err()
        );
        let state: String = sqlx::query_scalar("SELECT state FROM proposals WHERE id = ?")
            .bind(&proposal.id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM signed_proposal_decisions")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(state, "pending");
        assert_eq!(decisions, 0);
    }
}
