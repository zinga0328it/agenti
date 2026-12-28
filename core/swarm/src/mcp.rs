//! MCP stdio server for Lia with bounded swarm coordination and local ALE
//! development workspaces.

use crate::{Broker, Database, Dispatcher, NodeRole, RagnoDispatcher, Registry};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const SERVER_NAME: &str = "ale-swarm-lia";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const MCP_VERSION: &str = "2025-06-18";
const MAX_PROJECT_NAME_LENGTH: usize = 128;
const MAX_AGENT_ROLE_LENGTH: usize = 64;
const MAX_MESSAGE_LENGTH: usize = 16 * 1024;
const MESSAGE_TYPES: &[&str] = &["TASK", "STATUS", "RESULT", "ERROR"];
const AI_AGENT_PROJECT_ID: &str = "project-ai-specialists";
const AI_AGENT_PROJECT_NAME: &str = "ALE AI Specialists";
type InboxMessageRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    String,
);
type RagnoDispatchRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);
const AI_AGENT_ROLES: &[(&str, &str, &str)] = &[
    ("codex", "Codex", "ale_dev_delegate"),
    ("codex-security", "Codex Security", "ale_dev_security_scan"),
];

pub async fn serve_stdio(db: Database) -> Result<(), Box<dyn std::error::Error>> {
    serve_stdio_with_ragno(db.clone(), RagnoDispatcher::disabled(db)).await
}

pub async fn serve_stdio_with_ragno(
    db: Database,
    ragno: RagnoDispatcher,
) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("ALE_SWARM_AAA_ENABLED").ok().as_deref() == Some("1") {
        bootstrap_aaa_dispatch_registry(&db)
            .await
            .map_err(std::io::Error::other)?;
    }
    if let Err(error) = crate::ale_dev::AleDev::new(db.clone()).resume().await {
        eprintln!("ALE development task recovery failed: {error}");
    }
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(request) => handle_message(&db, &ragno, request).await,
            Err(_) => Some(json_rpc_error(Value::Null, -32700, "Parse error")),
        };

        if let Some(response) = response {
            stdout.write_all(&serde_json::to_vec(&response)?).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }

    Ok(())
}

async fn handle_message(db: &Database, ragno: &RagnoDispatcher, request: Value) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request.get("method").and_then(Value::as_str);
    let Some(method) = method else {
        return id.map(|id| json_rpc_error(id, -32600, "Invalid Request"));
    };

    match method {
        "notifications/initialized" | "notifications/cancelled" => None,
        "initialize" => {
            let params = request.get("params").unwrap_or(&Value::Null);
            let requested_version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .filter(|version| matches!(*version, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                .unwrap_or(MCP_VERSION);
            id.map(|id| {
                json_rpc_result(
                    id,
                    json!({
                        "protocolVersion": requested_version,
                        "capabilities": { "tools": {} },
                        "serverInfo": {
                            "name": SERVER_NAME,
                            "version": SERVER_VERSION
                        },
                        "instructions": "Development operates under /home/ale/einstein using the existing authenticated MCP connector. Projects and experiments have local audit and rollback snapshots. Local actions do not use ZINGA; distributed node communication continues to use it. AAA checks use aaa_swarm_run_readonly_check and return structured executor results to this chat. Codex work uses swarm_run_codex_agent and Codex Security uses swarm_run_codex_security_agent; both return persistent task IDs and their outputs are retrieved with ale_dev_get_task. Security scans do not patch. For multi-agent meetings, summarize the returned results with swarm_submit_proposal; proposals remain pending for human approval, and no approval action is exposed through MCP."
                    }),
                )
            })
        }
        "ping" => id.map(|id| json_rpc_result(id, json!({}))),
        "tools/list" => id.map(|id| json_rpc_result(id, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let id = id?;
            let params = request.get("params").unwrap_or(&Value::Null);
            let name = params.get("name").and_then(Value::as_str);
            let args = params
                .get("arguments")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let result = match name {
                Some(name) => call_tool(db, ragno, name, &args).await,
                None => Err("A tool name is required.".to_string()),
            };
            Some(json_rpc_result(id, tool_result(result)))
        }
        _ => id.map(|id| json_rpc_error(id, -32601, "Method not found")),
    }
}

fn json_rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn json_rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn tool_result(result: Result<Value, String>) -> Value {
    match result {
        Ok(payload) => {
            let payload = match payload {
                Value::Array(items) => json!({ "items": items }),
                Value::Object(_) => payload,
                value => json!({ "value": value }),
            };
            json!({
                "content": [{ "type": "text", "text": payload.to_string() }],
                "structuredContent": payload,
                "isError": false
            })
        }
        Err(message) => json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true
        }),
    }
}

