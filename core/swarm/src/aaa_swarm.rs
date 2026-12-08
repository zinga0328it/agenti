//! AAA specialist catalogue, permits and bounded read-only executors.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};
use std::collections::HashSet;
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;

#[derive(Clone, Copy)]
struct Specialist {
    id: &'static str,
    competence: &'static str,
    checks: &'static [&'static str],
}

#[derive(Clone, Debug, Serialize)]
pub struct AaaAgentSpec {
    pub agent_role: String,
    pub specialist: String,
    pub operation: String,
    pub directory: String,
}

pub fn aaa_agent_specs() -> Vec<AaaAgentSpec> {
    SPECIALISTS
        .iter()
        .map(|specialist| AaaAgentSpec {
            agent_role: specialist.id.to_string(),
            specialist: specialist.id.to_string(),
            operation: specialist.checks[0].to_string(),
            directory: format!("/var/lib/aaa-swarm/agents/{}", specialist.id),
        })
        .collect()
}

const SPECIALISTS: &[Specialist] = &[
    Specialist {
        id: "aaa-hardware",
        competence: "Hardware inventory and capacity",
        checks: &["hardware"],
    },
    Specialist {
        id: "aaa-boot",
        competence: "Boot target and startup configuration",
        checks: &["boot"],
    },
    Specialist {
        id: "aaa-services",
        competence: "systemd service status and orchestration",
        checks: &["services"],
    },
    Specialist {
        id: "aaa-network",
        competence: "Network interfaces and addressing",
        checks: &["network"],
    },
    Specialist {
        id: "aaa-yggdrasil",
        competence: "Yggdrasil and ZeroTier mesh status",
        checks: &["yggdrasil"],
    },
    Specialist {
        id: "aaa-edge-network",
        competence: "Firewall, VPN, and Tor service status",
        checks: &["edge_network"],
    },
    Specialist {
        id: "aaa-identity",
        competence: "SSH and system identity service status",
        checks: &["identity"],
    },
    Specialist {
        id: "aaa-security",
        competence: "AppArmor and Fail2Ban status",
        checks: &["security"],
    },
    Specialist {
        id: "aaa-containers",
        competence: "Docker and containerd status",
        checks: &["containers"],
    },
    Specialist {
        id: "aaa-postgresql",
        competence: "PostgreSQL cluster status and version metadata",
        checks: &["postgresql"],
    },
    Specialist {
        id: "aaa-application",
        competence: "Apache web service status",
        checks: &["application"],
    },
    Specialist {
        id: "aaa-python",
        competence: "Python runtime version",
        checks: &["python"],
    },
    Specialist {
        id: "aaa-dipendenti-api",
        competence: "Dipendenti API and Flask test service status",
        checks: &["dipendenti_api"],
    },
    Specialist {
        id: "aaa-ftth",
        competence: "FTTH service and bot status",
        checks: &["ftth"],
    },
    Specialist {
        id: "aaa-torciabook",
        competence: "Torciabook application service status",
        checks: &["torciabook"],
    },
    Specialist {
        id: "aaa-backup",
        competence: "Backup directory inventory",
        checks: &["backup"],
    },
    Specialist {
        id: "aaa-scheduling",
        competence: "Systemd timer inventory",
        checks: &["scheduling"],
    },
    Specialist {
        id: "aaa-observability",
        competence: "Logging and resource monitoring service status",
        checks: &["observability"],
    },
    Specialist {
        id: "aaa-updates",
        competence: "Snap and unattended-upgrade service status",
        checks: &["updates"],
    },
    Specialist {
        id: "aaa-peripherals",
        competence: "Printing, Bluetooth, and modem service status",
        checks: &["peripherals"],
    },
];

const AAA_PERMIT_DOMAIN: &[u8] = b"ale-swarm/zinga/aaa/task/v1\0";
const AAA_PERMIT_LIFETIME: i64 = 90;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AaaPermit {
    pub sender: String,
    pub recipient: String,
    pub specialist: String,
    pub operation: String,
    pub payload_sha256: String,
    pub issued_at: i64,
    pub expires_at: i64,
    pub nonce: String,
    pub signature: String,
}

pub fn canonical_json_payload(payload: &[u8]) -> Result<Vec<u8>, String> {
    let value: Value =
        serde_json::from_slice(payload).map_err(|_| "Payload must be valid JSON.".to_string())?;
    serde_json::to_vec(&value).map_err(|_| "Payload cannot be canonicalized.".to_string())
}

