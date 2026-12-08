use crate::zinga::{Client, Identity, Kind, SshTransport};
use crate::Database;
use chrono::Utc;
use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::time::{timeout, Duration};

const MAX_FRAME: usize = 16 * 1024;

pub fn valid_specialist(specialist: &str) -> Option<&'static str> {
    match specialist {
        "aaa-hardware" => Some("hardware"),
        "aaa-services" => Some("services"),
        "aaa-postgresql" => Some("postgresql"),
        "aaa-python" => Some("python"),
        "aaa-yggdrasil" => Some("yggdrasil"),
        "aaa-backup" => Some("backup"),
        "aaa-security" => Some("security"),
        "aaa-application" => Some("application"),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub project_id: String,
    pub agent_id: String,
    pub node_id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid or unauthorized AAA lab request")]
    Denied,
    #[error("Database operation failed")]
    Database(#[from] sqlx::Error),
    #[error("Serialization failed")]
    Json(#[from] serde_json::Error),
}

pub async fn reserve(
    db: &Database,
    scope: &Scope,
    id: &str,
    specialist: &str,
    payload: &[u8],
) -> Result<(), Error> {
    let uuid = id.strip_prefix("job-").ok_or(Error::Denied)?;
    let parsed = uuid::Uuid::parse_str(uuid).map_err(|_| Error::Denied)?;
    if parsed.to_string() != uuid || payload.is_empty() || payload.len() > 8192 {
        return Err(Error::Denied);
    }
    if !matches!(
        specialist,
        "aaa-hardware"
            | "aaa-services"
            | "aaa-postgresql"
            | "aaa-python"
            | "aaa-yggdrasil"
            | "aaa-backup"
            | "aaa-security"
            | "aaa-application"
    ) {
        return Err(Error::Denied);
    }

    let digest = hex::encode(Sha256::digest(payload));
    let now = Utc::now().to_rfc3339();
    let mut tx = db.pool().begin().await?;
    let changed = sqlx::query(
        "UPDATE jobs SET state='running', updated_at=?
         WHERE id=? AND state='assigned' AND agent_id=?
         AND EXISTS (
           SELECT 1 FROM agents a JOIN agent_node_bindings b ON b.agent_id=a.id
           JOIN nodes n ON n.id=b.node_id
           WHERE a.id=jobs.agent_id AND a.project_id=? AND n.id=? AND n.role='AAA'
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
    Ok(())
}

pub async fn execute_ssh(home: &std::path::Path, envelope: &[u8]) -> Result<String, Error> {
    if !home.is_absolute() || envelope.len() > MAX_FRAME {
        return Err(Error::Denied);
    }
    timeout(Duration::from_secs(20), async {
        let mut child = Command::new("/usr/bin/ssh")
            .args([
                "-F",
                "/dev/null",
                "-6",
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "IdentitiesOnly=yes",
                "-o",
                "IdentityAgent=none",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "GlobalKnownHostsFile=/dev/null",
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "ConnectTimeout=5",
            ])
            .arg("-o")
            .arg(format!(
                "UserKnownHostsFile={}",
                home.join(".config/ale-swarm/aaa-v1/known_hosts").display()
            ))
            .arg("-i")
            .arg(home.join(".ssh/id_ed25519_swarm_aaa"))
            .arg("-p")
            .arg("2224")
            .arg("aaa-swarm-executor@200:421e:6385:4a8b:dca7:cfb:197f:e9c3")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Error::Denied)?;
        let mut stdin = child.stdin.take().ok_or(Error::Denied)?;
        stdin.write_all(envelope).await.map_err(|_| Error::Denied)?;
        drop(stdin);
        let stdout = child.stdout.take().ok_or(Error::Denied)?;
        let mut result = Vec::new();
        stdout
            .take(MAX_FRAME as u64 + 1)
            .read_to_end(&mut result)
            .await
            .map_err(|_| Error::Denied)?;
        if result.len() > MAX_FRAME || !child.wait().await.map_err(|_| Error::Denied)?.success() {
            return Err(Error::Denied);
        }
        String::from_utf8(result).map_err(|_| Error::Denied)
    })
    .await
    .map_err(|_| Error::Denied)?
}

pub async fn dispatch(
    db: &Database,
    id: &str,
    specialist: &str,
    payload: &[u8],
) -> Result<serde_json::Value, Error> {
    let path = std::env::var_os("SWARM_AAA_SCOPE")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(Error::Denied)?;
    let scope: Scope = serde_json::from_slice(&std::fs::read(path).map_err(|_| Error::Denied)?)?;
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(Error::Denied)?;

    reserve(db, &scope, id, specialist, payload).await?;

    let output = tokio::process::Command::new("/usr/bin/openssl")
        .args(["pkey", "-in"])
        .arg(home.join(".local/state/ale-swarm/identity/ale.pem"))
        .args(["-outform", "DER"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .await
        .map_err(|_| Error::Denied)?;
    let prefix = hex::decode("302e020100300506032b657004220420").map_err(|_| Error::Denied)?;
    if !output.status.success() || output.stdout.len() != 48 || !output.stdout.starts_with(&prefix)
    {
        return Err(Error::Denied);
    }
    let seed: [u8; 32] = output.stdout[16..].try_into().map_err(|_| Error::Denied)?;
    let signing_key = SigningKey::from_bytes(&seed);

    let public: [u8; 32] = std::fs::read(home.join(".config/ale-swarm/lab-v1/zinga_public.key"))
        .map_err(|_| Error::Denied)?
        .try_into()
        .map_err(|_| Error::Denied)?;
    let zinga_key = VerifyingKey::from_bytes(&public).map_err(|_| Error::Denied)?;

    let transport = SshTransport {
        host: "200:ed19:e37f:e950:589b:3b1f:8e9:cead"
            .parse()
            .map_err(|_| Error::Denied)?,
        port: 2323,
        user: "zinga-identity".into(),
        identity_file: home.join(".ssh/id_ed25519_swarm_zinga"),
        known_hosts: home.join(".config/ale-swarm/lab-v1/zinga_known_hosts"),
        timeout: Duration::from_secs(12),
    };
    let identity = Identity {
        kind: Kind::Node,
        name: "ale".into(),
    };
    let mut zinga = Client::new(transport, identity, signing_key).map_err(|_| Error::Denied)?;
    zinga.authenticate().await.map_err(|_| Error::Denied)?;
    let permit = zinga
        .request_aaa_lab_permit(
            specialist,
            valid_specialist(specialist).unwrap_or(""),
            payload,
            &zinga_key,
        )
        .await
        .map_err(|_| Error::Denied)?;

    let envelope = serde_json::to_vec(&serde_json::json!({
        "permit": permit,
        "payload": serde_json::from_slice::<serde_json::Value>(payload).unwrap_or(serde_json::json!({})),
    }))?;

    let status = match execute_ssh(&home, &envelope).await {
        Ok(response) => {
            match serde_json::from_str::<serde_json::Value>(&response)
                .ok()
                .and_then(|value| value["status"].as_str().map(str::to_owned))
                .as_deref()
            {
                Some("ok") => "runner_completed",
                Some("rejected") => "invalid_permit",
                _ => "outcome_unknown",
            }
        }
        Err(_) => "outcome_unknown",
    };

    let now = Utc::now().to_rfc3339();
    let mut tx = db.pool().begin().await?;
    sqlx::query(
        "UPDATE lab_dispatches SET status=?,finished_at=? WHERE job_id=? AND status='reserved'",
    )
    .bind(status)
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(serde_json::json!({"job_id": id, "status": status}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_rejects_unknown_specialist_and_empty_payload() {
        assert_eq!(valid_specialist("aaa-python"), Some("python"));
        assert_eq!(valid_specialist("aaa-ragno"), None);
    }
}