fn tool_definitions() -> Vec<Value> {
    vec![
        tool("swarm_list_nodes", "List swarm nodes", "List registered ALE, AAA, RAGNO, ZINGA, and LIA nodes. Registration is a role label and does not attest live reachability.", json!({}), &[]),
        tool("swarm_node_status", "Read node registration status", "Return the registry role and whether this connector has a live read-only adapter. Registration alone does not mean reachable.", json!({
            "node_id": { "type": "string", "minLength": 1, "maxLength": 128 }
        }), &["node_id"]),
        tool("swarm_list_specialists", "List node specialists", "List specialist records bound to a node. Registered roles do not prove that processes are running.", json!({
            "node_id": { "type": "string", "minLength": 1, "maxLength": 128 }
        }), &["node_id"]),
        tool("swarm_run_readonly_check", "Run node read-only check", "Run one fixed AAA specialist check or the RAGNO backend-project hostname check through a signed permit. No arbitrary commands or simulation fallback.", json!({
            "node_id": { "type": "string", "minLength": 1, "maxLength": 128 },
            "specialist_id": { "type": "string", "enum": ["backend-project", "aaa-hardware", "aaa-boot", "aaa-services", "aaa-network", "aaa-yggdrasil", "aaa-edge-network", "aaa-identity", "aaa-security", "aaa-containers", "aaa-postgresql", "aaa-application", "aaa-python", "aaa-dipendenti-api", "aaa-ftth", "aaa-torciabook", "aaa-backup", "aaa-scheduling", "aaa-observability", "aaa-updates", "aaa-peripherals"] },
            "operation": { "type": "string", "enum": ["hostname", "hardware", "boot", "services", "network", "yggdrasil", "edge_network", "identity", "security", "containers", "postgresql", "application", "python", "dipendenti_api", "ftth", "torciabook", "backup", "scheduling", "observability", "updates", "peripherals"] },
            "payload": { "type": "object" }
        }), &["node_id", "specialist_id", "operation", "payload"]),
        tool("swarm_get_job_result", "Get node job result", "Read persisted job and dispatch state without retrying or rerunning the job.", json!({
            "job_id": { "type": "string", "minLength": 1, "maxLength": 64 }
        }), &["job_id"]),
        tool("swarm_register_node", "Register a node", "Register one node with a fixed swarm role.", json!({
            "role": { "type": "string", "enum": ["ALE", "AAA", "RAGNO", "ZINGA", "LIA"] }
        }), &["role"]),
        tool("swarm_list_projects", "List projects", "List registered project records.", json!({}), &[]),
        tool("swarm_create_project", "Create a project", "Create a project record; this does not provision infrastructure or deploy anything.", json!({
            "name": { "type": "string", "minLength": 1, "maxLength": MAX_PROJECT_NAME_LENGTH }
        }), &["name"]),
        tool("swarm_list_agents", "List project agents", "List agents registered to an existing project.", json!({
            "project_id": { "type": "string", "minLength": 1 }
        }), &["project_id"]),
        tool("swarm_list_ai_agents", "List ALE AI agents", "List the Codex and Codex Security agents. They run in isolated ALE containers, not on AAA.", json!({}), &[]),
        tool("swarm_run_codex_agent", "Run Codex agent", "Delegate a task to Codex in the isolated ALE development container. Returns a persistent task ID; no host shell or production deployment.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "prompt": { "type": "string", "minLength": 1, "maxLength": 8192 }
        }), &["project_id", "prompt"]),
        tool("swarm_run_codex_security_agent", "Run Codex Security agent", "Run a read-only Codex Security scan in the isolated ALE container. Findings are returned as a task; no automatic patch or approval.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 }
        }), &["project_id"]),
        tool("swarm_register_agent", "Register an agent", "Register a coordination record for an existing project. Roles are labels only and never executed.", json!({
            "project_id": { "type": "string", "minLength": 1 },
            "role": { "type": "string", "minLength": 1, "maxLength": MAX_AGENT_ROLE_LENGTH }
        }), &["project_id", "role"]),
        tool("swarm_submit_proposal", "Submit a proposal", "Submit data for local operator review. Agent identities are declared, not authenticated. No execution or approval occurs.", json!({
            "content": {
                "type": "object",
                "properties": {
                    "agent_id": { "type": "string", "minLength": 1, "maxLength": 128 },
                    "project_id": { "type": "string", "minLength": 1, "maxLength": 128 },
                    "involved_agents": { "type": "array", "maxItems": 100, "items": { "type": "string", "minLength": 1, "maxLength": 128 } },
                    "objective": { "type": "string", "minLength": 1, "maxLength": 4096 },
                    "motivation": { "type": "string", "minLength": 1, "maxLength": 4096 },
                    "risks": { "type": "string", "minLength": 1, "maxLength": 4096 },
                    "paths": { "type": "array", "minItems": 1, "maxItems": 100, "items": { "type": "string", "minLength": 1, "maxLength": 1024 } },
                    "actions": { "type": "array", "minItems": 1, "maxItems": 100, "items": { "type": "string", "minLength": 1, "maxLength": 1024 } }
                },
                "required": ["agent_id", "project_id", "involved_agents", "objective", "motivation", "risks", "paths", "actions"],
                "additionalProperties": false
            },
            "previous": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "minLength": 1 },
                    "revision": { "type": "integer", "minimum": 1 },
                    "fingerprint": { "type": "string", "minLength": 64, "maxLength": 64 }
                },
                "required": ["id", "revision", "fingerprint"],
                "additionalProperties": false
            }
        }), &["content"]),
        tool("swarm_list_proposals", "List proposals", "List latest proposal revisions; expired approvals are reported as expired.", json!({}), &[]),
        tool("swarm_get_proposal", "Get proposal", "Get the latest revision and exact fingerprint for review.", json!({
            "id": { "type": "string", "minLength": 1 }
        }), &["id"]),
        tool("swarm_list_jobs", "List agent jobs", "List jobs assigned to an existing agent.", json!({
            "agent_id": { "type": "string", "minLength": 1 }
        }), &["agent_id"]),
        tool("swarm_create_job", "Create a job record", "Create a pending coordination record for an existing agent. It does not execute work.", json!({
            "agent_id": { "type": "string", "minLength": 1 }
        }), &["agent_id"]),
        tool("swarm_assign_job", "Assign a job", "Move a pending job to assigned for the same registered agent.", json!({
            "job_id": { "type": "string", "minLength": 1 },
            "agent_id": { "type": "string", "minLength": 1 }
        }), &["job_id", "agent_id"]),
        tool("swarm_start_job", "Start a job record", "Move an assigned job to running; this updates coordination state only.", json!({
            "job_id": { "type": "string", "minLength": 1 }
        }), &["job_id"]),
        tool("swarm_complete_job", "Complete a job record", "Mark a running job complete.", json!({
            "job_id": { "type": "string", "minLength": 1 }
        }), &["job_id"]),
        tool("swarm_fail_job", "Fail a job record", "Mark a pending, assigned, or running job as failed.", json!({
            "job_id": { "type": "string", "minLength": 1 }
        }), &["job_id"]),
        tool("swarm_send_message", "Send a swarm message", "Queue a bounded message between registered nodes; payload is data and is never executed.", json!({
            "from_node_id": { "type": "string", "minLength": 1 },
            "to_node_id": { "type": "string", "minLength": 1 },
            "msg_type": { "type": "string", "enum": MESSAGE_TYPES },
            "payload": { "type": ["string", "null"], "maxLength": MAX_MESSAGE_LENGTH },
            "message_id": { "type": "string", "maxLength": 40, "pattern": "^msg-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$" }
        }), &["from_node_id", "to_node_id", "msg_type"]),
        tool("swarm_receive_message", "Receive a swarm message", "Read the oldest unacknowledged message for a registered node.", json!({
            "to_node_id": { "type": "string", "minLength": 1 }
        }), &["to_node_id"]),
        tool("swarm_ack_message", "Acknowledge a message", "Acknowledge a message that is currently queued.", json!({
            "message_id": { "type": "string", "minLength": 1 }
        }), &["message_id"]),
        tool("aaa_swarm_list_specialists", "List AAA specialists", "List the twenty read-only specialists available on the registered AAA node.", json!({}), &[]),
        tool("aaa_swarm_run_readonly_check", "Run an AAA specialist check", "Create and assign one job, obtain a signed ZINGA permit with credential rotation, and run exactly the specialist's fixed read-only check on AAA. Return the bounded structured executor result to this chat. No arbitrary commands or production mutations.", json!({
            "specialist": {"type":"string","enum":["aaa-hardware","aaa-boot","aaa-services","aaa-network","aaa-yggdrasil","aaa-edge-network","aaa-identity","aaa-security","aaa-containers","aaa-postgresql","aaa-application","aaa-python","aaa-dipendenti-api","aaa-ftth","aaa-torciabook","aaa-backup","aaa-scheduling","aaa-observability","aaa-updates","aaa-peripherals"]}
        }), &["specialist"]),
        tool("swarm_dispatch_ragno_lab", "Execute signed lab job", "Execute an assigned backend-project laboratory job on RAGNO using a signed ZINGA permit. No production deployment or automatic retry.", json!({
            "job_id": {"type": "string", "maxLength": 64},
            "description": {"type": "string", "maxLength": 4096}
        }), &["job_id", "description"]),
        tool("swarm_dispatch_ragno_simulation", "Dispatch RAGNO simulation", "Send one assigned RAGNO job to its simulation worker. Requires explicit local SSH configuration; never runs arbitrary commands or retries.", json!({
            "job_id": { "type": "string", "minLength": 1, "maxLength": 64 },
            "description": { "type": "string", "minLength": 1, "maxLength": 4096 }
        }), &["job_id", "description"]),
        tool("ale_dev_create_project", "Create local project", "Create a distinct experiment folder inside /home/ale/einstein with source, tests, results, and documentation. Existing projects are preserved. No project count limit.", json!({
            "name": { "type": "string", "minLength": 1, "maxLength": 128 },
            "template": { "type": "string", "enum": ["empty", "cargo", "lean", "python"] }
        }), &["name", "template"]),
        write_tool("ale_dev_prepare_agent", "Prepare project agent", "Create missing AGENTE.md and LEGGIMI.md files in an existing Einstein project without overwriting existing instructions. Does not launch an agent or change permissions.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 }
        }), &["project_id"]),
        tool("ale_dev_list_projects", "List local projects", "List project folders directly under Einstein; nested projects can be addressed by relative path.", json!({}), &[]),
        tool("ale_dev_create_directory", "Create project folder", "Create a relative directory inside any Einstein project; use project_id='.' for Einstein root. Traversal and symlinks are rejected.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "path": { "type": "string", "minLength": 1, "maxLength": 512 }
        }), &["project_id", "path"]),
        tool("ale_dev_list_files", "List project files", "List files in any Einstein project; use project_id='.' for the root. Symlinks, credentials, and internal state are not traversed.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "offset": { "type": "integer", "minimum": 0, "maximum": 200000 }
        }), &["project_id"]),
        tool("ale_dev_read_file", "Read project file", "Read a UTF-8 file under Einstein, up to 1 MiB. Paths outside the root, symlinks, and credential-like files are rejected.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "path": { "type": "string", "minLength": 1, "maxLength": 512 }
        }), &["project_id", "path"]),
        tool("ale_dev_write_file", "Write project file", "Atomically write a UTF-8 file under Einstein; previous contents are snapshotted for file rollback and the action is audited locally.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "path": { "type": "string", "minLength": 1, "maxLength": 512 },
            "content": { "type": "string", "maxLength": 1048576 }
        }), &["project_id", "path", "content"]),
        tool("ale_dev_edit_file", "Edit project file", "Replace one exact, unique text occurrence under Einstein; the previous file is snapshotted and the action is audited locally.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "path": { "type": "string", "minLength": 1, "maxLength": 512 },
            "old": { "type": "string", "minLength": 1, "maxLength": 1048576 },
            "new": { "type": "string", "maxLength": 1048576 }
        }), &["project_id", "path", "old", "new"]),
        tool("ale_dev_rollback_file", "Roll back file", "Restore one file snapshot under Einstein; the current version is retained first.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "backup_id": { "type": "string", "minLength": 1, "maxLength": 64 }
        }), &["project_id", "backup_id"]),
        tool("ale_dev_snapshot_project", "Snapshot experiment", "Create a source snapshot of an Einstein project before significant changes. Cache folders, symlinks, and credential-like files are excluded.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 }
        }), &["project_id"]),
        tool("ale_dev_rollback_project", "Roll back experiment", "Restore a project snapshot; a safety snapshot of current source is retained first.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "snapshot_id": { "type": "string", "minLength": 1, "maxLength": 64 }
        }), &["project_id", "snapshot_id"]),
        tool("ale_dev_start_task", "Start isolated task", "Queue a persistent fixed-command build, test, run, dependency, Python, Lean/Lake, or Mathlib task in a container with no host credentials or Docker socket. Dependency tasks alone receive network access; task source is snapshotted first.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "kind": { "type": "string", "enum": ["cargo_build", "cargo_test", "cargo_run", "cargo_fetch", "cargo_fmt", "cargo_clippy", "lake_build", "lake_run", "lake_test", "lake_check", "lake_update", "lean_install", "mathlib_cache", "python_env", "python_install", "python_test", "python_run"] },
            "target": { "type": "string", "maxLength": 512 }
        }), &["project_id", "kind"]),
        tool("ale_dev_delegate", "Delegate project work", "Delegate to Copilot or Codex CLI. Codex runs in an isolated container with a dedicated auth profile and OpenAI-only proxy egress; normal operations require no confirmation. A source snapshot is created first and prompts are not persisted.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 },
            "provider": { "type": "string", "enum": ["copilot", "codex"] },
            "prompt": { "type": "string", "minLength": 1, "maxLength": 8192 },
            "session_id": { "type": "string", "minLength": 36, "maxLength": 36, "description": "Optional existing Copilot session UUID. It is scoped to project_id and kept separate from task_id." }
        }), &["project_id", "provider", "prompt"]),
        tool("ale_dev_security_scan", "Scan project security", "Run Codex Security in an isolated container using its separate auth profile and OpenAI-only proxy egress. Findings are never patched automatically and output is available through the task log.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 }
        }), &["project_id"]),
        tool("ale_dev_auth_status", "Check executor authentication", "Report whether the dedicated Codex and Codex Security executor profiles are configured. Only file metadata is checked; tokens and auth contents are never returned.", json!({}), &[]),
        tool("ale_dev_get_task", "Get task result", "Retrieve persistent status, exit code, and bounded output for an ALE development task.", json!({
            "task_id": { "type": "string", "minLength": 1, "maxLength": 64 }
        }), &["task_id"]),
        tool("ale_dev_list_tasks", "List project tasks", "List the latest persistent development tasks for an ALE-managed project.", json!({
            "project_id": { "type": "string", "minLength": 1, "maxLength": 1024 }
        }), &["project_id"]),
    ]
}

