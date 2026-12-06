//! Proposal records are data, not authorization to execute work.
use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalContent {
    pub agent_id: String,
    pub project_id: String,
    pub involved_agents: Vec<String>,
    pub objective: String,
    pub motivation: String,
    pub risks: String,
    pub paths: Vec<String>,
    pub actions: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub id: String,
    pub revision: i64,
    pub fingerprint: String,
    pub content: ProposalContent,
    pub state: String,
    pub created_at: i64,
    pub expires_at: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProposalError {
    #[error("Invalid proposal: {0}")]
    Invalid(&'static str),
    #[error("Proposal not found, changed, or transition not allowed")]
    Conflict,
    #[error("Proposal integrity check failed")]
    Integrity,
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

pub(crate) fn fingerprint(id: &str, revision: i64, content: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"ale-swarm-proposal-v1\0");
    digest.update((id.len() as u64).to_be_bytes());
    digest.update(id.as_bytes());
    digest.update(revision.to_be_bytes());
    digest.update(content.as_bytes());
    hex::encode(digest.finalize())
}

fn validate(content: &ProposalContent) -> Result<(), ProposalError> {
    fn valid(s: &str, max: usize) -> bool {
        !s.trim().is_empty() && s.len() <= max && !s.contains('\0')
    }
    if !valid(&content.agent_id, 128)
        || !valid(&content.project_id, 128)
        || !valid(&content.objective, 4096)
        || !valid(&content.motivation, 4096)
        || !valid(&content.risks, 4096)
        || content.involved_agents.len() > 100
        || content.paths.is_empty()
        || content.paths.len() > 100
        || content.actions.is_empty()
        || content.actions.len() > 100
        || content.involved_agents.iter().any(|v| !valid(v, 128))
        || content.paths.iter().any(|v| !valid(v, 1024))
        || content.actions.iter().any(|v| !valid(v, 1024))
    {
        return Err(ProposalError::Invalid("missing or oversized fields"));
    }
    Ok(())
}

fn decode(row: sqlx::sqlite::SqliteRow) -> Result<Proposal, ProposalError> {
    let id: String = row.try_get("id")?;
    let revision: i64 = row.try_get("revision")?;
    let content: String = row.try_get("content")?;
    let stored: String = row.try_get("fingerprint")?;
    if fingerprint(&id, revision, &content) != stored {
        return Err(ProposalError::Integrity);
    }
    let mut state: String = row.try_get("state")?;
    let expires_at: Option<i64> = row.try_get("expires_at")?;
    if state == "approved" && expires_at.is_none() {
        return Err(ProposalError::Integrity);
    }
    if state == "approved" && expires_at.is_some_and(|expiry| expiry <= Utc::now().timestamp()) {
        state = "expired".to_string();
    }
    Ok(Proposal {
        id,
        revision,
        fingerprint: stored,
        content: serde_json::from_str(&content)?,
        state,
        created_at: row.try_get("created_at")?,
        expires_at,
    })
}

pub async fn submit(
    db: &Database,
    content: ProposalContent,
    previous: Option<(&str, i64, &str)>,
) -> Result<Proposal, ProposalError> {
    validate(&content)?;
    let encoded = serde_json::to_string(&content)?;
    let mut tx = db.pool().begin().await?;
    for agent in std::iter::once(&content.agent_id).chain(content.involved_agents.iter()) {
        let exists: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM agents WHERE id = ? AND project_id = ?")
                .bind(agent)
                .bind(&content.project_id)
                .fetch_one(&mut *tx)
                .await?;
        if exists != 1 {
            return Err(ProposalError::Invalid("agent is not registered in project"));
        }
    }
    let (id, revision) = if let Some((id, revision, hash)) = previous {
        if revision <= 0 || revision == i64::MAX {
            return Err(ProposalError::Conflict);
        }
        // The conditional write acquires SQLite's write lock before creating the next version.
        let result = sqlx::query(
            "UPDATE proposals SET state = state WHERE id = ? AND revision = ?
             AND fingerprint = ? AND state IN ('pending', 'revision_requested')
             AND revision = (SELECT MAX(revision) FROM proposals WHERE id = ?)",
        )
        .bind(id)
        .bind(revision)
        .bind(hash)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(ProposalError::Conflict);
        }
        let row = sqlx::query("SELECT * FROM proposals WHERE id = ? AND revision = ?")
            .bind(id)
            .bind(revision)
            .fetch_one(&mut *tx)
            .await?;
        let old = decode(row)?;
        if old.content.project_id != content.project_id || old.content.agent_id != content.agent_id
        {
            return Err(ProposalError::Invalid(
                "project and submitting agent cannot change",
            ));
        }
        (id.to_string(), revision + 1)
    } else {
        (Uuid::new_v4().to_string(), 1)
    };
    let hash = fingerprint(&id, revision, &encoded);
    let created_at = Utc::now().timestamp();
    sqlx::query(
        "INSERT INTO proposals (id, revision, fingerprint, content, state, created_at)
         VALUES (?, ?, ?, ?, 'pending', ?)",
    )
    .bind(&id)
    .bind(revision)
    .bind(&hash)
    .bind(&encoded)
    .bind(created_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Proposal {
        id,
        revision,
        fingerprint: hash,
        content,
        state: "pending".into(),
        created_at,
        expires_at: None,
    })
}

pub async fn get(db: &Database, id: &str) -> Result<Proposal, ProposalError> {
    let row = sqlx::query("SELECT * FROM proposals WHERE id = ? ORDER BY revision DESC LIMIT 1")
        .bind(id)
        .fetch_optional(db.pool())
        .await?
        .ok_or(ProposalError::Conflict)?;
    let mut proposal = decode(row)?;
    mark_unsigned_history(db, &mut proposal).await?;
    Ok(proposal)
}

pub async fn list(db: &Database) -> Result<Vec<Proposal>, ProposalError> {
    let rows = sqlx::query(
        "SELECT p.* FROM proposals p WHERE p.revision =
         (SELECT MAX(revision) FROM proposals WHERE id = p.id) ORDER BY p.created_at DESC, p.id",
    )
    .fetch_all(db.pool())
    .await?;
    let mut proposals = rows
        .into_iter()
        .map(decode)
        .collect::<Result<Vec<_>, _>>()?;
    for proposal in &mut proposals {
        mark_unsigned_history(db, proposal).await?;
    }
    Ok(proposals)
}

async fn mark_unsigned_history(
    db: &Database,
    proposal: &mut Proposal,
) -> Result<(), ProposalError> {
    if matches!(
        proposal.state.as_str(),
        "approved" | "rejected" | "revision_requested" | "expired"
    ) {
        let has_signed_decision: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM signed_proposal_decisions
             WHERE proposal_id = ? AND revision = ?)",
        )
        .bind(&proposal.id)
        .bind(proposal.revision)
        .fetch_one(db.pool())
        .await?;
        let has_legacy_decision: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM proposal_decisions
             WHERE proposal_id = ? AND revision = ?)",
        )
        .bind(&proposal.id)
        .bind(proposal.revision)
        .fetch_one(db.pool())
        .await?;
        if has_signed_decision && has_legacy_decision {
            return Err(ProposalError::Integrity);
        }
        if has_signed_decision {
            proposal.state = format!("unverified_{}", proposal.state);
        } else if has_legacy_decision {
            proposal.state = format!("historical_{}", proposal.state);
        } else {
            proposal.state = format!("unverified_{}", proposal.state);
        }
    }
    Ok(())
}

