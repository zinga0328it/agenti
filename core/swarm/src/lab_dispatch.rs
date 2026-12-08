use crate::Database;
use chrono::Utc;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const MAX_JOB_RESULT_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub project_id: String,
    pub agent_id: String,
    pub node_id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid or unauthorized lab job")]
    Denied,
    #[error("Database operation failed")]
    Database(#[from] sqlx::Error),
    #[error("Serialization failed")]
    Json(#[from] serde_json::Error),
}

pub fn configured_scope() -> Result<Scope, Error> {
    let path = std::env::var_os("SWARM_LAB_SCOPE")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(Error::Denied)?;
    let raw = std::fs::read(path).map_err(|_| Error::Denied)?;
    serde_json::from_slice(&raw).map_err(Error::from)
}

pub async fn reserve(
    db: &Database,
    scope: &Scope,
    id: &str,
    description: &str,
) -> Result<Vec<u8>, Error> {
    let uuid = id.strip_prefix("job-").ok_or(Error::Denied)?;
    let parsed = uuid::Uuid::parse_str(uuid).map_err(|_| Error::Denied)?;

    if parsed.to_string() != uuid
        || description.trim().is_empty()
        || description.len() > 4096
        || description.contains('\0')
    {
        return Err(Error::Denied);
    }

    let payload = serde_json::to_vec(&serde_json::json!({
        "id": id,
        "agent": "backend-project",
        "description": description
    }))?;

    if payload.len() > 8192 {
        return Err(Error::Denied);
    }

    let digest = hex::encode(Sha256::digest(&payload));
    let now = Utc::now().to_rfc3339();
    let mut tx = db.pool().begin().await?;

    let changed = sqlx::query(
        "UPDATE jobs SET state='running', updated_at=?
         WHERE id=? AND state='assigned' AND agent_id=?
         AND EXISTS (
           SELECT 1 FROM agents a
           JOIN agent_node_bindings b ON b.agent_id=a.id
           JOIN nodes n ON n.id=b.node_id
           WHERE a.id=jobs.agent_id AND a.project_id=?
           AND a.role='backend-project'
           AND n.id=? AND n.role='RAGNO'
         )
         AND NOT EXISTS (
           SELECT 1 FROM ragno_dispatches WHERE job_id=jobs.id
         )",
    )
    .bind(&now)
    .bind(id)
    .bind(&scope.agent_id)
    .bind(&scope.project_id)
    .bind(&scope.node_id)
    .execute(&mut *tx)
    .await?;

    if changed.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(Error::Denied);
    }

    sqlx::query(
        "INSERT INTO lab_dispatches
         (job_id,agent_id,node_id,payload_sha256,status,started_at)
         VALUES (?,?,?,?,'reserved',?)",
    )
    .bind(id)
    .bind(&scope.agent_id)
    .bind(&scope.node_id)
    .bind(digest)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(payload)
}

async fn finish(
    db: &Database,
    id: &str,
    status: &str,
    result: &serde_json::Value,
) -> Result<(), Error> {
    let state = match status {
        "runner_completed" => Some("done"),
        "execution_failed"
        | "authorization_failed"
        | "invalid_permit"
        | "invalid_request"
        | "denied"
        | "busy" => Some("failed"),
        "duplicate_or_conflict" | "outcome_unknown" => None,
        _ => return Err(Error::Denied),
    };
    let result_json = serde_json::to_string(result)?;
    if result_json.len() > MAX_JOB_RESULT_BYTES {
        return Err(Error::Denied);
    }

    let now = Utc::now().to_rfc3339();
    let mut tx = db.pool().begin().await?;

    let changed = sqlx::query(
        "UPDATE lab_dispatches SET status=?, finished_at=?
         WHERE job_id=? AND status='reserved'",
    )
    .bind(status)
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;

    if changed.rows_affected() != 1 {
        return Err(Error::Denied);
    }

    if let Some(state) = state {
        let changed = sqlx::query(
            "UPDATE jobs SET state=?, updated_at=?
             WHERE id=? AND state='running'",
        )
        .bind(state)
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await?;

        if changed.rows_affected() != 1 {
            return Err(Error::Denied);
        }
    }

    sqlx::query(
        "INSERT INTO job_results (job_id, executor, result_json, recorded_at)
         VALUES (?, 'ragno_lab', ?, ?)",
    )
    .bind(id)
    .bind(result_json)
    .bind(&now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

pub async fn dispatch(
    db: &Database,
    id: &str,
    description: &str,
) -> Result<serde_json::Value, Error> {
    let scope = configured_scope()?;

    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(Error::Denied)?;

    let payload = reserve(db, &scope, id, description).await?;

    let (status, executor_result) = match crate::lab_client::issue_envelope(&home, &payload).await {
        Ok(envelope) => match crate::lab_transport::execute(&home, &envelope).await {
            Ok(response) => match serde_json::from_str::<serde_json::Value>(&response) {
                Ok(value) => {
                    let status = match value["status"].as_str() {
                        Some("runner_completed") => "runner_completed",
                        Some("execution_failed") => "execution_failed",
                        Some("invalid_permit") => "invalid_permit",
                        Some("invalid_request") => "invalid_request",
                        Some("denied") => "denied",
                        Some("busy") => "busy",
                        Some("duplicate_or_conflict") => "duplicate_or_conflict",
                        _ => "outcome_unknown",
                    };
                    (status, Some(value))
                }
                Err(_) => ("outcome_unknown", None),
            },
            Err(_) => ("outcome_unknown", None),
        },
        Err(_) => ("authorization_failed", None),
    };

    let result = serde_json::json!({
        "job_id": id,
        "status": status,
        "executor_result": executor_result
    });
    finish(db, id, status, &result).await?;

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn protected_lab_job() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();

        let id = "job-6a245413-8712-4c93-9210-24bda6a32e01";

        for sql in [
            "INSERT INTO projects VALUES ('p','LAB','now')",
            "INSERT INTO nodes VALUES ('n','RAGNO','now')",
            "INSERT INTO agents VALUES ('a','p','backend-project','now')",
            "INSERT INTO agent_node_bindings VALUES ('a','n','now')",
        ] {
            sqlx::query(sql).execute(db.pool()).await.unwrap();
        }

        sqlx::query("INSERT INTO jobs VALUES (?,'a','assigned','now','now')")
            .bind(id)
            .execute(db.pool())
            .await
            .unwrap();

        let mut scope = Scope {
            project_id: "wrong".into(),
            agent_id: "a".into(),
            node_id: "n".into(),
        };

        assert!(reserve(&db, &scope, id, "test").await.is_err());

        scope.project_id = "p".into();

        assert!(reserve(&db, &scope, id, "test").await.is_ok());
        assert!(reserve(&db, &scope, id, "test").await.is_err());

        let d = crate::Dispatcher::new(db.clone());

        assert!(d.complete_job(id).await.is_err());
        assert!(d.fail_job(id).await.is_err());

        let result = serde_json::json!({
            "status": "runner_completed",
            "executor_result": { "read_only": true }
        });
        finish(&db, id, "runner_completed", &result).await.unwrap();

        assert_eq!(d.get_job(id).await.unwrap().unwrap().state, "done");
        let persisted: String =
            sqlx::query_scalar("SELECT result_json FROM job_results WHERE job_id=?")
                .bind(id)
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&persisted).unwrap(),
            result
        );
    }
}
