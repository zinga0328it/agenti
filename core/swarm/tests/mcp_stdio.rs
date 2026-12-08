use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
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

#[test]
fn stdio_server_supports_mcp_and_swarm_job_lifecycle() {
    let database = std::env::temp_dir().join(format!("ale-swarm-{}.db", Uuid::new_v4()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_swarm"))
        .args(["mcp", "--db", database.to_str().unwrap()])
        .env_remove("SWARM_RAGNO_CONFIG")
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
    assert_eq!(tools.len(), 40);
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "aaa_swarm_list_specialists"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "aaa_swarm_plan_inventory"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "aaa_swarm_register_agents"));
    assert!(tools
        .iter()
        .any(|tool| tool["name"] == "aaa_swarm_execute_readonly_check"));
    assert!(tools
        .iter()
        .any(|t| t["name"] == "swarm_dispatch_ragno_lab"));
    assert!(tools.iter().any(|t| t["name"] == "ale_dev_write_file"));
    assert!(tools.iter().any(|t| t["name"] == "ale_dev_delegate"));
    assert!(!tools
        .iter()
        .any(|tool| tool["name"] == "swarm_bind_agent_to_node"));

    let nodes = call_tool(&mut stdin, &mut stdout, 3, "swarm_list_nodes", json!({}));
    assert!(nodes["items"].is_array());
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

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());

    let _ = std::fs::remove_file(database);
}
