//! At-most-once dispatch for the RAGNO simulation worker.

use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    future::Future,
    net::Ipv6Addr,
    path::{Component, Path, PathBuf},
    pin::Pin,
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};

const MAX_WORKER_FRAME: usize = 16 * 1024;
const SSH_BINARY: &str = "/usr/bin/ssh";
const WORKER_COMMAND: &str = "ragno-swarm-worker";
const WORKER_AGENTS: &[&str] = &[
    "apache2",
    "backend-project",
    "bash",
    "fail2ban",
    "falco",
    "html-frontend",
    "nftables",
    "nftables-cli",
    "orchestratore-etc",
    "orchestratore-home",
    "orchestratore-var",
    "servicess-orchestrator",
    "static-deploy",
    "tor",
    "yggdrasil",
];

#[derive(Debug, Error)]
pub enum DispatchError {
    #[error("RAGNO simulation dispatch is disabled.")]
    Disabled,
    #[error("The job ID or simulation description is invalid.")]
    InvalidRequest,
    #[error("The job is not assigned to a registered RAGNO worker.")]
    NotAssignedToRagno,
    #[error("The job has already been reserved; automatic retry is disabled.")]
    Duplicate,
    #[error("RAGNO dispatch configuration is invalid.")]
    InvalidConfig,
    #[error("The local swarm database operation failed.")]
    Database(#[source] sqlx::Error),
}

impl From<sqlx::Error> for DispatchError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// Local SSH and worker settings. No key material is loaded by this type.
#[derive(Clone, Debug)]
pub struct RagnoConfig {
    pub host: Ipv6Addr,
    pub port: u16,
    pub user: String,
    pub identity_file: PathBuf,
    pub known_hosts: PathBuf,
    pub zinga_host: Ipv6Addr,
    pub zinga_port: u16,
    pub zinga_user: String,
    pub zinga_identity_file: PathBuf,
    pub zinga_known_hosts: PathBuf,
    pub zinga_application_key_file: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalConfig {
    enabled: bool,
    host: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    identity_file: Option<PathBuf>,
    known_hosts: Option<PathBuf>,
    zinga_host: Option<String>,
    zinga_port: Option<u16>,
    zinga_user: Option<String>,
    zinga_identity_file: Option<PathBuf>,
    zinga_known_hosts: Option<PathBuf>,
    zinga_application_key_file: Option<PathBuf>,
}

impl RagnoConfig {
    /// Missing config disables dispatch. The referenced file contains paths and
    /// endpoints only; private key contents are never loaded by the MCP server.
    pub fn from_env() -> Result<Option<Self>, DispatchError> {
        let Some(path) = std::env::var_os("SWARM_RAGNO_CONFIG") else {
            return Ok(None);
        };
        let bytes = std::fs::read(path).map_err(|_| DispatchError::InvalidConfig)?;
        let local: LocalConfig =
            serde_json::from_slice(&bytes).map_err(|_| DispatchError::InvalidConfig)?;
        if !local.enabled {
            return Ok(None);
        }

        let config = Self {
            host: parse_host(local.host)?,
            port: required(local.port)?,
            user: required(local.user)?,
            identity_file: required(local.identity_file)?,
            known_hosts: required(local.known_hosts)?,
            zinga_host: parse_host(local.zinga_host)?,
            zinga_port: required(local.zinga_port)?,
            zinga_user: required(local.zinga_user)?,
            zinga_identity_file: required(local.zinga_identity_file)?,
            zinga_known_hosts: required(local.zinga_known_hosts)?,
            zinga_application_key_file: required(local.zinga_application_key_file)?,
        };
        config.validate()?;
        Ok(Some(config))
    }