pub fn aaa_permit_message(permit: &AaaPermit) -> Vec<u8> {
    let mut message = AAA_PERMIT_DOMAIN.to_vec();
    for field in [
        permit.sender.as_bytes(),
        permit.recipient.as_bytes(),
        permit.specialist.as_bytes(),
        permit.operation.as_bytes(),
        permit.payload_sha256.as_bytes(),
        &permit.issued_at.to_be_bytes(),
        &permit.expires_at.to_be_bytes(),
        permit.nonce.as_bytes(),
    ] {
        message.extend_from_slice(&(field.len() as u64).to_be_bytes());
        message.extend_from_slice(field);
    }
    message
}

pub struct AaaPermitVerifier {
    key: VerifyingKey,
    used_nonces: HashSet<String>,
    persistent: Option<SqlitePool>,
}

impl AaaPermitVerifier {
    pub fn new(key: VerifyingKey) -> Self {
        Self {
            key,
            used_nonces: HashSet::new(),
            persistent: None,
        }
    }

    pub async fn open(key: VerifyingKey, path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("Permit database directory unavailable: {error}"))?;
        }
        let url = format!("sqlite://{}?mode=rwc", path.display());
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .map_err(|error| format!("Permit database unavailable: {error}"))?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS aaa_used_nonces (
                nonce TEXT PRIMARY KEY,
                used_at INTEGER NOT NULL,
                payload_sha256 TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .map_err(|error| format!("Permit replay state unavailable: {error}"))?;
        Ok(Self {
            key,
            used_nonces: HashSet::new(),
            persistent: Some(pool),
        })
    }

    fn validate(&self, permit: &AaaPermit, payload: &[u8], now: i64) -> Result<(), String> {
        let payload = canonical_json_payload(payload)?;
        if permit.sender != "node:ale"
            || permit.recipient != "aaa"
            || permit.issued_at < 0
            || permit.issued_at > now
            || permit.expires_at <= now
            || permit.issued_at.checked_add(AAA_PERMIT_LIFETIME) != Some(permit.expires_at)
            || permit.nonce.len() != 64
            || !permit.nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
            || permit.payload_sha256 != hex::encode(Sha256::digest(&payload))
            || !SPECIALISTS.iter().any(|specialist| {
                specialist.id == permit.specialist
                    && specialist.checks.contains(&permit.operation.as_str())
            })
        {
            return Err("AAA permit is invalid or out of scope".into());
        }

        let signature = hex::decode(&permit.signature)
            .map_err(|_| "AAA permit signature is malformed".to_string())?;
        let signature = Signature::from_slice(&signature)
            .map_err(|_| "AAA permit signature is malformed".to_string())?;
        self.key
            .verify_strict(&aaa_permit_message(permit), &signature)
            .map_err(|_| "AAA permit signature is invalid".to_string())
    }

    pub fn verify(&mut self, permit: &AaaPermit, payload: &[u8]) -> Result<(), String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "System clock unavailable".to_string())?
            .as_secs();
        let now = i64::try_from(now).map_err(|_| "System clock out of range".to_string())?;
        self.validate(permit, payload, now)?;
        if self.used_nonces.contains(&permit.nonce) {
            return Err("AAA permit nonce was already used".into());
        }
        self.used_nonces.insert(permit.nonce.clone());
        Ok(())
    }

    pub async fn verify_persistent(
        &mut self,
        permit: &AaaPermit,
        payload: &[u8],
    ) -> Result<(), String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "System clock unavailable".to_string())?
            .as_secs();
        let now = i64::try_from(now).map_err(|_| "System clock out of range".to_string())?;
        self.validate(permit, payload, now)?;
        let pool = self
            .persistent
            .as_ref()
            .ok_or_else(|| "AAA permit replay database is unavailable".to_string())?;
        let result = sqlx::query(
            "INSERT OR IGNORE INTO aaa_used_nonces(nonce,used_at,payload_sha256) VALUES (?1,?2,?3)",
        )
        .bind(&permit.nonce)
        .bind(now)
        .bind(&permit.payload_sha256)
        .execute(pool)
        .await
        .map_err(|error| format!("Permit replay state unavailable: {error}"))?;
        if result.rows_affected() != 1 {
            return Err("AAA permit nonce was already used".into());
        }
        Ok(())
    }
}

