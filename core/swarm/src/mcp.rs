//! MCP stdio server for Lia. Operations are bounded; the only remote action is
//! an explicitly configured, fixed-protocol RAGNO simulation dispatch.

use crate::{Broker, Database, Dispatcher, NodeRole, RagnoDispatcher, Registry};
use serde_json::{json, Map, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const SERVER_NAME: &str = "ale-swarm-lia";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const MCP_VERSION: &str = "2025-06-18";
const MAX_PROJECT_NAME_LENGTH: usize = 128;
const MAX_AGENT_ROLE_LENGTH: usize = 64;
const MAX_MESSAGE_LENGTH: usize = 16 * 1024;
const MESSAGE_TYPES: &[&str] = &["TASK", "STATUS", "RESULT", "ERROR"];

pub async fn serve_stdio(db: Database) -> Result<(), Box<dyn std::error::Error>> {
    serve_stdio_with_ragno(db.clone(), RagnoDispatcher::disabled(db)).await
}

pub async fn serve_stdio_with_ragno(
    db: Database,
    ragno: RagnoDispatcher,
) -> Result<(), Box<dyn std::error::Error>> {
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
                        "instructions": "Lia may use only the listed, bounded swarm coordination tools. No shell or arbitrary command execution is available."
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
        tool("swarm_list_nodes", "List swarm nodes", "List registered ALE, RAGNO, ZINGA, and LIA nodes.", json!({}), &[]),
        tool("swarm_register_node", "Register a node", "Register one node with a fixed swarm role.", json!({
            "role": { "type": "string", "enum": ["ALE", "RAGNO", "ZINGA", "LIA"] }
        }), &["role"]),
        tool("swarm_list_projects", "List projects", "List registered project records.", json!({}), &[]),
        tool("swarm_create_project", "Create a project", "Create a project record; this does not provision infrastructure or deploy anything.", json!({
            "name": { "type": "string", "minLength": 1, "maxLength": MAX_PROJECT_NAME_LENGTH }
        }), &["name"]),
        tool("swarm_list_agents", "List project agents", "List agents registered to an existing project.", json!({
            "project_id": { "type": "string", "minLength": 1 }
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
            "payload": { "type": ["string", "null"], "maxLength": MAX_MESSAGE_LENGTH }
        }), &["from_node_id", "to_node_id", "msg_type"]),
        tool("swarm_receive_message", "Receive a swarm message", "Read the oldest unacknowledged message for a registered node.", json!({
            "to_node_id": { "type": "string", "minLength": 1 }
        }), &["to_node_id"]),
        tool("swarm_ack_message", "Acknowledge a message", "Acknowledge a message that is currently queued.", json!({
            "message_id": { "type": "string", "minLength": 1 }
        }), &["message_id"]),
        tool("swarm_dispatch_ragno_simulation", "Dispatch RAGNO simulation", "Send one assigned RAGNO job to its simulation worker. Requires explicit local SSH configuration; never runs arbitrary commands or retries.", json!({
            "job_id": { "type": "string", "minLength": 1, "maxLength": 64 },
            "description": { "type": "string", "minLength": 1, "maxLength": 4096 }
        }), &["job_id", "description"]),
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
        "swarm_list_nodes" => registry
            .list_nodes()
            .await
            .map(|value| json!(value))
            .map_err(database_error),
        "swarm_register_node" => {
            let role = match required_string(args, "role")? {
                "ALE" => NodeRole::Ale,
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
        "swarm_list_projects" => registry
            .list_projects()
            .await
            .map(|value| json!(value))
            .map_err(database_error),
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
            registry
                .list_agents(project_id)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_register_agent" => {
            let project_id = required_string(args, "project_id")?;
            let role = validate_agent_role(required_string(args, "role")?)?;
            registry
                .register_agent(project_id, role)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_list_jobs" => {
            let agent_id = required_string(args, "agent_id")?;
            dispatcher
                .list_jobs_for_agent(agent_id)
                .await
                .map(|value| json!(value))
                .map_err(database_error)
        }
        "swarm_create_job" => dispatcher
            .create_job(required_string(args, "agent_id")?.to_string())
            .await
            .map(|value| json!(value))
            .map_err(database_error),
        "swarm_assign_job" => dispatcher
            .assign_job(
                required_string(args, "job_id")?,
                required_string(args, "agent_id")?,
            )
            .await
            .map(|_| json!({ "status": "assigned" }))
            .map_err(database_error),
        "swarm_start_job" => dispatcher
            .start_job(required_string(args, "job_id")?)
            .await
            .map(|_| json!({ "status": "running" }))
            .map_err(database_error),
        "swarm_complete_job" => dispatcher
            .complete_job(required_string(args, "job_id")?)
            .await
            .map(|_| json!({ "status": "done" }))
            .map_err(database_error),
        "swarm_fail_job" => dispatcher
            .fail_job(required_string(args, "job_id")?)
            .await
            .map(|_| json!({ "status": "failed" }))
            .map_err(database_error),
        "swarm_send_message" => {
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
            let message = crate::broker::Message::new(
                from_node_id.to_string(),
                to_node_id.to_string(),
                msg_type.to_string(),
                payload,
            );
            let message_id = message.id.clone();
            let result = broker.send(message).await.map_err(database_error)?;
            Ok(json!({
                "message_id": message_id,
                "duplicate": result.ends_with(":duplicate")
            }))
        }
        "swarm_receive_message" => broker
            .receive(required_string(args, "to_node_id")?)
            .await
            .map(|value| json!(value))
            .map_err(database_error),
        "swarm_ack_message" => broker
            .ack(required_string(args, "message_id")?)
            .await
            .map(|_| json!({ "status": "acked" }))
            .map_err(database_error),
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
        _ => Err("Unknown or unavailable swarm tool.".to_string()),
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
    use super::{handle_message, tool_result};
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
        assert_eq!(names.len(), 19);
        assert!(names.contains(&"swarm_dispatch_ragno_simulation"));
        assert!(!names.contains(&"swarm_bind_agent_to_node"));
        assert!(!names.iter().any(|name| {
            ["shell", "execute", "command", "write_file", "delete"]
                .iter()
                .any(|forbidden| name.contains(forbidden))
        }));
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