    fn validate(&self) -> Result<(), DispatchError> {
        if !is_yggdrasil_address(self.host)
            || !is_yggdrasil_address(self.zinga_host)
            || self.port == 0
            || self.zinga_port == 0
            || !valid_user(&self.user)
            || !valid_user(&self.zinga_user)
            || !valid_path(&self.identity_file)
            || !valid_path(&self.known_hosts)
            || !valid_path(&self.zinga_identity_file)
            || !valid_path(&self.zinga_known_hosts)
            || !valid_path(&self.zinga_application_key_file)
        {
            return Err(DispatchError::InvalidConfig);
        }
        Ok(())
    }
}

fn required<T>(value: Option<T>) -> Result<T, DispatchError> {
    value.ok_or(DispatchError::InvalidConfig)
}

fn parse_host(value: Option<String>) -> Result<Ipv6Addr, DispatchError> {
    value
        .and_then(|host| host.parse().ok())
        .filter(|host| is_yggdrasil_address(*host))
        .ok_or(DispatchError::InvalidConfig)
}

fn is_yggdrasil_address(host: Ipv6Addr) -> bool {
    matches!(host.octets()[0], 2 | 3)
}

fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && user
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn valid_path(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && path
            .components()
            .all(|component| matches!(component, Component::RootDir | Component::Normal(_)))
        && path.to_str().is_some_and(|value| {
            value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-')
            })
        })
}

pub trait Transport: Send + Sync {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ()>> + Send + 'a>>;
}

/// Non-interactive SSH to the configured Yggdrasil host, pinned to its
/// dedicated known_hosts file and invoking only the fixed worker executable.
pub struct SshTransport {
    config: RagnoConfig,
}

impl SshTransport {
    pub fn new(config: RagnoConfig) -> Result<Self, DispatchError> {
        config.validate()?;
        Ok(Self { config })
    }

    fn remote_command(&self) -> String {
        format!(
            "{WORKER_COMMAND} {} {} {} {} {} {}",
            self.config.zinga_host,
            self.config.zinga_port,
            self.config.zinga_user,
            self.config.zinga_identity_file.display(),
            self.config.zinga_known_hosts.display(),
            self.config.zinga_application_key_file.display()
        )
    }
}

impl Transport for SshTransport {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ()>> + Send + 'a>> {
        Box::pin(async move {
            if frame.len() > MAX_WORKER_FRAME || !frame.ends_with(b"\n") {
                return Err(());
            }

            timeout(Duration::from_secs(35), async {
                let mut child = Command::new(SSH_BINARY)
                    .arg("-F")
                    .arg("/dev/null")
                    .args([
                        "-T",
                        "-6",
                        "-o",
                        "BatchMode=yes",
                        "-o",
                        "PreferredAuthentications=publickey",
                        "-o",
                        "IdentitiesOnly=yes",
                        "-o",
                        "IdentityAgent=none",
                        "-o",
                        "StrictHostKeyChecking=yes",
                        "-o",
                        "GlobalKnownHostsFile=/dev/null",
                        "-o",
                        "UpdateHostKeys=no",
                        "-o",
                        "PubkeyAcceptedAlgorithms=ssh-ed25519",
                        "-o",
                        "HostKeyAlgorithms=ssh-ed25519",
                        "-o",
                        "ForwardAgent=no",
                        "-o",
                        "ClearAllForwardings=yes",
                    ])
                    .arg("-o")
                    .arg(format!(
                        "UserKnownHostsFile={}",
                        self.config.known_hosts.display()
                    ))
                    .arg("-i")
                    .arg(&self.config.identity_file)
                    .arg("-p")
                    .arg(self.config.port.to_string())
                    .arg("-l")
                    .arg(&self.config.user)
                    .arg(self.config.host.to_string())
                    .arg(self.remote_command())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .spawn()
                    .map_err(|_| ())?;

                let mut stdin = child.stdin.take().ok_or(())?;
                stdin.write_all(frame).await.map_err(|_| ())?;
                stdin.shutdown().await.map_err(|_| ())?;
                drop(stdin);

                let stdout = child.stdout.take().ok_or(())?;
                let mut output = Vec::new();
                stdout
                    .take((MAX_WORKER_FRAME + 1) as u64)
                    .read_to_end(&mut output)
                    .await
                    .map_err(|_| ())?;
                if output.len() > MAX_WORKER_FRAME || !child.wait().await.map_err(|_| ())?.success()
                {
                    return Err(());
                }
                Ok(output)
            })
            .await
            .map_err(|_| ())?
        })
    }
}