pub async fn execute_readonly_check(check: &str) -> Result<Value, String> {
    let (program, args) =
        readonly_command(check).ok_or_else(|| "Unknown or mutative AAA check".to_string())?;

    let output = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .map_err(|_| "AAA read-only check timed out".to_string())?
    .map_err(|_| "AAA read-only check could not start".to_string())?;

    Ok(json!({
        "node": "AAA",
        "check": check,
        "exit_success": output.status.success(),
        "exit_code": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout).trim().chars().take(4096).collect::<String>(),
        "stderr": String::from_utf8_lossy(&output.stderr).trim().chars().take(1024).collect::<String>(),
        "mutates_production": false,
    }))
}

fn readonly_command(check: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match check {
        "hardware" => ("lscpu", &["--json"]),
        "boot" => ("systemctl", &["get-default"]),
        "services" => (
            "systemctl",
            &[
                "--no-pager",
                "--plain",
                "list-units",
                "--type=service",
                "--state=running",
            ],
        ),
        "network" => ("ip", &["-brief", "address"]),
        "yggdrasil" => ("systemctl", &["is-active", "yggdrasil", "zerotier-one"]),
        "edge_network" => (
            "systemctl",
            &["is-active", "nftables", "ufw", "openvpn", "tor"],
        ),
        "identity" => ("systemctl", &["is-active", "ssh", "sssd"]),
        "security" => ("systemctl", &["is-active", "apparmor", "fail2ban"]),
        "containers" => ("systemctl", &["is-active", "docker", "containerd"]),
        "postgresql" => ("pg_lsclusters", &["--no-header"]),
        "application" => ("systemctl", &["is-active", "apache2"]),
        "python" => ("python3", &["--version"]),
        "dipendenti_api" => ("systemctl", &["is-active", "dipendenti-api", "test2-flask"]),
        "ftth" => ("systemctl", &["is-active", "ftth", "ftth-bot", "ftth_bot"]),
        "torciabook" => (
            "systemctl",
            &[
                "is-active",
                "torciabook-bot",
                "torciabook-magazzino",
                "torciabook-ordina",
            ],
        ),
        "backup" => ("ls", &["-la", "/var/backups"]),
        "scheduling" => ("systemctl", &["list-timers", "--all", "--no-pager"]),
        "observability" => (
            "systemctl",
            &["is-active", "rsyslog", "sysstat", "systemd-oomd"],
        ),
        "updates" => ("systemctl", &["is-active", "snapd", "unattended-upgrades"]),
        "peripherals" => (
            "systemctl",
            &["is-active", "cups", "bluetooth", "ModemManager"],
        ),
        _ => return None,
    })
}

pub fn list_specialists() -> Value {
    let items: Vec<Value> = SPECIALISTS
        .iter()
        .map(|specialist| {
            json!({
                "id": specialist.id,
                "competence": specialist.competence,
                "checks": specialist.checks,
                "privilege": "read_only",
            })
        })
        .collect();
    json!({"node": "AAA", "specialists": items})
}