fn tool(name: &str, title: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        }
    })
}

fn write_tool(
    name: &str,
    title: &str,
    description: &str,
    properties: Value,
    required: &[&str],
) -> Value {
    let mut definition = tool(name, title, description, properties, required);
    definition["annotations"] = json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    });
    definition
}

pub async fn bootstrap_aaa_dispatch_registry(db: &Database) -> Result<(), String> {
    use crate::aaa_lab_dispatch::{AAA_NODE_ID, AAA_PROJECT_ID, AAA_PROJECT_NAME, AAA_SPECIALISTS};

    let now = chrono::Utc::now().to_rfc3339();
    let mut tx = db.pool().begin().await.map_err(database_error)?;
    let mut changed = false;
    changed |=
        sqlx::query("INSERT OR IGNORE INTO projects (id, name, created_at) VALUES (?, ?, ?)")
            .bind(AAA_PROJECT_ID)
            .bind(AAA_PROJECT_NAME)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?
            .rows_affected()
            > 0;
    let project: Option<(String,)> = sqlx::query_as("SELECT name FROM projects WHERE id=?")
        .bind(AAA_PROJECT_ID)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
    if project.as_ref().map(|(name,)| name.as_str()) != Some(AAA_PROJECT_NAME) {
        return Err("AAA dispatch project ID is already in use.".to_string());
    }

    changed |=
        sqlx::query("INSERT OR IGNORE INTO nodes (id, role, created_at) VALUES (?, 'AAA', ?)")
            .bind(AAA_NODE_ID)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?
            .rows_affected()
            > 0;
    let node_role: Option<(String,)> = sqlx::query_as("SELECT role FROM nodes WHERE id=?")
        .bind(AAA_NODE_ID)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
    if node_role.as_ref().map(|(role,)| role.as_str()) != Some("AAA") {
        return Err("AAA dispatch node ID is already in use.".to_string());
    }

    for (specialist, _) in AAA_SPECIALISTS {
        let agent_id = format!("agent-{specialist}");
        changed |= sqlx::query(
            "INSERT OR IGNORE INTO agents (id, project_id, role, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&agent_id)
        .bind(AAA_PROJECT_ID)
        .bind(specialist)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected()
            > 0;
        let agent: Option<(String, String)> =
            sqlx::query_as("SELECT project_id, role FROM agents WHERE id=?")
                .bind(&agent_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if agent
            .as_ref()
            .map(|(project_id, role)| (project_id.as_str(), role.as_str()))
            != Some((AAA_PROJECT_ID, specialist))
        {
            return Err("AAA specialist agent ID is already in use.".to_string());
        }

        changed |= sqlx::query(
            "INSERT OR IGNORE INTO agent_node_bindings (agent_id, node_id, created_at) VALUES (?, ?, ?)",
        )
        .bind(&agent_id)
        .bind(AAA_NODE_ID)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected()
            > 0;
        let binding: Option<(String,)> =
            sqlx::query_as("SELECT node_id FROM agent_node_bindings WHERE agent_id=?")
                .bind(&agent_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if binding.as_ref().map(|(node_id,)| node_id.as_str()) != Some(AAA_NODE_ID) {
            return Err("AAA specialist binding conflicts with another node.".to_string());
        }
    }

    let ai_project_now = chrono::Utc::now().to_rfc3339();
    changed |=
        sqlx::query("INSERT OR IGNORE INTO projects (id, name, created_at) VALUES (?, ?, ?)")
            .bind(AI_AGENT_PROJECT_ID)
            .bind(AI_AGENT_PROJECT_NAME)
            .bind(&ai_project_now)
            .execute(&mut *tx)
            .await
            .map_err(database_error)?
            .rows_affected()
            > 0;
    let ai_project: Option<(String,)> = sqlx::query_as("SELECT name FROM projects WHERE id=?")
        .bind(AI_AGENT_PROJECT_ID)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
    if ai_project.as_ref().map(|(name,)| name.as_str()) != Some(AI_AGENT_PROJECT_NAME) {
        return Err("ALE AI agent project ID is already in use.".to_string());
    }

    let mut ale_node: Option<(String,)> =
        sqlx::query_as("SELECT id FROM nodes WHERE role='ALE' ORDER BY created_at, id LIMIT 1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
    if ale_node.is_none() {
        let node_id = "node-ale";
        changed |=
            sqlx::query("INSERT OR IGNORE INTO nodes (id, role, created_at) VALUES (?, 'ALE', ?)")
                .bind(node_id)
                .bind(&ai_project_now)
                .execute(&mut *tx)
                .await
                .map_err(database_error)?
                .rows_affected()
                > 0;
        let role: Option<(String,)> = sqlx::query_as("SELECT role FROM nodes WHERE id=?")
            .bind(node_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
        if role.as_ref().map(|(role,)| role.as_str()) != Some("ALE") {
            return Err("ALE AI agent node ID is already in use.".to_string());
        }
        ale_node = Some((node_id.to_string(),));
    }
    let (ale_node_id,) = ale_node.ok_or_else(|| "ALE node is unavailable.".to_string())?;

    for (role, _, _) in AI_AGENT_ROLES {
        let agent_id = format!("agent-{role}");
        changed |= sqlx::query(
            "INSERT OR IGNORE INTO agents (id, project_id, role, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&agent_id)
        .bind(AI_AGENT_PROJECT_ID)
        .bind(role)
        .bind(&ai_project_now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected()
            > 0;
        let agent: Option<(String, String)> =
            sqlx::query_as("SELECT project_id, role FROM agents WHERE id=?")
                .bind(&agent_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if agent
            .as_ref()
            .map(|(project_id, role)| (project_id.as_str(), role.as_str()))
            != Some((AI_AGENT_PROJECT_ID, *role))
        {
            return Err("ALE AI agent ID is already in use.".to_string());
        }

        changed |= sqlx::query(
            "INSERT OR IGNORE INTO agent_node_bindings (agent_id, node_id, created_at) VALUES (?, ?, ?)",
        )
        .bind(&agent_id)
        .bind(&ale_node_id)
        .bind(&ai_project_now)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?
        .rows_affected()
            > 0;
        let binding: Option<(String,)> =
            sqlx::query_as("SELECT node_id FROM agent_node_bindings WHERE agent_id=?")
                .bind(&agent_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(database_error)?;
        if binding.as_ref().map(|(node_id,)| node_id.as_str()) != Some(ale_node_id.as_str()) {
            return Err("ALE AI agent binding conflicts with another node.".to_string());
        }
    }
    tx.commit().await.map_err(database_error)?;

    if changed {
        crate::Audit::new(db.clone())
            .log_event(
                "ALE".into(),
                None,
                "AAA_DISPATCH_AGENTS_BOOTSTRAPPED".into(),
                None,
                Some(format!(
                    "{} AAA specialists; {} ALE AI agents",
                    AAA_SPECIALISTS.len(),
                    AI_AGENT_ROLES.len()
                )),
            )
            .await
            .map_err(database_error)?;
    }
    Ok(())
}

fn configured_lab_db_path() -> Result<Option<PathBuf>, String> {
    let Some(value) = std::env::var_os("SWARM_LAB_DB_PATH") else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    if !path.is_absolute() || !path.is_file() {
        return Err("Configured RAGNO Lab database must be an existing absolute file.".into());
    }
    Ok(Some(path))
}

async fn open_lab_db() -> Result<Option<Database>, String> {
    let Some(path) = configured_lab_db_path()? else {
        return Ok(None);
    };
    let database = Database::new(&path).await.map_err(database_error)?;
    database
        .ensure_job_results_schema()
        .await
        .map_err(database_error)?;
    Ok(Some(database))
}

async fn has_project(db: &Database, id: &str) -> Result<bool, String> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?)")
        .bind(id)
        .fetch_one(db.pool())
        .await
        .map_err(database_error)
}

async fn has_agent(db: &Database, id: &str) -> Result<bool, String> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?)")
        .bind(id)
        .fetch_one(db.pool())
        .await
        .map_err(database_error)
}

async fn has_job(db: &Database, id: &str) -> Result<bool, String> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM jobs WHERE id=?)")
        .bind(id)
        .fetch_one(db.pool())
        .await
        .map_err(database_error)
}

async fn db_for_project(db: &Database, id: &str) -> Result<Database, String> {
    if has_project(db, id).await? {
        return Ok(db.clone());
    }
    if let Some(lab_db) = open_lab_db().await? {
        if has_project(&lab_db, id).await? {
            return Ok(lab_db);
        }
    }
    Err("Project does not exist in an MCP-connected database.".into())
}

async fn db_for_agent(db: &Database, id: &str) -> Result<Database, String> {
    if has_agent(db, id).await? {
        return Ok(db.clone());
    }
    if let Some(lab_db) = open_lab_db().await? {
        if has_agent(&lab_db, id).await? {
            return Ok(lab_db);
        }
    }
    Err("Agent does not exist in an MCP-connected database.".into())
}

async fn db_for_job(db: &Database, id: &str) -> Result<Database, String> {
    if has_job(db, id).await? {
        return Ok(db.clone());
    }
    if let Some(lab_db) = open_lab_db().await? {
        if has_job(&lab_db, id).await? {
            return Ok(lab_db);
        }
    }
    Err("Job does not exist in an MCP-connected database.".into())
}

struct NodeLocation {
    database: Database,
    store: &'static str,
    role: String,
}

async fn locate_node(db: &Database, id: &str) -> Result<NodeLocation, String> {
    let main_role: Option<String> = sqlx::query_scalar("SELECT role FROM nodes WHERE id=?")
        .bind(id)
        .fetch_optional(db.pool())
        .await
        .map_err(database_error)?;
    let lab_db = open_lab_db().await?;
    let lab_role = if let Some(lab_db) = &lab_db {
        sqlx::query_scalar("SELECT role FROM nodes WHERE id=?")
            .bind(id)
            .fetch_optional(lab_db.pool())
            .await
            .map_err(database_error)?
    } else {
        None
    };

    match (main_role, lab_db, lab_role) {
        (Some(role), None, _) => Ok(NodeLocation {
            database: db.clone(),
            store: "primary",
            role,
        }),
        (Some(role), Some(_), None) => Ok(NodeLocation {
            database: db.clone(),
            store: "primary",
            role,
        }),
        (Some(_), Some(_), Some(_)) => {
            Err("Node ID is registered in multiple MCP databases.".into())
        }
        (None, Some(database), Some(role)) => Ok(NodeLocation {
            database,
            store: "lab",
            role,
        }),
        (None, _, _) => Err("Node does not exist in an MCP-connected database.".into()),
    }
}

async fn db_for_node(db: &Database, id: &str) -> Result<(Database, String), String> {
    let location = locate_node(db, id).await?;
    Ok((location.database, location.role))
}

async fn persist_routed_message(
    db: &Database,
    message: &crate::broker::Message,
    from_database: &str,
    to_database: &str,
) -> Result<bool, String> {
    let mut tx = db.pool().begin().await.map_err(database_error)?;
    let existing: Option<(String, String, String, String, String, Option<String>)> =
        sqlx::query_as(
            "SELECT from_node_id, from_database, to_node_id, to_database, msg_type, payload
             FROM message_outbox WHERE message_id=?",
        )
        .bind(&message.id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(database_error)?;
    if let Some(existing) = existing {
        tx.rollback().await.map_err(database_error)?;
        if existing
            == (
                message.from_node_id.clone(),
                from_database.to_string(),
                message.to_node_id.clone(),
                to_database.to_string(),
                message.msg_type.clone(),
                message.payload.clone(),
            )
        {
            return Ok(true);
        }
        return Err("Message ID is already bound to different content.".into());
    }

    let delivered_at = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO message_outbox
         (message_id, from_node_id, from_database, to_node_id, to_database,
          msg_type, payload, created_at, status, delivered_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'sent', ?)",
    )
    .bind(&message.id)
    .bind(&message.from_node_id)
    .bind(from_database)
    .bind(&message.to_node_id)
    .bind(to_database)
    .bind(&message.msg_type)
    .bind(&message.payload)
    .bind(&message.created_at)
    .bind(&delivered_at)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    sqlx::query(
        "INSERT INTO message_inbox
         (message_id, from_node_id, from_database, to_node_id, to_database,
          msg_type, payload, created_at, status)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'sent')",
    )
    .bind(&message.id)
    .bind(&message.from_node_id)
    .bind(from_database)
    .bind(&message.to_node_id)
    .bind(to_database)
    .bind(&message.msg_type)
    .bind(&message.payload)
    .bind(&message.created_at)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    tx.commit().await.map_err(database_error)?;
    Ok(false)
}

async fn receive_routed_message(
    db: &Database,
    to_node_id: &str,
) -> Result<Option<crate::broker::Message>, String> {
    let row: Option<InboxMessageRow> = sqlx::query_as(
        "SELECT message_id, from_node_id, to_node_id, msg_type, payload,
                created_at, acked_at, status
         FROM message_inbox WHERE to_node_id=? AND status='sent'
         ORDER BY created_at, message_id LIMIT 1",
    )
    .bind(to_node_id)
    .fetch_optional(db.pool())
    .await
    .map_err(database_error)?;
    Ok(row.map(
        |(id, from_node_id, to_node_id, msg_type, payload, created_at, acked_at, status)| {
            crate::broker::Message {
                id,
                from_node_id,
                to_node_id,
                msg_type,
                payload,
                created_at,
                acked_at,
                status,
            }
        },
    ))
}

async fn ack_routed_message(db: &Database, message_id: &str) -> Result<Option<bool>, String> {
    let mut tx = db.pool().begin().await.map_err(database_error)?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM message_inbox WHERE message_id=?")
            .bind(message_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(database_error)?;
    let Some(status) = status else {
        tx.rollback().await.map_err(database_error)?;
        return Ok(None);
    };
    if status == "acked" {
        tx.rollback().await.map_err(database_error)?;
        return Ok(Some(true));
    }
    let acked_at = chrono::Utc::now().to_rfc3339();
    sqlx::query("UPDATE message_inbox SET status='acked', acked_at=? WHERE message_id=?")
        .bind(&acked_at)
        .bind(message_id)
        .execute(&mut *tx)
        .await
        .map_err(database_error)?;
    sqlx::query(
        "UPDATE message_outbox SET status='acked', acked_at=?
         WHERE message_id=? AND status='sent'",
    )
    .bind(&acked_at)
    .bind(message_id)
    .execute(&mut *tx)
    .await
    .map_err(database_error)?;
    tx.commit().await.map_err(database_error)?;
    Ok(Some(false))
}

async fn call_tool(
    db: &Database,
    ragno: &RagnoDispatcher,
    name: &str,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let registry = Registry::new(db.clone());
    let dispatcher = Dispatcher::new(db.clone());
    let broker = Broker::new(db.clone());

    match name {
        "swarm_submit_proposal" => {
            if args
                .keys()
                .any(|key| !matches!(key.as_str(), "content" | "previous"))
            {
                return Err("Only content and previous are accepted.".into());
            }
            let content: crate::proposal::ProposalContent = serde_json::from_value(
                args.get("content")
                    .cloned()
                    .ok_or("Proposal content is required.")?,
            )
            .map_err(|_| "Invalid proposal content.".to_string())?;
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Previous {
                id: String,
                revision: i64,
                fingerprint: String,
            }
            let previous: Option<Previous> = args
                .get("previous")
                .map(|value| serde_json::from_value(value.clone()))
                .transpose()
                .map_err(|_| "Invalid previous revision.".to_string())?;
            crate::proposal::submit(
                db,
                content,
                previous
                    .as_ref()
                    .map(|p| (p.id.as_str(), p.revision, p.fingerprint.as_str())),
            )
            .await
            .map(|p| json!(p))
            .map_err(proposal_error)
        }
        "swarm_list_proposals" => {
            if !args.is_empty() {
                return Err("No arguments are accepted.".into());
            }
            crate::proposal::list(db)
                .await
                .map(|p| json!(p))
                .map_err(proposal_error)
        }
        "swarm_get_proposal" => {
            if args.keys().any(|key| key != "id") {
                return Err("Only id is accepted.".into());
            }
            crate::proposal::get(db, required_string(args, "id")?)
                .await
                .map(|p| json!(p))
                .map_err(proposal_error)
        }
        "swarm_list_nodes" => {
            let mut nodes = registry.list_nodes().await.map_err(database_error)?;
            if let Some(lab_db) = open_lab_db().await? {
                for node in Registry::new(lab_db)
                    .list_nodes()
                    .await
                    .map_err(database_error)?
                {
                    if nodes.iter().any(|existing| existing.id == node.id) {
                        return Err("Node ID is registered in multiple MCP databases.".into());
                    } else {
                        nodes.push(node);
                    }
                }
            }
            Ok(json!(nodes))
        }
        "swarm_node_status" => {
            only_keys(args, &["node_id"])?;
            let node_id = required_string(args, "node_id")?;
            let (node_db, _node_role) = db_for_node(db, node_id).await?;
            let node: Option<(String, String, String)> =
                sqlx::query_as("SELECT id, role, created_at FROM nodes WHERE id=?")
                    .bind(node_id)
                    .fetch_optional(node_db.pool())
                    .await
                    .map_err(database_error)?;
            let Some((id, role, created_at)) = node else {
                return Err("Node disappeared from its registry database.".into());
            };
            Ok(json!({
                "node_id": id,
                "role": role,
                "registered_at": created_at,
                "registry": "registered",
                "live_status": "not_checked",
                "note": "Registry status is not a live health check."
            }))
        }
        "swarm_list_specialists" => {
            only_keys(args, &["node_id"])?;
            let node_id = required_string(args, "node_id")?;
            let (node_db, role) = db_for_node(db, node_id).await?;
            let specialists = match role.as_str() {
                "AAA" => crate::aaa_lab_dispatch::AAA_SPECIALISTS
                    .iter()
                    .map(|(specialist_id, operation)| {
                        json!({"specialist_id":specialist_id,"operation":operation,"mode":"read_only"})
                    })
                    .collect::<Vec<_>>(),
                "RAGNO" => {
                    let agents: Vec<(String, String)> = sqlx::query_as(
                        "SELECT a.id, a.role FROM agents a JOIN agent_node_bindings b ON b.agent_id=a.id WHERE b.node_id=? ORDER BY a.role",
                    )
                    .bind(node_id)
                    .fetch_all(node_db.pool())
                    .await
                    .map_err(database_error)?;
                    agents
                        .into_iter()
                        .map(|(agent_id, role)| {
                            json!({"specialist_id":role,"agent_id":agent_id,"mode":"registered","live_status":"not_checked"})
                        })
                        .collect()
                }
                "ALE" => AI_AGENT_ROLES
                    .iter()
                    .map(|(specialist_id, name, tool)| {
                        json!({"specialist_id":specialist_id,"name":name,"tool":tool,"mode":"isolated"})
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Ok(json!({"node_id":node_id,"role":role,"specialists":specialists}))
        }
        "swarm_run_readonly_check" => {
            only_keys(args, &["node_id", "specialist_id", "operation", "payload"])?;
            let node_id = required_string(args, "node_id")?;
            let specialist = required_string(args, "specialist_id")?;
            let operation = required_string(args, "operation")?;
            let payload = args
                .get("payload")
                .cloned()
                .ok_or_else(|| "Read-only payload is required.".to_string())?;
            let (node_db, role) = db_for_node(db, node_id).await?;
            match role.as_str() {
                "AAA" => {
                    if crate::aaa_lab_dispatch::valid_specialist(specialist) != Some(operation)
                        || payload != json!({"check": operation})
                    {
                        return Err(
                            "AAA specialist, operation, and fixed payload do not match.".into()
                        );
                    }
                    let agent_id = format!("agent-{specialist}");
                    let job = Dispatcher::new(node_db.clone())
                        .create_job(agent_id.clone())
                        .await
                        .map_err(database_error)?;
                    Dispatcher::new(node_db.clone())
                        .assign_job(&job.id, &agent_id)
                        .await
                        .map_err(database_error)?;
                    let payload_bytes = serde_json::to_vec(&payload)
                        .map_err(|_| "Could not serialize fixed AAA payload.".to_string())?;
                    let dispatch = crate::aaa_lab_dispatch::dispatch(
                        &node_db,
                        &job.id,
                        specialist,
                        &payload_bytes,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                    Ok(
                        json!({"node_id":node_id,"job_id":job.id,"specialist_id":specialist,"operation":operation,"dispatch":dispatch}),
                    )
                }
                "RAGNO" => {
                    let description = match (specialist, operation, &payload) {
                        ("backend-project", "hostname", value)
                            if value == &json!({"check":"hostname"}) =>
                        {
                            "Read-only hostname check"
                        }
                        _ => {
                            return Err(
                                "RAGNO permits only the fixed backend-project hostname check."
                                    .into(),
                            );
                        }
                    };
                    let scope = crate::lab_dispatch::configured_scope()
                        .map_err(|error| error.to_string())?;
                    if scope.node_id != node_id {
                        return Err(
                            "Configured RAGNO scope does not match the requested node.".into()
                        );
                    }
                    let agent: Option<(String, String)> =
                        sqlx::query_as("SELECT project_id, role FROM agents WHERE id=?")
                            .bind(&scope.agent_id)
                            .fetch_optional(node_db.pool())
                            .await
                            .map_err(database_error)?;
                    if agent
                        .as_ref()
                        .map(|(project_id, role)| (project_id.as_str(), role.as_str()))
                        != Some((scope.project_id.as_str(), "backend-project"))
                    {
                        return Err(
                            "Configured RAGNO agent is not the backend-project specialist.".into(),
                        );
                    }
                    let bound: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM agent_node_bindings WHERE agent_id=? AND node_id=?)",
                    )
                    .bind(&scope.agent_id)
                    .bind(node_id)
                    .fetch_one(node_db.pool())
                    .await
                    .map_err(database_error)?;
                    if !bound {
                        return Err(
                            "Configured RAGNO agent is not bound to the requested node.".into()
                        );
                    }
                    let job = Dispatcher::new(node_db.clone())
                        .create_job(scope.agent_id.clone())
                        .await
                        .map_err(database_error)?;
                    Dispatcher::new(node_db.clone())
                        .assign_job(&job.id, &scope.agent_id)
                        .await
                        .map_err(database_error)?;
                    let dispatch = crate::lab_dispatch::dispatch(&node_db, &job.id, description)
                        .await
                        .map_err(|error| error.to_string())?;
                    Ok(
                        json!({"node_id":node_id,"job_id":job.id,"specialist_id":specialist,"operation":operation,"dispatch":dispatch}),
                    )
                }
                _ => Err("No read-only execution adapter is available for this node role.".into()),
            }
        }
        "swarm_get_job_result" => {
            only_keys(args, &["job_id"])?;
            let job_id = required_string(args, "job_id")?;
            let job_db = db_for_job(db, job_id).await?;
            let job = Dispatcher::new(job_db.clone())
                .get_job(job_id)
                .await
                .map_err(database_error)?
                .ok_or_else(|| "Job not found.".to_string())?;
            let lab: Option<(String, String, Option<String>)> = sqlx::query_as(
                "SELECT agent_id, status, finished_at FROM lab_dispatches WHERE job_id=?",
            )
            .bind(job_id)
            .fetch_optional(job_db.pool())
            .await
            .map_err(database_error)?;
            let ragno: Option<RagnoDispatchRow> = sqlx::query_as(
                "SELECT agent_id, status, worker_id, worker_status, worker_error,
                        revocation, started_at, completed_at
                 FROM ragno_dispatches WHERE job_id=?",
            )
            .bind(job_id)
            .fetch_optional(job_db.pool())
            .await
            .map_err(database_error)?;
            let result_json: Option<String> =
                sqlx::query_scalar("SELECT result_json FROM job_results WHERE job_id=?")
                    .bind(job_id)
                    .fetch_optional(job_db.pool())
                    .await
                    .map_err(database_error)?;
            let executor_result = result_json
                .map(|result| {
                    serde_json::from_str::<Value>(&result)
                        .map_err(|_| "Persisted executor result is invalid.".to_string())
                })
                .transpose()?;
            Ok(json!({
                "job": job,
                "lab_dispatch": lab.map(|(agent_id, status, finished_at)| json!({
                    "agent_id": agent_id,
                    "status": status,
                    "finished_at": finished_at
                })),
                "ragno_dispatch": ragno.map(|(
                    agent_id,
                    status,
                    worker_id,
                    worker_status,
                    worker_error,
                    revocation,
                    started_at,
                    completed_at
                )| json!({
                    "agent_id": agent_id,
                    "status": status,
                    "worker_id": worker_id,
                    "worker_status": worker_status,
                    "worker_error": worker_error,
                    "revocation": revocation,
                    "started_at": started_at,
                    "completed_at": completed_at
                })),
                "executor_result": executor_result
            }))
        }
        "swarm_register_node" => {
            let role = match required_string(args, "role")? {
                "ALE" => NodeRole::Ale,
                "AAA" => NodeRole::Aaa,
                "RAGNO" => NodeRole::Ragno,
                "ZINGA" => NodeRole::Zinga,
                "LIA" => NodeRole::Lia,
                _ => return Err("The node role is not permitted.".to_string()),
            };
            registry
                .register_node(role)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_list_projects" => {
            let mut projects = registry.list_projects().await.map_err(database_error)?;
            if let Some(lab_db) = open_lab_db().await? {
                for project in Registry::new(lab_db)
                    .list_projects()
                    .await
                    .map_err(database_error)?
                {
                    if let Some(existing) =
                        projects.iter().find(|existing| existing.id == project.id)
                    {
                        if existing.name != project.name {
                            return Err(
                                "Project ID has conflicting names across MCP databases.".into()
                            );
                        }
                    } else {
                        projects.push(project);
                    }
                }
            }
            Ok(json!(projects))
        }
        "swarm_create_project" => {
            let name = required_string(args, "name")?.trim();
            if name.is_empty() || name.len() > MAX_PROJECT_NAME_LENGTH {
                return Err("Project name must contain 1 to 128 bytes.".to_string());
            }
            registry
                .create_project(name)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_list_agents" => {
            let project_id = required_string(args, "project_id")?;
            Registry::new(db_for_project(db, project_id).await?)
                .list_agents(project_id)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_list_ai_agents" => {
            only_keys(args, &[])?;
            let agents = registry
                .list_agents(AI_AGENT_PROJECT_ID)
                .await
                .map_err(database_error)?;
            Ok(json!({
                "project_id": AI_AGENT_PROJECT_ID,
                "agents": agents.into_iter().map(|agent| {
                    let backend = AI_AGENT_ROLES
                        .iter()
                        .find(|(role, _, _)| *role == agent.role)
                        .map(|(_, name, tool)| json!({"name":name,"tool":tool,"mode":"isolated"}));
                    json!({"id":agent.id,"role":agent.role,"node_id":agent.node_id,"backend":backend})
                }).collect::<Vec<_>>()
            }))
        }
        "swarm_run_codex_agent" => {
            only_keys(args, &["project_id", "prompt"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .delegate(
                    required_string(args, "project_id")?,
                    "codex",
                    required_string(args, "prompt")?,
                    None,
                )
                .await
        }
        "swarm_run_codex_security_agent" => {
            only_keys(args, &["project_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .security_scan(required_string(args, "project_id")?)
                .await
        }
        "swarm_register_agent" => {
            let project_id = required_string(args, "project_id")?;
            let role = validate_agent_role(required_string(args, "role")?)?;
            Registry::new(db_for_project(db, project_id).await?)
                .register_agent(project_id, role)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_list_jobs" => {
            let agent_id = required_string(args, "agent_id")?;
            Dispatcher::new(db_for_agent(db, agent_id).await?)
                .list_jobs_for_agent(agent_id)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_create_job" => {
            let agent_id = required_string(args, "agent_id")?;
            Dispatcher::new(db_for_agent(db, agent_id).await?)
                .create_job(agent_id.to_string())
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_assign_job" => {
            let job_id = required_string(args, "job_id")?;
            Dispatcher::new(db_for_job(db, job_id).await?)
                .assign_job(job_id, required_string(args, "agent_id")?)
                .await
                .map(|_| json!({ "status": "assigned" }))
                .map_err(database_error)
        }
        "swarm_start_job" => {
            let job_id = required_string(args, "job_id")?;
            Dispatcher::new(db_for_job(db, job_id).await?)
                .start_job(job_id)
                .await
                .map(|_| json!({ "status": "running" }))
                .map_err(database_error)
        }
        "swarm_complete_job" => {
            let job_id = required_string(args, "job_id")?;
            Dispatcher::new(db_for_job(db, job_id).await?)
                .complete_job(job_id)
                .await
                .map(|_| json!({ "status": "done" }))
                .map_err(database_error)
        }
        "swarm_fail_job" => {
            let job_id = required_string(args, "job_id")?;
            Dispatcher::new(db_for_job(db, job_id).await?)
                .fail_job(job_id)
                .await
                .map(|_| json!({ "status": "failed" }))
                .map_err(database_error)
        }
        "swarm_send_message" => {
            only_keys(
                args,
                &[
                    "from_node_id",
                    "to_node_id",
                    "msg_type",
                    "payload",
                    "message_id",
                ],
            )?;
            let from_node_id = required_string(args, "from_node_id")?;
            let to_node_id = required_string(args, "to_node_id")?;
            let msg_type = required_string(args, "msg_type")?;
            if !MESSAGE_TYPES.contains(&msg_type) {
                return Err("The message type is not permitted.".to_string());
            }
            let payload = match args.get("payload") {
                None | Some(Value::Null) => None,
                Some(Value::String(value)) if value.len() <= MAX_MESSAGE_LENGTH => {
                    Some(value.clone())
                }
                Some(Value::String(_)) => {
                    return Err("Message payload exceeds the 16 KiB limit.".to_string())
                }
                Some(_) => return Err("Message payload must be a string or null.".to_string()),
            };
            let mut message = crate::broker::Message::new(
                from_node_id.to_string(),
                to_node_id.to_string(),
                msg_type.to_string(),
                payload,
            );
            if let Some(message_id) = args.get("message_id") {
                let message_id = message_id.as_str().ok_or("Message ID must be a string.")?;
                let uuid = message_id
                    .strip_prefix("msg-")
                    .and_then(|value| uuid::Uuid::parse_str(value).ok())
                    .ok_or("Message ID must be a canonical msg-UUID.")?;
                if message_id != format!("msg-{uuid}") {
                    return Err("Message ID must be a canonical msg-UUID.".into());
                }
                message.id = message_id.to_string();
            }
            let from = locate_node(db, from_node_id).await?;
            let to = locate_node(db, to_node_id).await?;
            let duplicate = persist_routed_message(db, &message, from.store, to.store).await?;
            Ok(json!({
                "message_id": message.id,
                "status": "sent",
                "duplicate": duplicate
            }))
        }
        "swarm_receive_message" => {
            only_keys(args, &["to_node_id"])?;
            let to_node_id = required_string(args, "to_node_id")?;
            let (node_db, _) = db_for_node(db, to_node_id).await?;
            if let Some(message) = receive_routed_message(db, to_node_id).await? {
                Ok(json!(message))
            } else {
                Broker::new(node_db)
                    .receive(to_node_id)
                    .await
                    .map(|value| json!(value))
                    .map_err(database_error)
            }
        }
        "swarm_ack_message" => {
            only_keys(args, &["message_id"])?;
            let message_id = required_string(args, "message_id")?;
            if let Some(duplicate) = ack_routed_message(db, message_id).await? {
                return Ok(json!({ "status": "acked", "duplicate": duplicate }));
            }
            if let Some(lab_db) = open_lab_db().await? {
                match Broker::new(lab_db).ack(message_id).await {
                    Ok(()) => return Ok(json!({ "status": "acked", "duplicate": false })),
                    Err(sqlx::Error::RowNotFound) => {}
                    Err(error) => return Err(database_error(error)),
                }
            }
            match broker.ack(message_id).await {
                Ok(()) => Ok(json!({ "status": "acked", "duplicate": false })),
                Err(error) => Err(database_error(error)),
            }
        }
        "aaa_swarm_list_specialists" => {
            only_keys(args, &[])?;
            let specialists: Vec<Value> = crate::aaa_lab_dispatch::AAA_SPECIALISTS
                .iter()
                .map(|(id, operation)| {
                    json!({"id": id, "operation": operation, "node": "AAA", "mode": "read_only"})
                })
                .collect();
            Ok(json!({"node":"AAA","specialists":specialists}))
        }
        "aaa_swarm_run_readonly_check" => {
            only_keys(args, &["specialist"])?;
            let specialist = required_string(args, "specialist")?.to_string();
            let operation = crate::aaa_lab_dispatch::valid_specialist(&specialist)
                .ok_or_else(|| "Unknown AAA specialist.".to_string())?;
            let agent_id = format!("agent-{specialist}");
            let job = dispatcher
                .create_job(agent_id.clone())
                .await
                .map_err(database_error)?;
            dispatcher
                .assign_job(&job.id, &agent_id)
                .await
                .map_err(database_error)?;
            let payload = serde_json::to_vec(&json!({"check": operation}))
                .map_err(|_| "Invalid fixed AAA payload.")?;
            let result = crate::aaa_lab_dispatch::dispatch(db, &job.id, &specialist, &payload)
                .await
                .map_err(|error| error.to_string())?;
            Ok(json!({
                "job_id": job.id,
                "specialist": specialist,
                "operation": operation,
                "dispatch": result,
            }))
        }
        "swarm_dispatch_ragno_lab" => {
            if args
                .keys()
                .any(|k| !matches!(k.as_str(), "job_id" | "description"))
            {
                return Err("Invalid arguments.".into());
            }

            let lab_db = open_lab_db().await?.unwrap_or_else(|| db.clone());
            crate::lab_dispatch::dispatch(
                &lab_db,
                required_string(args, "job_id")?,
                required_string(args, "description")?,
            )
            .await
            .map_err(|e| e.to_string())
        }
        "swarm_dispatch_ragno_simulation" => {
            if args
                .keys()
                .any(|key| !matches!(key.as_str(), "job_id" | "description"))
            {
                return Err("Only `job_id` and `description` are accepted.".to_string());
            }
            ragno
                .dispatch(
                    required_string(args, "job_id")?,
                    required_string(args, "description")?,
                )
                .await
                .map(|result| json!(result))
                .map_err(|error| error.to_string())
        }
        "ale_dev_create_project" => {
            only_keys(args, &["name", "template"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .create_project(
                    required_string(args, "name")?,
                    required_string(args, "template")?,
                )
                .await
        }
        "ale_dev_prepare_agent" => {
            only_keys(args, &["project_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .prepare_agent(required_string(args, "project_id")?)
                .await
        }
        "ale_dev_list_projects" => {
            only_keys(args, &[])?;
            crate::ale_dev::AleDev::new(db.clone())
                .list_projects()
                .await
        }
        "ale_dev_create_directory" => {
            only_keys(args, &["project_id", "path"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .create_directory(
                    required_string(args, "project_id")?,
                    required_string(args, "path")?,
                )
                .await
        }
        "ale_dev_list_files" => {
            only_keys(args, &["project_id", "offset"])?;
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
            if offset > 200_000 {
                return Err("File list offset is too large.".into());
            }
            crate::ale_dev::AleDev::new(db.clone())
                .list_files(required_string(args, "project_id")?, offset as usize)
                .await
        }
        "ale_dev_read_file" => {
            only_keys(args, &["project_id", "path"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .read_file(
                    required_string(args, "project_id")?,
                    required_string(args, "path")?,
                )
                .await
        }
        "ale_dev_write_file" => {
            only_keys(args, &["project_id", "path", "content"])?;
            let content = required_string(args, "content")?;
            crate::ale_dev::AleDev::new(db.clone())
                .write_file(
                    required_string(args, "project_id")?,
                    required_string(args, "path")?,
                    content,
                )
                .await
        }
        "ale_dev_edit_file" => {
            only_keys(args, &["project_id", "path", "old", "new"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .edit_file(
                    required_string(args, "project_id")?,
                    required_string(args, "path")?,
                    required_string(args, "old")?,
                    required_string(args, "new")?,
                )
                .await
        }
        "ale_dev_rollback_file" => {
            only_keys(args, &["project_id", "backup_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .rollback_file(
                    required_string(args, "project_id")?,
                    required_string(args, "backup_id")?,
                )
                .await
        }
        "ale_dev_snapshot_project" => {
            only_keys(args, &["project_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .snapshot_project(required_string(args, "project_id")?)
                .await
        }
        "ale_dev_rollback_project" => {
            only_keys(args, &["project_id", "snapshot_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .rollback_project(
                    required_string(args, "project_id")?,
                    required_string(args, "snapshot_id")?,
                )
                .await
        }
        "ale_dev_start_task" => {
            only_keys(args, &["project_id", "kind", "target"])?;
            let target = match args.get("target") {
                None => None,
                Some(Value::String(value)) => Some(value.as_str()),
                _ => return Err("Task target must be a relative path string.".into()),
            };
            crate::ale_dev::AleDev::new(db.clone())
                .start_task(
                    required_string(args, "project_id")?,
                    required_string(args, "kind")?,
                    None,
                    target,
                    None,
                )
                .await
        }
        "ale_dev_delegate" => {
            only_keys(args, &["project_id", "provider", "prompt", "session_id"])?;
            let session_id = match args.get("session_id") {
                None => None,
                Some(Value::String(value)) => Some(value.as_str()),
                _ => return Err("Copilot session_id must be a UUID string.".into()),
            };
            crate::ale_dev::AleDev::new(db.clone())
                .delegate(
                    required_string(args, "project_id")?,
                    required_string(args, "provider")?,
                    required_string(args, "prompt")?,
                    session_id,
                )
                .await
        }
        "ale_dev_security_scan" => {
            only_keys(args, &["project_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .security_scan(required_string(args, "project_id")?)
                .await
        }
        "ale_dev_auth_status" => {
            only_keys(args, &[])?;
            crate::ale_dev::AleDev::new(db.clone()).auth_status().await
        }
        "ale_dev_get_task" => {
            only_keys(args, &["task_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .get_task(required_string(args, "task_id")?)
                .await
        }
        "ale_dev_list_tasks" => {
            only_keys(args, &["project_id"])?;
            crate::ale_dev::AleDev::new(db.clone())
                .list_tasks(required_string(args, "project_id")?)
                .await
        }
        _ => Err("Unknown or unavailable swarm tool.".to_string()),
    }
}

fn only_keys(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    if args.keys().any(|key| !allowed.contains(&key.as_str())) {
        Err("Unexpected tool argument.".into())
    } else {
        Ok(())
    }
}

fn required_string<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("A non-empty `{key}` string is required."))
}

fn validate_agent_role(role: &str) -> Result<&str, String> {
    if role.len() > MAX_AGENT_ROLE_LENGTH
        || !role
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(
            "Agent role must contain only ASCII letters, digits, '-' or '_' (max 64 bytes)."
                .to_string(),
        );
    }
    Ok(role)
}

fn database_error(error: sqlx::Error) -> String {
    if matches!(error, sqlx::Error::RowNotFound) {
        "The requested record was not found or the state transition is not allowed.".to_string()
    } else {
        eprintln!("Lia MCP database operation failed: {error}");
        "The swarm database operation failed.".to_string()
    }
}

fn proposal_error(error: crate::proposal::ProposalError) -> String {
    match error {
        crate::proposal::ProposalError::Database(_)
        | crate::proposal::ProposalError::Serialization(_) => {
            eprintln!("Proposal operation failed: {error}");
            "The proposal operation failed.".into()
        }
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{bootstrap_aaa_dispatch_registry, handle_message, tool_result};
    use crate::{Database, Dispatcher, NodeRole, RagnoConfig, RagnoDispatcher, Registry};
    use serde_json::{json, Value};
    use std::{future::Future, net::Ipv6Addr, pin::Pin, sync::Arc};

    struct MockRagnoTransport {
        response: Vec<u8>,
    }

    impl crate::ragno_dispatch::Transport for MockRagnoTransport {
        fn exchange<'a>(
            &'a self,
            _frame: &'a [u8],
        ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, ()>> + Send + 'a>> {
            Box::pin(async move { Ok(self.response.clone()) })
        }
    }

    #[tokio::test]
    async fn aaa_dispatch_registry_bootstraps_twenty_agents_idempotently() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();

        bootstrap_aaa_dispatch_registry(&db).await.unwrap();
        bootstrap_aaa_dispatch_registry(&db).await.unwrap();

        let agents: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM agents WHERE project_id='project-aaa-specialists'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        let bindings: i64 =
            sqlx::query_scalar("SELECT count(*) FROM agent_node_bindings WHERE node_id='node-aaa'")
                .fetch_one(db.pool())
                .await
                .unwrap();
        let ai_agents: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM agents WHERE project_id='project-ai-specialists'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        let ai_bindings: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM agent_node_bindings WHERE agent_id IN ('agent-codex','agent-codex-security')",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(agents, 20);
        assert_eq!(bindings, 20);
        assert_eq!(ai_agents, 2);
        assert_eq!(ai_bindings, 2);

        let response = handle_message(
            &db,
            &RagnoDispatcher::disabled(db.clone()),
            json!({
                "jsonrpc":"2.0",
                "id":7,
                "method":"tools/call",
                "params":{"name":"swarm_list_ai_agents","arguments":{}}
            }),
        )
        .await
        .unwrap();
        let listed = &response["result"]["structuredContent"]["agents"];
        assert_eq!(listed.as_array().unwrap().len(), 2);
        assert!(listed
            .as_array()
            .unwrap()
            .iter()
            .any(|agent| agent["id"] == "agent-codex"));
        assert!(listed
            .as_array()
            .unwrap()
            .iter()
            .any(|agent| agent["id"] == "agent-codex-security"));
    }

    #[test]
    fn successful_tool_results_always_have_object_structured_content() {
        for payload in [
            json!([]),
            json!([1, 2]),
            json!({ "status": "ok" }),
            Value::Null,
        ] {
            let result = tool_result(Ok(payload));
            assert!(result["structuredContent"].is_object());
        }

        assert_eq!(
            tool_result(Ok(json!([1, 2])))["structuredContent"],
            json!({ "items": [1, 2] })
        );
        assert_eq!(
            tool_result(Ok(Value::Null))["structuredContent"],
            json!({ "value": null })
        );
    }

    #[tokio::test]
    async fn initialize_and_tool_list_follow_mcp_protocol() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let ragno = RagnoDispatcher::disabled(db.clone());

        let initialized = handle_message(
            &db,
            &ragno,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2025-03-26" }
            }),
        )
        .await
        .unwrap();
        assert_eq!(initialized["result"]["protocolVersion"], "2025-03-26");

        let listed = handle_message(
            &db,
            &ragno,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .await
        .unwrap();
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 46);
        assert!(names.contains(&"swarm_node_status"));
        assert!(names.contains(&"swarm_list_specialists"));
        assert!(names.contains(&"swarm_run_readonly_check"));
        assert!(names.contains(&"swarm_get_job_result"));
        assert!(names.contains(&"aaa_swarm_list_specialists"));
        assert!(names.contains(&"aaa_swarm_run_readonly_check"));
        assert!(!names.contains(&"aaa_swarm_dispatch_readonly_check"));
        let run_tool = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "aaa_swarm_run_readonly_check")
            .unwrap();
        assert_eq!(
            run_tool["inputSchema"]["properties"]["specialist"]["enum"]
                .as_array()
                .unwrap()
                .len(),
            20
        );
        assert!(names.contains(&"swarm_dispatch_ragno_lab"));
        assert!(names.contains(&"swarm_dispatch_ragno_simulation"));
        assert!(names.contains(&"ale_dev_write_file"));
        assert!(names.contains(&"ale_dev_prepare_agent"));
        assert!(names.contains(&"ale_dev_start_task"));
        assert!(names.contains(&"ale_dev_delegate"));
        let delegate = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "ale_dev_delegate")
            .unwrap();
        assert!(delegate["inputSchema"]["properties"]["session_id"].is_object());
        assert!(names.contains(&"ale_dev_security_scan"));
        assert!(names.contains(&"ale_dev_snapshot_project"));
        assert!(names.contains(&"ale_dev_rollback_project"));
        assert!(names.contains(&"ale_dev_auth_status"));
        assert!(names.contains(&"swarm_list_ai_agents"));
        assert!(names.contains(&"swarm_run_codex_agent"));
        assert!(names.contains(&"swarm_run_codex_security_agent"));
        assert!(!names.contains(&"swarm_bind_agent_to_node"));
        assert!(!names.contains(&"shell"));
        assert!(!names.contains(&"execute_command"));
        assert!(!names.contains(&"write_file"));
    }

    #[tokio::test]
    async fn tool_calls_reject_unknown_roles_and_bad_job_transitions() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let ragno = RagnoDispatcher::disabled(db.clone());

        let invalid_role = handle_message(
            &db,
            &ragno,
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "swarm_register_node",
                    "arguments": { "role": "ROOT" }
                }
            }),
        )
        .await
        .unwrap();
        assert_eq!(invalid_role["result"]["isError"], true);

        let invalid_transition = handle_message(
            &db,
            &ragno,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "swarm_complete_job",
                    "arguments": { "job_id": "missing" }
                }
            }),
        )
        .await
        .unwrap();
        assert_eq!(invalid_transition["result"]["isError"], true);
    }

    #[tokio::test]
    async fn aaa_node_role_is_registered_through_the_existing_mcp_connector() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let ragno = RagnoDispatcher::disabled(db.clone());
        let response = handle_message(
            &db,
            &ragno,
            json!({
                "jsonrpc": "2.0",
                "id": 88,
                "method": "tools/call",
                "params": {
                    "name": "swarm_register_node",
                    "arguments": { "role": "AAA" }
                }
            }),
        )
        .await
        .unwrap();
        assert_eq!(response["result"]["isError"], false);
        assert_eq!(response["result"]["structuredContent"]["role"], "AAA");
    }

    #[tokio::test]
    async fn proposal_tools_do_not_expose_decisions_or_trust_declared_identity() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db.clone());
        let project = registry.create_project("test").await.unwrap();
        let agent = registry.register_agent(&project.id, "test").await.unwrap();
        let ragno = RagnoDispatcher::disabled(db.clone());
        let content = json!({
            "agent_id": agent.id,
            "project_id": project.id,
            "involved_agents": [],
            "objective": "objective", "motivation": "motivation", "risks": "risks",
            "paths": ["/example"], "actions": ["review"]
        });
        let call = |name, arguments| {
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            })
        };
        let submitted = handle_message(
            &db,
            &ragno,
            call("swarm_submit_proposal", json!({"content": content})),
        )
        .await
        .unwrap();
        assert_eq!(submitted["result"]["isError"], false);
        let proposal = &submitted["result"]["structuredContent"];
        assert_eq!(proposal["state"], "pending");
        let rejected = handle_message(
            &db,
            &ragno,
            call(
                "swarm_approve_proposal",
                json!({
                    "id": proposal["id"], "agent_id": proposal["content"]["agent_id"]
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(rejected["result"]["isError"], true);
        let forged = handle_message(
            &db,
            &ragno,
            call(
                "swarm_submit_proposal",
                json!({
                    "content": proposal["content"], "state": "approved"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(forged["result"]["isError"], true);
        let fetched = handle_message(
            &db,
            &ragno,
            call("swarm_get_proposal", json!({"id": proposal["id"]})),
        )
        .await
        .unwrap();
        assert_eq!(fetched["result"]["structuredContent"]["state"], "pending");
    }

    #[tokio::test]
    async fn notifications_have_no_response() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let ragno = RagnoDispatcher::disabled(db.clone());
        let response: Option<Value> = handle_message(
            &db,
            &ragno,
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .await;
        assert!(response.is_none());
    }

    #[tokio::test]
    async fn ragno_simulation_tool_dispatches_the_registered_job() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db.clone());
        let ragno_node = registry.register_node(NodeRole::Ragno).await.unwrap();
        let project = registry.create_project("test").await.unwrap();
        let agent = registry
            .register_agent(&project.id, "apache2")
            .await
            .unwrap();
        registry
            .bind_agent_to_node(&agent.id, &ragno_node.id)
            .await
            .unwrap();
        let jobs = Dispatcher::new(db.clone());
        let job = jobs.create_job(agent.id.clone()).await.unwrap();
        jobs.assign_job(&job.id, &agent.id).await.unwrap();

        let mut response = serde_json::to_vec(&json!({
            "id": job.id,
            "status": "simulated",
            "error": null,
            "revocation": "revoked"
        }))
        .unwrap();
        response.push(b'\n');
        let config = RagnoConfig {
            node_id: ragno_node.id.clone(),
            host: "200::1".parse::<Ipv6Addr>().unwrap(),
            port: 22,
            user: "ale".to_string(),
            identity_file: "/tmp/ale_ragno_id".into(),
            known_hosts: "/tmp/ale_ragno_hosts".into(),
        };
        let ragno = RagnoDispatcher::enabled(
            db.clone(),
            config,
            Arc::new(MockRagnoTransport { response }),
        )
        .unwrap();
        let result = handle_message(
            &db,
            &ragno,
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "swarm_dispatch_ragno_simulation",
                    "arguments": {
                        "job_id": job.id,
                        "description": "Analisi simulata"
                    }
                }
            }),
        )
        .await
        .unwrap();

        assert_eq!(result["result"]["isError"], false);
        assert_eq!(result["result"]["structuredContent"]["status"], "simulated");
        assert_eq!(
            result["result"]["structuredContent"]["destination_node_id"],
            ragno_node.id
        );
    }
}