#[derive(Serialize)]
struct Assignment<'a> {
    id: &'a str,
    agent: &'a str,
    description: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkerReport {
    id: Option<String>,
    status: String,
    error: Option<String>,
    revocation: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DispatchResult {
    pub job_id: String,
    pub agent_id: String,
    pub destination_node_id: String,
    pub status: String,
    pub duplicate: bool,
    pub prior_status: Option<String>,
    pub worker_id: Option<String>,
    pub worker_status: Option<String>,
    pub error: Option<String>,
    pub revocation: Option<String>,
}

pub struct RagnoDispatcher {
    db: Database,
    config: Option<RagnoConfig>,
    transport: Option<Arc<dyn Transport>>,
}

impl RagnoDispatcher {
    pub fn disabled(db: Database) -> Self {
        Self {
            db,
            config: None,
            transport: None,
        }
    }

    pub fn enabled(
        db: Database,
        config: RagnoConfig,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, DispatchError> {
        config.validate()?;
        Ok(Self {
            db,
            config: Some(config),
            transport: Some(transport),
        })
    }

    pub fn ssh(db: Database, config: RagnoConfig) -> Result<Self, DispatchError> {
        let transport = Arc::new(SshTransport::new(config.clone())?);
        Self::enabled(db, config, transport)
    }

    pub async fn dispatch(
        &self,
        job_id: &str,
        description: &str,
    ) -> Result<DispatchResult, DispatchError> {
        if self.config.is_none() || self.transport.is_none() {
            return Err(DispatchError::Disabled);
        }
        if !valid_job_id(job_id) || description.trim().is_empty() || description.len() > 4096 {
            return Err(DispatchError::InvalidRequest);
        }
        let max_agent = "x".repeat(64);
        serialize_assignment(job_id, &max_agent, description)?;

        if let Some(result) = self.existing_dispatch(job_id).await? {
            return self.duplicate_result(result).await;
        }

        let (agent_id, agent_role, node_id) = match self.reserve(job_id).await {
            Ok(reservation) => reservation,
            Err(DispatchError::Duplicate) => {
                let Some(result) = self.existing_dispatch(job_id).await? else {
                    return Err(DispatchError::Duplicate);
                };
                return self.duplicate_result(result).await;
            }
            Err(error) => return Err(error),
        };
        let frame = serialize_assignment(job_id, &agent_role, description)?;
        let Some(transport) = &self.transport else {
            return Err(DispatchError::Disabled);
        };
        let transport_result = transport.exchange(&frame).await;

        let outcome = match transport_result {
            Ok(response) => evaluate_response(&response, job_id),
            Err(()) => WorkerOutcome::unknown("transport_uncertain", None, None, None),
        };
        self.finish(job_id, &node_id, &outcome).await?;

        Ok(DispatchResult {
            job_id: job_id.to_string(),
            agent_id,
            destination_node_id: node_id,
            status: outcome.status.to_string(),
            duplicate: false,
            prior_status: None,
            worker_id: outcome.worker_id.clone(),
            worker_status: outcome.worker_status.clone(),
            error: outcome.error.clone(),
            revocation: outcome.revocation.clone(),
        })
    }

    async fn existing_dispatch(
        &self,
        job_id: &str,
    ) -> Result<Option<DispatchResult>, DispatchError> {
        sqlx::query_as::<_, (String, String, String, String, Option<String>, Option<String>, Option<String>, Option<String>)>(
            "SELECT job_id, agent_id, node_id, status, worker_id, worker_status, worker_error, revocation
             FROM ragno_dispatches WHERE job_id = ?",
        )
        .bind(job_id)
        .fetch_optional(self.db.pool())
        .await
        .map(|row| {
            row.map(
                |(job_id, agent_id, destination_node_id, status, worker_id, worker_status, error, revocation)| {
                    DispatchResult {
                        job_id,
                        agent_id,
                        destination_node_id,
                        status,
                        duplicate: false,
                        prior_status: None,
                        worker_id,
                        worker_status,
                        error,
                        revocation,
                    }
                },
            )
        })
        .map_err(Into::into)
    }

    async fn duplicate_result(
        &self,
        result: DispatchResult,
    ) -> Result<DispatchResult, DispatchError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO audit_log
             (timestamp, from_node, to_node, event_type, message_id, details)
             VALUES (?, 'ALE', ?, 'RAGNO_SIMULATION_DUPLICATE', ?, ?)",
        )
        .bind(now)
        .bind(&result.destination_node_id)
        .bind(&result.job_id)
        .bind(json!({ "prior_status": result.status }).to_string())
        .execute(self.db.pool())
        .await?;
        Ok(result.into_duplicate())
    }

    async fn reserve(&self, job_id: &str) -> Result<(String, String, String), DispatchError> {
        let mut tx = self.db.pool().begin().await?;
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE jobs
             SET state = 'running', updated_at = ?
             WHERE id = ? AND state = 'assigned'
               AND (SELECT COUNT(*) FROM nodes WHERE role = 'RAGNO') = 1
               AND EXISTS (
                   SELECT 1 FROM agents
                   WHERE agents.id = jobs.agent_id
                     AND agents.role IN (
                       'apache2', 'backend-project', 'bash', 'fail2ban', 'falco',
                       'html-frontend', 'nftables', 'nftables-cli',
                       'orchestratore-etc', 'orchestratore-home',
                       'orchestratore-var', 'servicess-orchestrator',
                       'static-deploy', 'tor', 'yggdrasil'
                     )
               )",
        )
        .bind(&now)
        .bind(job_id)
        .execute(&mut *tx)
        .await?;

        if result.rows_affected() != 1 {
            tx.rollback().await?;
            if self.existing_dispatch(job_id).await?.is_some() {
                return Err(DispatchError::Duplicate);
            }
            return Err(DispatchError::NotAssignedToRagno);
        }

        let (agent_id, agent_role, node_id): (String, String, String) = sqlx::query_as(
            "SELECT jobs.agent_id, agents.role,
                    (SELECT id FROM nodes WHERE role = 'RAGNO')
             FROM jobs
             JOIN agents ON agents.id = jobs.agent_id
             WHERE jobs.id = ?",
        )
        .bind(job_id)
        .fetch_one(&mut *tx)
        .await?;

        if !WORKER_AGENTS.contains(&agent_role.as_str()) {
            tx.rollback().await?;
            return Err(DispatchError::NotAssignedToRagno);
        }

        sqlx::query(
            "INSERT INTO ragno_dispatches
             (job_id, agent_id, node_id, status, started_at)
             VALUES (?, ?, ?, 'reserved', ?)",
        )
        .bind(job_id)
        .bind(&agent_id)
        .bind(&node_id)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO audit_log
             (timestamp, from_node, to_node, event_type, message_id, details)
             VALUES (?, 'ALE', ?, 'RAGNO_SIMULATION_RESERVED', ?, ?)",
        )
        .bind(&now)
        .bind(&node_id)
        .bind(job_id)
        .bind(json!({ "agent_id": agent_id }).to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((agent_id, agent_role, node_id))
    }

    async fn finish(
        &self,
        job_id: &str,
        node_id: &str,
        outcome: &WorkerOutcome,
    ) -> Result<(), DispatchError> {
        let mut tx = self.db.pool().begin().await?;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE ragno_dispatches
             SET status = ?, worker_id = ?, worker_status = ?, worker_error = ?,
                 revocation = ?, completed_at = ?
             WHERE job_id = ? AND status = 'reserved'",
        )
        .bind(outcome.status)
        .bind(&outcome.worker_id)
        .bind(&outcome.worker_status)
        .bind(&outcome.error)
        .bind(&outcome.revocation)
        .bind(&now)
        .bind(job_id)
        .execute(&mut *tx)
        .await?;

        let job_state = match outcome.status {
            "simulated" => Some("done"),
            "failed" => Some("failed"),
            _ => None,
        };
        if let Some(job_state) = job_state {
            sqlx::query(
                "UPDATE jobs SET state = ?, updated_at = ? WHERE id = ? AND state = 'running'",
            )
            .bind(job_state)
            .bind(&now)
            .bind(job_id)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query(
            "INSERT INTO audit_log
             (timestamp, from_node, to_node, event_type, message_id, details)
             VALUES (?, 'ALE', ?, 'RAGNO_SIMULATION_RESULT', ?, ?)",
        )
        .bind(&now)
        .bind(node_id)
        .bind(job_id)
        .bind(
            json!({
                "status": outcome.status,
                "worker_id": outcome.worker_id,
                "worker_status": outcome.worker_status,
                "error": outcome.error,
                "revocation": outcome.revocation
            })
            .to_string(),
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

impl DispatchResult {
    fn into_duplicate(mut self) -> Self {
        self.duplicate = true;
        self.prior_status = Some(self.status.clone());
        self.status = "duplicate".to_string();
        self
    }
}

fn valid_job_id(job_id: &str) -> bool {
    !job_id.is_empty()
        && job_id.len() <= 64
        && job_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn serialize_assignment(
    job_id: &str,
    agent: &str,
    description: &str,
) -> Result<Vec<u8>, DispatchError> {
    let mut frame = serde_json::to_vec(&Assignment {
        id: job_id,
        agent,
        description,
    })
    .map_err(|_| DispatchError::InvalidRequest)?;
    frame.push(b'\n');
    if frame.len() > MAX_WORKER_FRAME {
        return Err(DispatchError::InvalidRequest);
    }
    Ok(frame)
}

struct WorkerOutcome {
    status: &'static str,
    worker_id: Option<String>,
    worker_status: Option<String>,
    error: Option<String>,
    revocation: Option<String>,
}

impl WorkerOutcome {
    fn unknown(
        error: &str,
        worker_id: Option<String>,
        worker_status: Option<String>,
        revocation: Option<String>,
    ) -> Self {
        Self {
            status: "unknown",
            worker_id,
            worker_status,
            error: Some(error.to_string()),
            revocation,
        }
    }
}

fn evaluate_response(response: &[u8], job_id: &str) -> WorkerOutcome {
    if response.len() > MAX_WORKER_FRAME
        || !response.ends_with(b"\n")
        || response[..response.len().saturating_sub(1)].contains(&b'\n')
    {
        return WorkerOutcome::unknown("invalid_worker_response", None, None, None);
    }
    let report: WorkerReport = match serde_json::from_slice(&response[..response.len() - 1]) {
        Ok(report) => report,
        Err(_) => return WorkerOutcome::unknown("invalid_worker_response", None, None, None),
    };
    let safe_error = report.error.as_deref().map(safe_worker_error);
    let worker_id = report.id.clone();
    let worker_status = report.status.clone();
    let revocation = report.revocation.clone();

    if report.id.as_deref() != Some(job_id)
        || !matches!(
            report.revocation.as_str(),
            "revoked" | "unknown" | "not_attempted"
        )
    {
        return WorkerOutcome::unknown(
            "worker_response_mismatch",
            worker_id,
            Some(worker_status),
            Some(revocation),
        );
    }

    if report.status == "simulated" && report.error.is_none() && report.revocation == "revoked" {
        return WorkerOutcome {
            status: "simulated",
            worker_id,
            worker_status: Some(worker_status),
            error: None,
            revocation: Some(revocation),
        };
    }

    if report.status == "failed" && report.revocation != "unknown" {
        return WorkerOutcome {
            status: "failed",
            worker_id,
            worker_status: Some(worker_status),
            error: safe_error,
            revocation: Some(revocation),
        };
    }

    WorkerOutcome::unknown(
        safe_error.as_deref().unwrap_or("worker_outcome_uncertain"),
        worker_id,
        Some(worker_status),
        Some(revocation),
    )
}

fn safe_worker_error(error: &str) -> String {
    const ERRORS: &[&str] = &[
        "message_too_large",
        "invalid_json",
        "unknown_agent",
        "invalid_assignment",
        "duplicate",
        "message_limit",
        "authentication_failed",
        "simulation_and_revocation_failed",
        "revocation_failed",
        "simulation_failed",
        "invalid_configuration",
        "key_unavailable",
        "invalid_key",
        "input_timeout",
        "incomplete_message",
        "input_error",
    ];
    if ERRORS.contains(&error) {
        error.to_string()
    } else {
        "worker_error".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{DispatchError, RagnoConfig, RagnoDispatcher, Transport};
    use crate::{Database, Dispatcher, NodeRole, Registry};
    use serde_json::{json, Value};
    use std::{
        future::Future,
        net::Ipv6Addr,
        pin::Pin,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc, Mutex,
        },
        time::Duration,
    };

    struct MockTransport {
        response: Result<Vec<u8>, ()>,
        calls: AtomicUsize,
        frames: Mutex<Vec<Vec<u8>>>,
        delay: bool,
    }

    impl MockTransport {
        fn response(value: Value) -> Arc<Self> {
            let mut response = serde_json::to_vec(&value).unwrap();
            response.push(b'\n');
            Arc::new(Self {
                response: Ok(response),
                calls: AtomicUsize::new(0),
                frames: Mutex::new(Vec::new()),
                delay: false,
            })
        }

        fn unavailable() -> Arc<Self> {
            Arc::new(Self {
                response: Err(()),
                calls: AtomicUsize::new(0),
                frames: Mutex::new(Vec::new()),
                delay: false,
            })
        }
    }

    impl Transport for MockTransport {
        fn exchange<'a>(
            &'a self,
            frame: &'a [u8],
        ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ()>> + Send + 'a>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.frames.lock().unwrap().push(frame.to_vec());
                if self.delay {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                self.response.clone()
            })
        }
    }

    fn config() -> RagnoConfig {
        RagnoConfig {
            host: "200::1".parse::<Ipv6Addr>().unwrap(),
            port: 22,
            user: "ale".to_string(),
            identity_file: "/tmp/ale_ragno_id".into(),
            known_hosts: "/tmp/ale_ragno_hosts".into(),
            zinga_host: "200::2".parse().unwrap(),
            zinga_port: 22,
            zinga_user: "ragno".to_string(),
            zinga_identity_file: "/var/lib/ragno/zinga_id".into(),
            zinga_known_hosts: "/var/lib/ragno/zinga_hosts".into(),
            zinga_application_key_file: "/var/lib/ragno/app_key".into(),
        }
    }

    async fn assigned_job(agent_role: &str) -> (Database, String, String, String) {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db.clone());
        let ragno = registry.register_node(NodeRole::Ragno).await.unwrap();
        let project = registry.create_project("test").await.unwrap();
        let agent = registry
            .register_agent(&project.id, agent_role)
            .await
            .unwrap();
        let dispatcher = Dispatcher::new(db.clone());
        let job = dispatcher.create_job(agent.id.clone()).await.unwrap();
        dispatcher.assign_job(&job.id, &agent.id).await.unwrap();
        (db, job.id, agent.id, ragno.id)
    }

    #[tokio::test]
    async fn successful_worker_result_is_verified_audited_and_deduplicated() {
        let (db, job_id, agent_id, ragno_id) = assigned_job("apache2").await;
        let transport = MockTransport::response(
            json!({"id":job_id,"status":"simulated","error":null,"revocation":"revoked"}),
        );
        let dispatcher = RagnoDispatcher::enabled(db.clone(), config(), transport.clone()).unwrap();

        let result = dispatcher
            .dispatch(&job_id, "Analisi simulata")
            .await
            .unwrap();
        assert_eq!(result.status, "simulated");
        assert_eq!(result.agent_id, agent_id);
        assert_eq!(result.destination_node_id, ragno_id);
        assert_eq!(result.worker_id.as_deref(), Some(job_id.as_str()));
        assert_eq!(result.revocation.as_deref(), Some("revoked"));

        let frame = transport.frames.lock().unwrap()[0].clone();
        let assignment: Value = serde_json::from_slice(&frame[..frame.len() - 1]).unwrap();
        assert_eq!(
            assignment,
            json!({
                "id": job_id,
                "agent": "apache2",
                "description": "Analisi simulata"
            })
        );

        let repeated = RagnoDispatcher::enabled(db.clone(), config(), transport.clone())
            .unwrap()
            .dispatch(&job_id, "Analisi simulata")
            .await
            .unwrap();
        assert!(repeated.duplicate);
        assert_eq!(repeated.status, "duplicate");
        assert_eq!(repeated.prior_status.as_deref(), Some("simulated"));
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);

        let state: (String,) = sqlx::query_as("SELECT state FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(state.0, "done");
        let audits: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM audit_log WHERE message_id = ?")
            .bind(&job_id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(audits.0, 3);
    }

    #[tokio::test]
    async fn deduplication_survives_database_reopen() {
        let path =
            std::env::temp_dir().join(format!("ale-ragno-dispatch-{}.db", uuid::Uuid::new_v4()));
        let transport = MockTransport::response(
            json!({"id":"persisted-job","status":"simulated","error":null,"revocation":"revoked"}),
        );
        {
            let db = Database::new(&path).await.unwrap();
            db.init_schema().await.unwrap();
            let registry = Registry::new(db.clone());
            registry.register_node(NodeRole::Ragno).await.unwrap();
            let project = registry.create_project("test").await.unwrap();
            let agent = registry
                .register_agent(&project.id, "apache2")
                .await
                .unwrap();
            let jobs = Dispatcher::new(db.clone());
            let job = jobs.create_job(agent.id.clone()).await.unwrap();
            sqlx::query("UPDATE jobs SET id = 'persisted-job' WHERE id = ?")
                .bind(&job.id)
                .execute(db.pool())
                .await
                .unwrap();
            jobs.assign_job("persisted-job", &agent.id).await.unwrap();
            let dispatcher =
                RagnoDispatcher::enabled(db.clone(), config(), transport.clone()).unwrap();
            dispatcher
                .dispatch("persisted-job", "Persisted deduplication")
                .await
                .unwrap();
        }

        {
            let db = Database::new(&path).await.unwrap();
            db.init_schema().await.unwrap();
            let result = RagnoDispatcher::enabled(db, config(), transport.clone())
                .unwrap()
                .dispatch("persisted-job", "Persisted deduplication")
                .await;
            assert!(result.unwrap().duplicate);
        }
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn uncertain_transport_outcome_is_persisted_and_never_retried() {
        let (db, job_id, _, _) = assigned_job("apache2").await;
        let transport = MockTransport::unavailable();
        let dispatcher = RagnoDispatcher::enabled(db.clone(), config(), transport.clone()).unwrap();

        let result = dispatcher
            .dispatch(&job_id, "Analisi simulata")
            .await
            .unwrap();
        assert_eq!(result.status, "unknown");
        assert_eq!(result.error.as_deref(), Some("transport_uncertain"));

        let repeated = RagnoDispatcher::enabled(db.clone(), config(), transport.clone())
            .unwrap()
            .dispatch(&job_id, "Analisi simulata")
            .await
            .unwrap();
        assert!(repeated.duplicate);
        assert_eq!(repeated.prior_status.as_deref(), Some("unknown"));
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);

        let row: (String, String) =
            sqlx::query_as("SELECT status, worker_error FROM ragno_dispatches WHERE job_id = ?")
                .bind(&job_id)
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert_eq!(
            row,
            ("unknown".to_string(), "transport_uncertain".to_string())
        );
    }

    #[tokio::test]
    async fn mismatched_worker_id_never_completes_the_job() {
        let (db, job_id, _, _) = assigned_job("apache2").await;
        let transport = MockTransport::response(
            json!({"id":"other-job","status":"simulated","error":null,"revocation":"revoked"}),
        );
        let dispatcher = RagnoDispatcher::enabled(db.clone(), config(), transport).unwrap();

        let result = dispatcher
            .dispatch(&job_id, "Analisi simulata")
            .await
            .unwrap();
        assert_eq!(result.status, "unknown");
        assert_eq!(result.error.as_deref(), Some("worker_response_mismatch"));
        let state: (String,) = sqlx::query_as("SELECT state FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(state.0, "running");
    }

    #[tokio::test]
    async fn unconfirmed_revocation_is_an_uncertain_result() {
        let (db, job_id, _, _) = assigned_job("apache2").await;
        let transport = MockTransport::response(
            json!({"id":job_id,"status":"simulated","error":null,"revocation":"unknown"}),
        );
        let dispatcher = RagnoDispatcher::enabled(db.clone(), config(), transport).unwrap();

        let result = dispatcher
            .dispatch(&job_id, "Analisi simulata")
            .await
            .unwrap();
        assert_eq!(result.status, "unknown");
        assert_eq!(result.revocation.as_deref(), Some("unknown"));
        let state: (String,) = sqlx::query_as("SELECT state FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(state.0, "running");
    }

    #[tokio::test]
    async fn only_catalogued_ragno_agents_can_be_reserved() {
        let (db, job_id, _, _) = assigned_job("backend").await;
        let transport = MockTransport::response(
            json!({"id":job_id,"status":"simulated","error":null,"revocation":"revoked"}),
        );
        let dispatcher = RagnoDispatcher::enabled(db.clone(), config(), transport.clone()).unwrap();

        assert!(matches!(
            dispatcher.dispatch(&job_id, "Analisi simulata").await,
            Err(DispatchError::NotAssignedToRagno)
        ));
        assert_eq!(transport.calls.load(Ordering::SeqCst), 0);
        let state: (String,) = sqlx::query_as("SELECT state FROM jobs WHERE id = ?")
            .bind(&job_id)
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(state.0, "assigned");
    }

    #[tokio::test]
    async fn disabled_by_default_and_concurrent_calls_acquire_only_once() {
        let (db, job_id, _, _) = assigned_job("apache2").await;
        let disabled = RagnoDispatcher::disabled(db.clone());
        assert!(matches!(
            disabled.dispatch(&job_id, "Analisi simulata").await,
            Err(DispatchError::Disabled)
        ));

        let mut transport = MockTransport::response(
            json!({"id":job_id,"status":"simulated","error":null,"revocation":"revoked"}),
        );
        Arc::get_mut(&mut transport).unwrap().delay = true;
        let dispatcher = RagnoDispatcher::enabled(db, config(), transport.clone()).unwrap();
        let (first, second) = tokio::join!(
            dispatcher.dispatch(&job_id, "Analisi simulata"),
            dispatcher.dispatch(&job_id, "Analisi simulata")
        );
        let results = [first.unwrap(), second.unwrap()];
        assert_eq!(
            results
                .iter()
                .filter(|result| result.status == "simulated")
                .count(),
            1
        );
        assert_eq!(results.iter().filter(|result| result.duplicate).count(), 1);
        assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn ambiguous_multiple_ragno_destinations_are_rejected() {
        let (db, job_id, _, _) = assigned_job("apache2").await;
        Registry::new(db.clone())
            .register_node(NodeRole::Ragno)
            .await
            .unwrap();
        let transport = MockTransport::unavailable();
        let dispatcher = RagnoDispatcher::enabled(db, config(), transport.clone()).unwrap();

        assert!(matches!(
            dispatcher.dispatch(&job_id, "Analisi simulata").await,
            Err(DispatchError::NotAssignedToRagno)
        ));
        assert_eq!(transport.calls.load(Ordering::SeqCst), 0);
    }
}
