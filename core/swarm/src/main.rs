use std::path::{Path, PathBuf};
use swarm::broker::Message;
use swarm::{
    Audit, Broker, Database, Dispatcher, IdentityProvider, LockManager, NodeRole, RagnoConfig,
    RagnoDispatcher, Registry,
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

const AAA_MCP_SOCKET: &str = "/run/aaa-swarm-mcp.sock";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "mcp") {
        let db_path = match args.as_slice() {
            [_] => std::env::var("SWARM_DB_PATH").unwrap_or_else(|_| "./swarm.db".to_string()),
            [_, flag, path] if flag == "--db" => path.clone(),
            _ => return Err("usage: swarm mcp [--db PATH]".into()),
        };
        let db = Database::new(Path::new(&db_path)).await?;
        db.init_schema().await?;
        let ragno = match RagnoConfig::from_env()? {
            Some(config) => RagnoDispatcher::ssh(db.clone(), config)?,
            None => RagnoDispatcher::disabled(db.clone()),
        };
        return swarm::mcp::serve_stdio_with_ragno(db, ragno).await;
    }

    if args.first().is_some_and(|arg| arg == "bootstrap-aaa") {
        let db_path = match args.as_slice() {
            [_, flag, path] if flag == "--db" => PathBuf::from(path),
            _ => return Err("usage: swarm bootstrap-aaa --db PATH".into()),
        };
        let db = Database::new(&db_path).await?;
        db.init_schema().await?;
        let result = swarm::mcp::bootstrap_aaa(&db, Path::new("/var/lib/aaa-swarm/agents"))
            .await
            .map_err(std::io::Error::other)?;
        println!("{}", serde_json::to_string(&result)?);
        return Ok(());
    }

    if args.first().is_some_and(|arg| arg == "mcp-proxy") {
        if args.len() != 1 {
            return Err("usage: swarm mcp-proxy".into());
        }
        return mcp_proxy().await;
    }

    if args.first().is_some_and(|arg| arg == "bind-agent") {
        let (db_path, agent_id, node_id) =
            parse_binding_args(&args[1..]).map_err(|error| error.to_string())?;
        let db = Database::new(&db_path).await?;
        db.init_schema().await?;
        Registry::new(db)
            .bind_agent_to_node(&agent_id, &node_id)
            .await?;
        println!("Bound agent {agent_id} to node {node_id}.");
        return Ok(());
    }

    if !args.is_empty() {
        return Err(
            "usage: swarm [mcp [--db PATH] | bootstrap-aaa --db PATH | mcp-proxy | bind-agent --agent-id ID --node-id ID [--db PATH]]".into(),
        );
    }

    println!("=== ALE Swarm Switchboard - Simulazione ===\n");

    // Setup
    let db = Database::in_memory().await?;
    db.init_schema().await?;

    let registry = Registry::new(db.clone());
    let broker = Broker::new(db.clone());
    let dispatcher = Dispatcher::new(db.clone());
    let audit = Audit::new(db.clone());
    let lock_manager = LockManager::new(db.clone());
    let identity = IdentityProvider::new(db.clone());

    // Test 1: Registrazione nodi
    println!("--- Test 1: Registrazione Nodi ---");
    let ale_node = registry.register_node(NodeRole::Ale).await?;
    println!("ALE: {}", ale_node.id);

    let ragno_node = registry.register_node(NodeRole::Ragno).await?;
    println!("RAGNO: {}", ragno_node.id);

    let zinga_node = registry.register_node(NodeRole::Zinga).await?;
    println!("ZINGA: {}", zinga_node.id);

    let nodes = registry.list_nodes().await?;
    println!("Totale nodi: {}\n", nodes.len());

    // Test 2: Creazione progetti
    println!("--- Test 2: Creazione Progetti ---");
    let proj1 = registry.create_project("Hotel Roma").await?;
    println!("Progetto 1: {} ({})", proj1.name, proj1.id);

    let proj2 = registry.create_project("Hotel Milano").await?;
    println!("Progetto 2: {} ({})", proj2.name, proj2.id);

    let projects = registry.list_projects().await?;
    println!("Totale progetti: {}\n", projects.len());

    // Test 3: Registrazione agenti
    println!("--- Test 3: Registrazione Agenti ---");
    let agent1 = registry.register_agent(&proj1.id, "frontend").await?;
    println!("Agente 1 (progetto 1): {}", agent1.id);

    let agent2 = registry.register_agent(&proj1.id, "backend").await?;
    println!("Agente 2 (progetto 1): {}", agent2.id);

    let agent3 = registry.register_agent(&proj2.id, "database").await?;
    println!("Agente 3 (progetto 2): {}", agent3.id);

    let agents = registry.list_agents(&proj1.id).await?;
    println!("Agenti (progetto 1): {}\n", agents.len());

    // Test 4: Comunicazione broker (send/receive)
    println!("--- Test 4: Comunicazione Broker ---");
    let msg1 = Message::new(
        ale_node.id.clone(),
        ragno_node.id.clone(),
        "TASK".to_string(),
        Some("Build frontend".to_string()),
    );
    println!("Messaggio 1 ID: {}", msg1.id);

    let msg_id = broker.send(msg1).await?;
    println!("Inviato: {}", msg_id);

    // ACK
    broker.ack(&msg_id).await?;
    audit
        .log_message_acked(ale_node.id.clone(), msg_id.clone())
        .await?;
    println!("ACK confermato\n");

    // Test 5: Duplicazione e deduplica
    println!("--- Test 5: Deduplica Messaggi ---");
    let msg2 = Message::new(
        ale_node.id.clone(),
        zinga_node.id.clone(),
        "AUTHENTICATE".to_string(),
        Some("check_creds".to_string()),
    );
    let msg2_id = msg2.id.clone();

    let result1 = broker.send(msg2).await?;
    println!("Primo invio: {}", result1);

    // Prova invio duplicato
    let msg2_dup = Message {
        id: msg2_id.clone(),
        from_node_id: ale_node.id.clone(),
        to_node_id: zinga_node.id.clone(),
        msg_type: "AUTHENTICATE".to_string(),
        payload: Some("check_creds".to_string()),
        created_at: chrono::Utc::now().to_rfc3339(),
        acked_at: None,
        status: "sent".to_string(),
    };

    let result2 = broker.send(msg2_dup).await?;
    println!("Secondo invio (duplicato): {}", result2);
    println!("Deduplica rilevata: {}\n", result2.contains("duplicate"));

    // Test 6: Job dispatcher
    println!("--- Test 6: Job Dispatcher ---");
    let job1 = dispatcher.create_job(agent1.id.clone()).await?;
    println!("Job creato: {}", job1.id);

    dispatcher.assign_job(&job1.id, &agent1.id).await?;
    dispatcher.start_job(&job1.id).await?;
    dispatcher.complete_job(&job1.id).await?;

    let job_retrieved = dispatcher.get_job(&job1.id).await?;
    println!(
        "Job stato: {}",
        job_retrieved.map(|j| j.state).unwrap_or_default()
    );

    let agent1_jobs = dispatcher.list_jobs_for_agent(&agent1.id).await?;
    println!("Job per agente 1: {}\n", agent1_jobs.len());

    // Test 7: Lock manager
    println!("--- Test 7: Lock Manager ---");
    let lock1 = lock_manager.acquire(agent1.id.clone(), 60).await?;
    println!("Lock acquisito: {}", lock1.id);

    let is_valid = lock_manager.is_valid(&lock1.id).await?;
    println!("Lock valido: {}", is_valid);

    lock_manager.release(&lock1.id, &agent1.id).await?;
    let is_valid_after = lock_manager.is_valid(&lock1.id).await?;
    println!("Lock dopo rilascio: {}\n", is_valid_after);

    // Test 8: Identity e credenziali
    println!("--- Test 8: Identity Provider ---");
    let cred1 = identity
        .create_credential("hash_secret_1".to_string())
        .await?;
    println!("Credenziale creata: {}", cred1.id);
    println!("Valida: {}", cred1.is_valid());

    let rotated = identity.rotate_credential(&cred1.id).await?;
    println!("Credenziale ruotata: {}", rotated.id);

    identity
        .revoke_credential(&rotated.id, "expired".to_string())
        .await?;
    let revoked_cred = identity.get_credential(&rotated.id).await?;
    println!(
        "Credenziale revocata: {}",
        revoked_cred.map(|c| !c.is_valid()).unwrap_or(false)
    );

    let valid_creds = identity.list_valid_credentials().await?;
    println!("Credenziali valide: {}\n", valid_creds.len());

    // Test 9: Audit log
    println!("--- Test 9: Audit Log ---");
    let audit_entries = audit.list_recent(10).await?;
    println!("Ultimi event audit: {}", audit_entries.len());

    for entry in audit_entries.iter().take(5) {
        println!("  - {} @ {}", entry.event_type, entry.timestamp);
    }

    println!("\n=== Simulazione Completata ===");
    Ok(())
}