pub fn plan_readonly_inventory(checks: &[String]) -> Result<Value, String> {
    if checks.is_empty() || checks.len() > SPECIALISTS.len() {
        return Err(format!(
            "Select between one and {} inventory checks.",
            SPECIALISTS.len()
        ));
    }
    let mut tasks = Vec::with_capacity(checks.len());
    for (index, check) in checks.iter().enumerate() {
        let specialist = SPECIALISTS
            .iter()
            .find(|specialist| specialist.checks.contains(&check.as_str()))
            .ok_or_else(|| format!("Inventory check `{check}` is not permitted."))?;
        tasks.push(json!({
            "task_id": format!("aaa-inventory-{:02}", index + 1),
            "specialist": specialist.id,
            "check": check,
            "scope": "AAA",
            "mode": "read_only",
            "mutates_production": false,
            "human_approval_required": false,
        }));
    }
    Ok(json!({
        "node": "AAA",
        "plan": tasks,
        "execution": "not_started",
        "note": "This is an inventory plan only; it does not connect to AAA or run commands.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specialist_catalog_covers_requested_competencies() {
        let catalog = list_specialists();
        let specialists = catalog["specialists"].as_array().unwrap();
        assert_eq!(specialists.len(), 20);
        for id in [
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
        ] {
            assert!(specialists.iter().any(|specialist| specialist["id"] == id));
        }
        assert!(specialists
            .iter()
            .all(|specialist| specialist["privilege"] == "read_only"));
    }

    #[test]
    fn every_specialist_check_maps_to_a_fixed_read_only_command() {
        let mut specialist_ids = HashSet::new();
        for specialist in SPECIALISTS {
            assert!(specialist_ids.insert(specialist.id));
            assert_eq!(specialist.checks.len(), 1);
            assert!(readonly_command(specialist.checks[0]).is_some());
        }
    }

    #[test]
    fn read_only_plan_rejects_mutative_or_unknown_checks() {
        let plan = plan_readonly_inventory(&["postgresql".into(), "hardware".into()]).unwrap();
        assert_eq!(plan["execution"], "not_started");
        assert_eq!(plan["plan"][0]["mutates_production"], false);
        assert!(plan_readonly_inventory(&["shell".into()]).is_err());
        assert!(plan_readonly_inventory(&[]).is_err());
    }

    #[test]
    fn readonly_plan_accepts_all_twenty_specialists() {
        let checks: Vec<String> = SPECIALISTS
            .iter()
            .map(|specialist| specialist.checks[0].to_string())
            .collect();
        let plan = plan_readonly_inventory(&checks).unwrap();
        assert_eq!(plan["plan"].as_array().unwrap().len(), 20);
        assert_eq!(plan["execution"], "not_started");
    }

    fn signed_permit(now: i64, nonce: &str, recipient: &str) -> (AaaPermit, VerifyingKey) {
        use ed25519_dalek::Signer;
        let key = ed25519_dalek::SigningKey::from_bytes(&[23; 32]);
        let payload = br#"{"check":"hardware"}"#;
        let mut permit = AaaPermit {
            sender: "node:ale".into(),
            recipient: recipient.into(),
            specialist: "aaa-hardware".into(),
            operation: "hardware".into(),
            payload_sha256: hex::encode(Sha256::digest(payload)),
            issued_at: now,
            expires_at: now + AAA_PERMIT_LIFETIME,
            nonce: nonce.into(),
            signature: String::new(),
        };
        permit.signature = hex::encode(key.sign(&aaa_permit_message(&permit)).to_bytes());
        (permit, key.verifying_key())
    }

    #[test]
    fn canonical_payload_is_same_across_property_order_and_whitespace() {
        let compact = br#"{"check":"python","extra":1}"#;
        let reordered = br#"{ "extra" : 1, "check" : "python" }"#;
        assert_eq!(
            canonical_json_payload(compact).unwrap(),
            canonical_json_payload(reordered).unwrap()
        );
        assert!(canonical_json_payload(b"{not-json}").is_err());
    }

    #[tokio::test]
    async fn persistent_aaa_nonce_replay_survives_verifier_reopen() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let payload = br#"{"check":"hardware"}"#;
        let (permit, key) = signed_permit(now, &"ac".repeat(32), "aaa");
        let path =
            std::env::temp_dir().join(format!("ale-aaa-permit-{}.sqlite", uuid::Uuid::new_v4()));

        let mut first = AaaPermitVerifier::open(key, &path).await.unwrap();
        assert!(first.verify_persistent(&permit, payload).await.is_ok());
        drop(first);

        let mut reopened = AaaPermitVerifier::open(key, &path).await.unwrap();
        assert!(reopened.verify_persistent(&permit, payload).await.is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn signed_aaa_permit_rejects_wrong_scope_expiry_and_replay() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let payload = br#"{"check":"hardware"}"#;
        let (permit, key) = signed_permit(now, &"ab".repeat(32), "aaa");
        let mut verifier = AaaPermitVerifier::new(key);
        assert!(verifier.verify(&permit, payload).is_ok());
        assert!(verifier.verify(&permit, payload).is_err());

        let (wrong_node, key) = signed_permit(now, &"cd".repeat(32), "ragno");
        let mut verifier = AaaPermitVerifier::new(key);
        assert!(verifier.verify(&wrong_node, payload).is_err());

        let (mut wrong_sender, key) = signed_permit(now, &"bc".repeat(32), "aaa");
        wrong_sender.sender = "node:ragno".into();
        let mut message = AaaPermitVerifier::new(key);
        use ed25519_dalek::Signer;
        let key_bytes = ed25519_dalek::SigningKey::from_bytes(&[23; 32]);
        wrong_sender.signature = hex::encode(
            key_bytes
                .sign(&aaa_permit_message(&wrong_sender))
                .to_bytes(),
        );
        assert!(message.verify(&wrong_sender, payload).is_err());

        let (expired, key) = signed_permit(now - 100, &"ef".repeat(32), "aaa");
        let mut verifier = AaaPermitVerifier::new(key);
        assert!(verifier.verify(&expired, payload).is_err());
    }
}
