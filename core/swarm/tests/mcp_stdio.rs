use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use swarm::{Database, NodeRole, Registry};
use uuid::Uuid;

fn request(
    stdin: &mut ChildStdin,
    stdout: &mut BufReader<ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let message = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    });
    writeln!(stdin, "{message}").unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert!(!line.is_empty(), "server closed stdout before responding");
    serde_json::from_str(&line).unwrap()
}

fn call_tool(
    stdin: &mut ChildStdin,
    stdout: &mut BufReader<ChildStdout>,
    id: u64,
    name: &str,
    arguments: Value,
) -> Value {
    let response = request(
        stdin,
        stdout,
        id,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    );
    assert_eq!(response["result"]["isError"], false, "{response}");
    let structured_content = response["result"]["structuredContent"].clone();
    assert!(
        structured_content.is_object(),
        "{name} returned non-object structuredContent: {structured_content}"
    );
    structured_content
}

#[tokio::test]
async fn stdio_server_supports_mcp_and_swarm_job_lifecycle() {
    let database = std::env::temp_dir().join(format!("ale-swarm-{}.db", Uuid::new_v4()));
    let lab_database = std::env::temp_dir().join(format!("ragno-lab-{}.db", Uuid::new_v4()));
    let lab_db = Database::new(&lab_database).await.unwrap();
    lab_db.init_schema().await.unwrap();
    sqlx::query("DROP TABLE job_results")
        .execute(lab_db.pool())
        .await
        .unwrap();
    let lab_registry = Registry::new(lab_db.clone());
    let lab_node = lab_registry.register_node(NodeRole::Ragno).await.unwrap();
    let lab_project = lab_registry
        .create_project("RAGNO Lab integration")
        .await
        .unwrap();
    let lab_agent = lab_registry
        .register_agent(&lab_project.id, "backend-project")
        .await
        .unwrap();
    lab_registry
        .bind_agent_to_node(&lab_agent.id, &lab_node.id)
        .await
        .unwrap();
    drop(lab_registry);
    drop(lab_db);

    let mut child = Command::new(env!("CARGO_BIN_EXE_swarm"))
        .args(["mcp", "--db", database.to_str().unwrap()])
        .env_remove("SWARM_RAGNO_CONFIG")
        .env("SWARM_LAB_DB_PATH", &lab_database)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let initialized = request(
        &mut stdin,
        &mut stdout,
        1,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "integration-test", "version": "1" }
        }),
    );
    assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(initialized["result"]["serverInfo"]["name"], "ale-swarm-lia");

    writeln!(
        stdin,
        "{}",
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
    )
    .unwrap();
    stdin.flush().unwrap();

    let listed = request(&mut stdin, &mut stdout, 2, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 46);
    for name in [
        "swarm_node_status",
        "swarm_list_specialists",
        "swarm_run_readonly_check",
        "swarm_get_job_result",
    ] {
        assert_eq!(tools.iter().filter(|tool| tool["name"] == name).count(), 1);
    }
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "aaa_swarm_list_specialists"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "aaa_swarm_run_readonly_check"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "swarm_list_ai_agents"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "swarm_run_codex_agent"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "swarm_run_codex_security_agent"));
    assert!(tools
        .iter()
        .any(|t| t["name"] == "swarm_dispatch_ragno_lab"));
    assert!(tools.iter().any(|t| t["name"] == "ale_dev_write_file"));
    let prepare_agent = tools
        .iter()
        .find(|tool| tool["name"] == "ale_dev_prepare_agent")
        .unwrap();
    assert_eq!(prepare_agent["annotations"]["readOnlyHint"], false);
    assert_eq!(prepare_agent["annotations"]["idempotentHint"], true);
    assert!(tools.iter().any(|t| t["name"] == "ale_dev_delegate"));
    assert!(!tools
        .iter()
        .any(|tool| tool["name"] == "swarm_bind_agent_to_node"));

    let nodes = call_tool(&mut stdin, &mut stdout, 3, "swarm_list_nodes", json!({}));
    assert!(nodes["items"].is_array());
    assert!(nodes["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["id"] == lab_node.id));
    let source_node = call_tool(
        &mut stdin,
        &mut stdout,
        4,
        "swarm_register_node",
        json!({ "role": "LIA" }),
    );
    let target_node = call_tool(
        &mut stdin,
        &mut stdout,
        5,
        "swarm_register_node",
        json!({ "role": "RAGNO" }),
    );
    let projects = call_tool(&mut stdin, &mut stdout, 6, "swarm_list_projects", json!({}));
    assert!(projects["items"].is_array());
    assert!(projects["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|project| project["id"] == lab_project.id));
    let lab_agents = call_tool(
        &mut stdin,
        &mut stdout,
        21,
        "swarm_list_agents",
        json!({ "project_id": lab_project.id }),
    );
    assert!(lab_agents["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|agent| agent["id"] == lab_agent.id));
    let lab_specialists = call_tool(
        &mut stdin,
        &mut stdout,
        22,
        "swarm_list_specialists",
        json!({ "node_id": lab_node.id }),
    );
    assert!(lab_specialists["specialists"]
        .as_array()
        .unwrap()
        .iter()
        .any(|specialist| specialist["agent_id"] == lab_agent.id));
    let lab_job = call_tool(
        &mut stdin,
        &mut stdout,
        32,
        "swarm_create_job",
        json!({ "agent_id": lab_agent.id }),
    );
    call_tool(
        &mut stdin,
        &mut stdout,
        33,
        "swarm_assign_job",
        json!({ "job_id": lab_job["id"], "agent_id": lab_agent.id }),
    );
    let stored_result = json!({
        "status": "runner_completed",
        "executor_result": { "test_fixture": "persisted-json" }
    });
    let result_db = Database::new(&lab_database).await.unwrap();
    sqlx::query(
        "INSERT INTO job_results (job_id, executor, result_json, recorded_at)
         VALUES (?, 'ragno_lab', ?, 'now')",
    )
    .bind(lab_job["id"].as_str().unwrap())
    .bind(serde_json::to_string(&stored_result).unwrap())
    .execute(result_db.pool())
    .await
    .unwrap();
    drop(result_db);
    let fetched_job = call_tool(
        &mut stdin,
        &mut stdout,
        34,
        "swarm_get_job_result",
        json!({ "job_id": lab_job["id"] }),
    );
    assert_eq!(fetched_job["executor_result"], stored_result);
    let lab_check = request(
        &mut stdin,
        &mut stdout,
        23,
        "tools/call",
        json!({
            "name": "swarm_run_readonly_check",
            "arguments": {
                "node_id": lab_node.id,
                "specialist_id": "backend-project",
                "operation": "system",
                "payload": { "check": "system" }
            }
        }),
    );
    assert_eq!(lab_check["result"]["isError"], true);
    assert!(lab_check["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("fixed backend-project hostname check"));
    let project = call_tool(
        &mut stdin,
        &mut stdout,
        7,
        "swarm_create_project",
        json!({ "name": "MCP integration" }),
    );
    let agents = call_tool(
        &mut stdin,
        &mut stdout,
        8,
        "swarm_list_agents",
        json!({ "project_id": project["id"] }),
    );
    assert!(agents["items"].is_array());
    let agent = call_tool(
        &mut stdin,
        &mut stdout,
        9,
        "swarm_register_agent",
        json!({ "project_id": project["id"], "role": "backend" }),
    );
    let binding = Command::new(env!("CARGO_BIN_EXE_swarm"))
        .args([
            "bind-agent",
            "--agent-id",
            agent["id"].as_str().unwrap(),
            "--node-id",
            target_node["id"].as_str().unwrap(),
            "--db",
            database.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(binding.success());
    let listed_agents = call_tool(
        &mut stdin,
        &mut stdout,
        20,
        "swarm_list_agents",
        json!({ "project_id": project["id"] }),
    );
    assert_eq!(listed_agents["items"][0]["node_id"], target_node["id"]);
    let jobs = call_tool(
        &mut stdin,
        &mut stdout,
        10,
        "swarm_list_jobs",
        json!({ "agent_id": agent["id"] }),
    );
    assert!(jobs["items"].is_array());
    let job = call_tool(
        &mut stdin,
        &mut stdout,
        11,
        "swarm_create_job",
        json!({ "agent_id": agent["id"] }),
    );
    call_tool(
        &mut stdin,
        &mut stdout,
        12,
        "swarm_assign_job",
        json!({ "job_id": job["id"], "agent_id": agent["id"] }),
    );
    call_tool(
        &mut stdin,
        &mut stdout,
        13,
        "swarm_start_job",
        json!({ "job_id": job["id"] }),
    );
    call_tool(
        &mut stdin,
        &mut stdout,
        14,
        "swarm_complete_job",
        json!({ "job_id": job["id"] }),
    );
    let failed_job = call_tool(
        &mut stdin,
        &mut stdout,
        15,
        "swarm_create_job",
        json!({ "agent_id": agent["id"] }),
    );
    call_tool(
        &mut stdin,
        &mut stdout,
        16,
        "swarm_fail_job",
        json!({ "job_id": failed_job["id"] }),
    );

    let messages = call_tool(
        &mut stdin,
        &mut stdout,
        17,
        "swarm_send_message",
        json!({
            "from_node_id": source_node["id"],
            "to_node_id": target_node["id"],
            "msg_type": "TASK",
            "payload": "Coordinate the integration test"
        }),
    );
    let received = call_tool(
        &mut stdin,
        &mut stdout,
        18,
        "swarm_receive_message",
        json!({ "to_node_id": target_node["id"] }),
    );
    assert_eq!(received["id"], messages["message_id"]);
    call_tool(
        &mut stdin,
        &mut stdout,
        19,
        "swarm_ack_message",
        json!({ "message_id": messages["message_id"] }),
    );

    let cross_database_message = call_tool(
        &mut stdin,
        &mut stdout,
        24,
        "swarm_send_message",
        json!({
            "from_node_id": source_node["id"],
            "to_node_id": lab_node.id,
            "msg_type": "TASK",
            "payload": "Read-only project analysis",
            "message_id": "msg-11111111-1111-4111-8111-111111111111"
        }),
    );
    let duplicate_cross_database_message = call_tool(
        &mut stdin,
        &mut stdout,
        25,
        "swarm_send_message",
        json!({
            "from_node_id": source_node["id"],
            "to_node_id": lab_node.id,
            "msg_type": "TASK",
            "payload": "Read-only project analysis",
            "message_id": "msg-11111111-1111-4111-8111-111111111111"
        }),
    );
    assert_eq!(duplicate_cross_database_message["duplicate"], true);

    drop(stdin);
    drop(stdout);
    assert!(child.wait().unwrap().success());

    let mut child = Command::new(env!("CARGO_BIN_EXE_swarm"))
        .args(["mcp", "--db", database.to_str().unwrap()])
        .env_remove("SWARM_RAGNO_CONFIG")
        .env("SWARM_LAB_DB_PATH", &lab_database)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    request(
        &mut stdin,
        &mut stdout,
        27,
        "initialize",
        json!({ "protocolVersion": "2025-06-18" }),
    );
    writeln!(
        stdin,
        "{}",
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
    )
    .unwrap();
    stdin.flush().unwrap();

    let cross_database_received = call_tool(
        &mut stdin,
        &mut stdout,
        28,
        "swarm_receive_message",
        json!({ "to_node_id": lab_node.id }),
    );
    assert_eq!(
        cross_database_received["id"],
        cross_database_message["message_id"]
    );
    call_tool(
        &mut stdin,
        &mut stdout,
        29,
        "swarm_ack_message",
        json!({ "message_id": cross_database_message["message_id"] }),
    );
    let duplicate_ack = call_tool(
        &mut stdin,
        &mut stdout,
        30,
        "swarm_ack_message",
        json!({ "message_id": cross_database_message["message_id"] }),
    );
    assert_eq!(duplicate_ack["duplicate"], true);
    assert_eq!(
        call_tool(
            &mut stdin,
            &mut stdout,
            31,
            "swarm_receive_message",
            json!({ "to_node_id": lab_node.id }),
        )["value"],
        Value::Null
    );

    drop(stdin);
    drop(stdout);
    let status = child.wait().unwrap();
    assert!(status.success());

    let _ = std::fs::remove_file(database);
    let _ = std::fs::remove_file(lab_database);
}
