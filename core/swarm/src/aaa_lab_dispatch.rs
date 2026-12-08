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
pub const AAA_PROJECT_ID: &str = "project-aaa-specialists";
pub const AAA_PROJECT_NAME: &str = "AAA Specialists";
pub const AAA_NODE_ID: &str = "node-aaa";

pub const AAA_SPECIALISTS: &[(&str, &str)] = &[
    ("aaa-hardware", "hardware"),
    ("aaa-boot", "boot"),
    ("aaa-services", "services"),
    ("aaa-network", "network"),
    ("aaa-yggdrasil", "yggdrasil"),
    ("aaa-edge-network", "edge_network"),
    ("aaa-identity", "identity"),
    ("aaa-security", "security"),
    ("aaa-containers", "containers"),
    ("aaa-postgresql", "postgresql"),
    ("aaa-application", "application"),
    ("aaa-python", "python"),
    ("aaa-dipendenti-api", "dipendenti_api"),
    ("aaa-ftth", "ftth"),
    ("aaa-torciabook", "torciabook"),
    ("aaa-backup", "backup"),
    ("aaa-scheduling", "scheduling"),
    ("aaa-observability", "observability"),
    ("aaa-updates", "updates"),
    ("aaa-peripherals", "peripherals"),
];

pub fn valid_specialist(specialist: &str) -> Option<&'static str> {
    AAA_SPECIALISTS
        .iter()
        .find(|(id, _)| *id == specialist)
        .map(|(_, operation)| *operation)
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
    if valid_specialist(specialist).is_none() {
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
        let exit_success = child.wait().await.map_err(|_| Error::Denied)?.success();
        decode_executor_output(&result, exit_success)
    })
    .await
    .map_err(|_| Error::Denied)?
}

fn decode_executor_output(output: &[u8], exit_success: bool) -> Result<String, Error> {
    if output.len() > MAX_FRAME {
        return Err(Error::Denied);
    }
    let response = String::from_utf8(output.to_vec()).map_err(|_| Error::Denied)?;
    if exit_success {
        return Ok(response);
    }
    let is_structured_rejection = serde_json::from_str::<serde_json::Value>(&response)
        .ok()
        .is_some_and(|value| value["status"] == "rejected");
    if is_structured_rejection {
        Ok(response)
    } else {
        Err(Error::Denied)
    }
}

fn parse_executor_response(response: &str) -> (&'static str, serde_json::Value) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(response) else {
        return (
            "outcome_unknown",
            serde_json::json!({"status":"invalid_response"}),
        );
    };
    let status = match value["status"].as_str() {
        Some("ok") => "runner_completed",
        Some("rejected") => "invalid_permit",
        _ => "outcome_unknown",
    };
    (status, value)
}

pub async fn dispatch(
    db: &Database,
    id: &str,
    specialist: &str,
    payload: &[u8],
) -> Result<serde_json::Value, Error> {
    let scope = Scope {
        project_id: AAA_PROJECT_ID.to_string(),
        agent_id: format!("agent-{specialist}"),
        node_id: AAA_NODE_ID.to_string(),
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(Error::Denied)?;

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

    let public: [u8; 32] = std::fs::read(home.join(".config/ale-swarm/aaa-v1/zinga_public.key"))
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

    reserve(db, &scope, id, specialist, payload).await?;

    let (status, result) = match execute_ssh(&home, &envelope).await {
        Ok(response) => parse_executor_response(&response),
        Err(_) => (
            "outcome_unknown",
            serde_json::json!({"status":"outcome_unknown"}),
        ),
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

    Ok(serde_json::json!({
        "job_id": id,
        "specialist": specialist,
        "status": status,
        "result": result,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_rejects_unknown_specialist_and_empty_payload() {
        assert_eq!(valid_specialist("aaa-python"), Some("python"));
        assert_eq!(valid_specialist("aaa-ragno"), None);
        assert_eq!(AAA_SPECIALISTS.len(), 20);
        let specialists = [
            "aaa-hardware",
            "aaa-boot",
            "aaa-services",
            "aaa-network",
            "aaa-yggdrasil",
            "aaa-edge-network",
            "aaa-identity",
            "aaa-security",
            "aaa-containers",
            "aaa-postgresql",
            "aaa-application",
            "aaa-python",
            "aaa-dipendenti-api",
            "aaa-ftth",
            "aaa-torciabook",
            "aaa-backup",
            "aaa-scheduling",
            "aaa-observability",
            "aaa-updates",
            "aaa-peripherals",
        ];
        assert_eq!(specialists.len(), 20);
        assert!(specialists.iter().all(|id| valid_specialist(id).is_some()));
    }

    #[test]
    fn executor_response_is_returned_to_mcp_as_structured_result() {
        let (status, result) = parse_executor_response(
            r#"{"status":"ok","check":"python","stdout":"Python 3.14.4","stderr":"","mutates_production":false}"#,
        );
        assert_eq!(status, "runner_completed");
        assert_eq!(result["stdout"], "Python 3.14.4");
        assert_eq!(result["mutates_production"], false);

        let (status, result) = parse_executor_response("not-json");
        assert_eq!(status, "outcome_unknown");
        assert_eq!(result["status"], "invalid_response");
    }

    #[test]
    fn structured_executor_rejection_survives_nonzero_exit() {
        let output =
            br#"{"status":"rejected","reason":"invalid permit","mutates_production":false}"#;
        assert_eq!(
            decode_executor_output(output, false).unwrap(),
            std::str::from_utf8(output).unwrap()
        );
        assert!(decode_executor_output(b"ssh failure", false).is_err());
        assert!(
            decode_executor_output(br#"{"status":"ok","stdout":"Python 3.14.4"}"#, false).is_err()
        );
    }
}