async fn mcp_proxy() -> Result<(), Box<dyn std::error::Error>> {
    let stream = tokio::net::UnixStream::connect(AAA_MCP_SOCKET).await?;
    relay_mcp_stream(tokio::io::stdin(), tokio::io::stdout(), stream).await?;
    Ok(())
}

async fn relay_mcp_stream<R, W, S>(
    mut input: R,
    mut output: W,
    stream: S,
) -> Result<(), std::io::Error>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut socket_reader, mut socket_writer) = tokio::io::split(stream);
    let input = async {
        tokio::io::copy(&mut input, &mut socket_writer).await?;
        socket_writer.shutdown().await
    };
    let output = async {
        tokio::io::copy(&mut socket_reader, &mut output).await?;
        output.flush().await
    };
    tokio::try_join!(input, output)?;
    Ok(())
}

fn parse_binding_args(args: &[String]) -> Result<(PathBuf, String, String), &'static str> {
    let mut db_path = std::env::var_os("SWARM_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("./swarm.db"));
    let mut db_was_set = false;
    let mut agent_id = None;
    let mut node_id = None;
    let mut index = 0;

    while index < args.len() {
        let value = args
            .get(index + 1)
            .ok_or("Every option requires a value.")?;
        match args[index].as_str() {
            "--db" if !db_was_set => {
                db_path = PathBuf::from(value);
                db_was_set = true;
            }
            "--agent-id" if agent_id.is_none() => agent_id = Some(value.clone()),
            "--node-id" if node_id.is_none() => node_id = Some(value.clone()),
            _ => return Err("Expected --agent-id, --node-id, and optional --db exactly once."),
        }
        index += 2;
    }

    let agent_id = agent_id.ok_or("Both --agent-id and --node-id are required.")?;
    let node_id = node_id.ok_or("Both --agent-id and --node-id are required.")?;
    if agent_id.trim().is_empty() || node_id.trim().is_empty() {
        return Err("Agent and node IDs must not be empty.");
    }
    Ok((db_path, agent_id, node_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn mcp_proxy_forwards_stdio_in_both_directions() {
        let (client, mut host) = tokio::io::duplex(1024);
        let (mut server, proxy_stream) = tokio::net::UnixStream::pair().unwrap();
        let (input, output) = tokio::io::split(client);
        let proxy = tokio::spawn(relay_mcp_stream(input, output, proxy_stream));

        let request = b"{\"jsonrpc\":\"2.0\",\"method\":\"ping\"}\n";
        host.write_all(request).await.unwrap();
        host.shutdown().await.unwrap();
        let mut received_request = vec![0; request.len()];
        server.read_exact(&mut received_request).await.unwrap();
        assert_eq!(received_request, request);

        let response = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n";
        server.write_all(response).await.unwrap();
        drop(server);
        let mut received_response = Vec::new();
        host.read_to_end(&mut received_response).await.unwrap();
        assert_eq!(received_response, response);
        proxy.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn test_agent_requires_existing_project() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let registry = Registry::new(db);

        assert!(registry
            .register_agent("missing-project", "frontend")
            .await
            .is_err());

        Ok(())
    }

    #[test]
    fn binding_cli_requires_both_ids_and_rejects_duplicate_options() {
        assert!(parse_binding_args(&[]).is_err());
        assert!(parse_binding_args(&["--agent-id".to_string(), "agent-1".to_string(),]).is_err());
        assert!(parse_binding_args(&[
            "--agent-id".to_string(),
            "agent-1".to_string(),
            "--agent-id".to_string(),
            "agent-2".to_string(),
            "--node-id".to_string(),
            "node-1".to_string(),
        ])
        .is_err());
    }

    #[tokio::test]
    async fn test_node_registration() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let registry = Registry::new(db);

        let node = registry.register_node(NodeRole::Ale).await?;
        assert!(!node.id.is_empty());
        assert_eq!(node.role, "ALE");

        Ok(())
    }

    #[tokio::test]
    async fn test_message_send_and_ack() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let registry = Registry::new(db.clone());
        let from = registry.register_node(NodeRole::Ale).await?;
        let to = registry.register_node(NodeRole::Ragno).await?;
        let broker = Broker::new(db.clone());

        let msg = Message::new(from.id, to.id, "TEST".to_string(), None);
        let msg_id = msg.id.clone();

        let result = broker.send(msg).await?;
        assert!(!result.is_empty());

        broker.ack(&msg_id).await?;
        Ok(())
    }

    #[tokio::test]
    async fn test_duplicate_message_detection() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let registry = Registry::new(db.clone());
        let from = registry.register_node(NodeRole::Ale).await?;
        let to = registry.register_node(NodeRole::Ragno).await?;
        let broker = Broker::new(db.clone());

        let msg = Message::new(from.id.clone(), to.id.clone(), "TEST".to_string(), None);
        let msg_id = msg.id.clone();

        let result1 = broker.send(msg.clone()).await?;
        assert_eq!(result1, msg_id);

        let msg_dup = Message {
            id: msg_id,
            from_node_id: from.id,
            to_node_id: to.id,
            msg_type: "TEST".to_string(),
            payload: None,
            created_at: msg.created_at,
            acked_at: None,
            status: "sent".to_string(),
        };

        let result2 = Broker::new(db).send(msg_dup).await?;
        assert!(result2.contains("duplicate"));

        Ok(())
    }

    #[tokio::test]
    async fn test_job_lifecycle() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let registry = Registry::new(db.clone());
        let project = registry.create_project("test").await?;
        let agent = registry.register_agent(&project.id, "test").await?;
        let dispatcher = Dispatcher::new(db);

        let job = dispatcher.create_job(agent.id.clone()).await?;
        assert_eq!(job.state, "pending");

        dispatcher.assign_job(&job.id, &agent.id).await?;
        dispatcher.start_job(&job.id).await?;
        let updated = dispatcher.get_job(&job.id).await?;
        assert_eq!(updated.map(|j| j.state).unwrap_or_default(), "running");

        dispatcher.complete_job(&job.id).await?;
        let final_job = dispatcher.get_job(&job.id).await?;
        assert_eq!(final_job.map(|j| j.state).unwrap_or_default(), "done");
        assert!(dispatcher.complete_job(&job.id).await.is_err());

        Ok(())
    }

    #[tokio::test]
    async fn test_broker_rejects_unknown_nodes_and_invalid_ack(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let broker = Broker::new(db.clone());

        let unknown = Message::new(
            "missing-sender".to_string(),
            "missing-recipient".to_string(),
            "TEST".to_string(),
            None,
        );
        assert!(broker.send(unknown).await.is_err());
        assert!(broker.ack("missing-message").await.is_err());

        Ok(())
    }

    #[tokio::test]
    async fn test_job_creation_requires_registered_agent() -> Result<(), Box<dyn std::error::Error>>
    {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let dispatcher = Dispatcher::new(db);
        assert!(dispatcher
            .create_job("missing-agent".to_string())
            .await
            .is_err());
        assert!(dispatcher
            .list_jobs_for_agent("missing-agent")
            .await
            .is_err());
        Ok(())
    }

    #[tokio::test]
    async fn test_credential_rotation() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let identity = IdentityProvider::new(db);

        let cred = identity
            .create_credential("original_hash".to_string())
            .await?;
        assert!(cred.is_valid());

        let rotated = identity.rotate_credential(&cred.id).await?;
        assert!(!rotated.id.is_empty());
        assert!(rotated.is_valid());
        assert!(!identity.is_valid(&cred.id).await?);
        assert!(identity.is_valid(&rotated.id).await?);

        assert!(identity
            .revoke_credential(&cred.id, "already rotated".to_string())
            .await
            .is_err());
        identity
            .revoke_credential(&rotated.id, "test revocation".to_string())
            .await?;
        assert!(!identity.is_valid(&rotated.id).await?);
        assert!(identity
            .revoke_credential(&rotated.id, "duplicate revocation".to_string())
            .await
            .is_err());
        assert!(identity
            .revoke_credential("missing-credential", "missing".to_string())
            .await
            .is_err());

        Ok(())
    }

    #[tokio::test]
    async fn test_lock_acquisition_and_release() -> Result<(), Box<dyn std::error::Error>> {
        let db = Database::in_memory().await?;
        db.init_schema().await?;
        let lock_mgr = LockManager::new(db);

        let lock = lock_mgr.acquire("agent-1".to_string(), 60).await?;
        let is_valid = lock_mgr.is_valid(&lock.id).await?;
        assert!(is_valid);

        lock_mgr.release(&lock.id, "agent-1").await?;
        let is_valid_after = lock_mgr.is_valid(&lock.id).await?;
        assert!(!is_valid_after);

        Ok(())
    }
}