#[cfg(test)]
pub struct DecisionRequest<'a> {
    pub id: &'a str,
    pub revision: i64,
    pub hash: &'a str,
    pub decision: &'a str,
    pub operator: &'a str,
    pub reason: &'a str,
    pub expires_at: Option<i64>,
}

#[cfg(test)]
pub async fn decide(db: &Database, request: DecisionRequest<'_>) -> Result<(), ProposalError> {
    let DecisionRequest {
        id,
        revision,
        hash,
        decision,
        operator,
        reason,
        expires_at,
    } = request;
    if !matches!(decision, "approved" | "rejected" | "revision_requested")
        || operator.trim().is_empty()
        || operator.len() > 128
        || reason.trim().is_empty()
        || reason.len() > 4096
        || (decision != "approved" && expires_at.is_some())
    {
        return Err(ProposalError::Invalid(
            "invalid decision, operator, reason or expiration",
        ));
    }
    if decision == "approved" && !expires_at.is_some_and(|expiry| expiry > Utc::now().timestamp()) {
        return Err(ProposalError::Invalid(
            "approval requires a future expiration",
        ));
    }
    let mut tx = db.pool().begin().await?;
    let updated = sqlx::query(
        "UPDATE proposals SET state = ?, expires_at = ?
         WHERE id = ? AND revision = ? AND fingerprint = ? AND state = 'pending'
         AND revision = (SELECT MAX(revision) FROM proposals WHERE id = ?)",
    )
    .bind(decision)
    .bind(expires_at)
    .bind(id)
    .bind(revision)
    .bind(hash)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(ProposalError::Conflict);
    }
    let now = Utc::now().timestamp();
    if decision == "approved" && !expires_at.is_some_and(|expiry| expiry > now) {
        return Err(ProposalError::Invalid(
            "approval expired while acquiring the database lock",
        ));
    }
    let row = sqlx::query("SELECT * FROM proposals WHERE id = ? AND revision = ?")
        .bind(id)
        .bind(revision)
        .fetch_one(&mut *tx)
        .await?;
    decode(row)?;
    sqlx::query(
        "INSERT INTO proposal_decisions
         (proposal_id, revision, fingerprint, decision, operator, reason, decided_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(revision)
    .bind(hash)
    .bind(decision)
    .bind(operator)
    .bind(reason)
    .bind(now)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;

    async fn setup() -> (Database, ProposalContent) {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db.clone());
        let project = registry.create_project("test").await.unwrap();
        let agent = registry.register_agent(&project.id, "test").await.unwrap();
        (
            db,
            ProposalContent {
                agent_id: agent.id.clone(),
                project_id: project.id,
                involved_agents: vec![agent.id],
                objective: "objective".into(),
                motivation: "motivation".into(),
                risks: "risks".into(),
                paths: vec!["/example".into()],
                actions: vec!["review".into()],
            },
        )
    }

    #[tokio::test]
    async fn revisions_and_decisions_are_bound_to_exact_content() {
        let (db, mut content) = setup().await;
        let first = submit(&db, content.clone(), None).await.unwrap();
        content.actions.push("another action".into());
        let second = submit(
            &db,
            content.clone(),
            Some((&first.id, first.revision, &first.fingerprint)),
        )
        .await
        .unwrap();
        assert_ne!(first.fingerprint, second.fingerprint);
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &first.id,
                revision: first.revision,
                hash: &first.fingerprint,
                decision: "approved",
                operator: "operator",
                reason: "reason",
                expires_at: Some(Utc::now().timestamp() + 60),
            },
        )
        .await
        .is_err());
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &second.id,
                revision: second.revision,
                hash: &first.fingerprint,
                decision: "approved",
                operator: "operator",
                reason: "reason",
                expires_at: Some(Utc::now().timestamp() + 60),
            },
        )
        .await
        .is_err());
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &second.id,
                revision: second.revision,
                hash: &second.fingerprint,
                decision: "approved",
                operator: "operator",
                reason: "reason",
                expires_at: Some(Utc::now().timestamp() - 1),
            },
        )
        .await
        .is_err());
        decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &second.id,
                revision: second.revision,
                hash: &second.fingerprint,
                decision: "approved",
                operator: "operator",
                reason: "reason",
                expires_at: Some(Utc::now().timestamp() + 60),
            },
        )
        .await
        .unwrap();
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &second.id,
                revision: second.revision,
                hash: &second.fingerprint,
                decision: "rejected",
                operator: "operator",
                reason: "reason",
                expires_at: None,
            },
        )
        .await
        .is_err());
        assert!(submit(
            &db,
            content,
            Some((&second.id, second.revision, &second.fingerprint))
        )
        .await
        .is_err());
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM proposal_decisions")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(count, 1);
        sqlx::query("UPDATE proposals SET expires_at = 1 WHERE id = ? AND revision = ?")
            .bind(&second.id)
            .bind(second.revision)
            .execute(db.pool())
            .await
            .unwrap();
        assert_eq!(
            get(&db, &second.id).await.unwrap().state,
            "historical_expired"
        );
    }

    #[tokio::test]
    async fn decision_audit_is_atomic_and_tampering_is_rejected() {
        let (db, content) = setup().await;
        let proposal = submit(&db, content, None).await.unwrap();
        sqlx::query("CREATE TRIGGER reject_audit BEFORE INSERT ON proposal_decisions BEGIN SELECT RAISE(ABORT, 'audit failure'); END")
            .execute(db.pool()).await.unwrap();
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &proposal.id,
                revision: 1,
                hash: &proposal.fingerprint,
                decision: "rejected",
                operator: "operator",
                reason: "reason",
                expires_at: None,
            },
        )
        .await
        .is_err());
        assert_eq!(get(&db, &proposal.id).await.unwrap().state, "pending");
        sqlx::query("DROP TRIGGER reject_audit")
            .execute(db.pool())
            .await
            .unwrap();
        sqlx::query("UPDATE proposals SET content = '{}' WHERE id = ?")
            .bind(&proposal.id)
            .execute(db.pool())
            .await
            .unwrap();
        assert!(matches!(
            get(&db, &proposal.id).await,
            Err(ProposalError::Integrity)
        ));
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &proposal.id,
                revision: 1,
                hash: &proposal.fingerprint,
                decision: "rejected",
                operator: "operator",
                reason: "reason",
                expires_at: None,
            },
        )
        .await
        .is_err());
        let state: String = sqlx::query_scalar("SELECT state FROM proposals WHERE id = ?")
            .bind(&proposal.id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(state, "pending");
    }

    #[tokio::test]
    async fn competing_decisions_and_cross_project_agents_are_rejected() {
        let (db, mut content) = setup().await;
        content.involved_agents.push("unregistered".into());
        assert!(submit(&db, content.clone(), None).await.is_err());
        content.involved_agents.pop();
        let p = submit(&db, content, None).await.unwrap();
        let (a, b) = tokio::join!(
            decide(
                &db,
                crate::proposal::DecisionRequest {
                    id: &p.id,
                    revision: 1,
                    hash: &p.fingerprint,
                    decision: "rejected",
                    operator: "operator",
                    reason: "reason",
                    expires_at: None,
                },
            ),
            decide(
                &db,
                crate::proposal::DecisionRequest {
                    id: &p.id,
                    revision: 1,
                    hash: &p.fingerprint,
                    decision: "revision_requested",
                    operator: "operator",
                    reason: "reason",
                    expires_at: None,
                },
            )
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM proposal_decisions")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn requested_revision_preserves_audit_and_requires_new_decision() {
        let (db, mut content) = setup().await;
        let first = submit(&db, content.clone(), None).await.unwrap();
        decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &first.id,
                revision: 1,
                hash: &first.fingerprint,
                decision: "revision_requested",
                operator: "operator",
                reason: "revise",
                expires_at: None,
            },
        )
        .await
        .unwrap();
        content.risks = "updated risks".into();
        let second = submit(&db, content, Some((&first.id, 1, &first.fingerprint)))
            .await
            .unwrap();
        assert_eq!(second.revision, 2);
        assert_eq!(get(&db, &first.id).await.unwrap().state, "pending");
        assert!(decide(
            &db,
            crate::proposal::DecisionRequest {
                id: &first.id,
                revision: 1,
                hash: &first.fingerprint,
                decision: "approved",
                operator: "operator",
                reason: "reason",
                expires_at: Some(Utc::now().timestamp() + 60),
            },
        )
        .await
        .is_err());
        db.init_schema().await.unwrap();
        let audit: (String, String) = sqlx::query_as("SELECT decision, fingerprint FROM proposal_decisions WHERE proposal_id = ? AND revision = 1")
            .bind(&first.id).fetch_one(db.pool()).await.unwrap();
        assert_eq!(audit, ("revision_requested".into(), first.fingerprint));
    }

    #[tokio::test]
    async fn proposal_reads_distinguish_legacy_history_from_unverified_state() {
        let (db, content) = setup().await;
        let historical = submit(&db, content.clone(), None).await.unwrap();
        decide(
            &db,
            DecisionRequest {
                id: &historical.id,
                revision: historical.revision,
                hash: &historical.fingerprint,
                decision: "rejected",
                operator: "operator",
                reason: "legacy decision",
                expires_at: None,
            },
        )
        .await
        .unwrap();

        let unverified = submit(&db, content, None).await.unwrap();
        sqlx::query("UPDATE proposals SET state = 'rejected' WHERE id = ?")
            .bind(&unverified.id)
            .execute(db.pool())
            .await
            .unwrap();

        assert_eq!(
            get(&db, &historical.id).await.unwrap().state,
            "historical_rejected"
        );
        assert_eq!(
            get(&db, &unverified.id).await.unwrap().state,
            "unverified_rejected"
        );
    }
}
