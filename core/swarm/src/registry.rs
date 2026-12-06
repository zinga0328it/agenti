use crate::{Database, NodeRole};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub role: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub project_id: String,
    pub role: String,
    pub created_at: String,
    pub node_id: Option<String>,
}

/// Registro centralizzato di nodi, progetti e agenti
pub struct Registry {
    db: Database,
}

impl Registry {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Registra un nuovo nodo
    pub async fn register_node(&self, role: NodeRole) -> Result<Node, sqlx::Error> {
        let id = format!("{}-{}", role, Uuid::new_v4());
        let now = Utc::now().to_rfc3339();
        let role_str = role.to_string();

        sqlx::query("INSERT INTO nodes (id, role, created_at) VALUES (?, ?, ?)")
            .bind(&id)
            .bind(&role_str)
            .bind(&now)
            .execute(self.db.pool())
            .await?;

        Ok(Node {
            id,
            role: role_str,
            created_at: now,
        })
    }

    /// Recupera nodo per ID
    pub async fn get_node(&self, node_id: &str) -> Result<Option<Node>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT id, role, created_at FROM nodes WHERE id = ?",
        )
        .bind(node_id)
        .fetch_optional(self.db.pool())
        .await
        .map(|opt| {
            opt.map(|(id, role, created_at)| Node {
                id,
                role,
                created_at,
            })
        })
    }

    /// Elenca tutti i nodi
    pub async fn list_nodes(&self) -> Result<Vec<Node>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT id, role, created_at FROM nodes ORDER BY created_at",
        )
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(id, role, created_at)| Node {
                    id,
                    role,
                    created_at,
                })
                .collect()
        })
    }

    /// Crea nuovo progetto
    pub async fn create_project(&self, name: &str) -> Result<Project, sqlx::Error> {
        let id = format!("proj-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();

        sqlx::query("INSERT INTO projects (id, name, created_at) VALUES (?, ?, ?)")
            .bind(&id)
            .bind(name)
            .bind(&now)
            .execute(self.db.pool())
            .await?;

        Ok(Project {
            id,
            name: name.to_string(),
            created_at: now,
        })
    }

    /// Elenca progetti
    pub async fn list_projects(&self) -> Result<Vec<Project>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT id, name, created_at FROM projects ORDER BY created_at",
        )
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(id, name, created_at)| Project {
                    id,
                    name,
                    created_at,
                })
                .collect()
        })
    }

    /// Registra agente per progetto
    pub async fn register_agent(
        &self,
        project_id: &str,
        agent_role: &str,
    ) -> Result<Agent, sqlx::Error> {
        let id = format!("agent-{}", Uuid::new_v4());
        let now = Utc::now().to_rfc3339();

        sqlx::query("INSERT INTO agents (id, project_id, role, created_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(project_id)
            .bind(agent_role)
            .bind(&now)
            .execute(self.db.pool())
            .await?;

        Ok(Agent {
            id,
            project_id: project_id.to_string(),
            role: agent_role.to_string(),
            created_at: now,
            node_id: None,
        })
    }

    /// Associa esplicitamente un agente a un nodo e registra l'audit in
    /// un'unica transazione. Un agente già associato non può essere riassegnato.
    pub async fn bind_agent_to_node(
        &self,
        agent_id: &str,
        node_id: &str,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.db.pool().begin().await?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            "INSERT INTO agent_node_bindings (agent_id, node_id, created_at)
             VALUES (?, ?, ?)",
        )
        .bind(agent_id)
        .bind(node_id)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO audit_log
             (timestamp, from_node, to_node, event_type, message_id, details)
             VALUES (?, 'LOCAL_CLI', ?, 'AGENT_NODE_BOUND', NULL, ?)",
        )
        .bind(&now)
        .bind(node_id)
        .bind(format!("agent_id={agent_id}"))
        .execute(&mut *tx)
        .await?;

        tx.commit().await
    }

    /// Elenca agenti per progetto
    pub async fn list_agents(&self, project_id: &str) -> Result<Vec<Agent>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, String, Option<String>)>(
            "SELECT agents.id, agents.project_id, agents.role, agents.created_at,
                    agent_node_bindings.node_id
             FROM agents
             LEFT JOIN agent_node_bindings ON agent_node_bindings.agent_id = agents.id
             WHERE agents.project_id = ?",
        )
        .bind(project_id)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(id, project_id, role, created_at, node_id)| Agent {
                    id,
                    project_id,
                    role,
                    created_at,
                    node_id,
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Registry;
    use crate::{Database, NodeRole};

    #[tokio::test]
    async fn binding_rejects_duplicates_and_unknown_nodes() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db);
        let node = registry.register_node(NodeRole::Ragno).await.unwrap();
        let project = registry.create_project("test").await.unwrap();
        let agent = registry
            .register_agent(&project.id, "apache2")
            .await
            .unwrap();
        assert!(registry.list_agents(&project.id).await.unwrap()[0]
            .node_id
            .is_none());

        assert!(registry
            .bind_agent_to_node(&agent.id, "missing-node")
            .await
            .is_err());
        registry
            .bind_agent_to_node(&agent.id, &node.id)
            .await
            .unwrap();
        assert!(registry
            .bind_agent_to_node(&agent.id, &node.id)
            .await
            .is_err());
        let audit_count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM audit_log
             WHERE event_type = 'AGENT_NODE_BOUND' AND to_node = ?",
        )
        .bind(&node.id)
        .fetch_one(registry.db.pool())
        .await
        .unwrap();
        assert_eq!(audit_count.0, 1);

        let listed = registry.list_agents(&project.id).await.unwrap();
        assert_eq!(listed[0].node_id.as_deref(), Some(node.id.as_str()));
    }

    #[tokio::test]
    async fn binding_and_audit_are_atomic() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let registry = Registry::new(db.clone());
        let node = registry.register_node(NodeRole::Ragno).await.unwrap();
        let project = registry.create_project("test").await.unwrap();
        let agent = registry
            .register_agent(&project.id, "apache2")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TRIGGER reject_binding_audit
             BEFORE INSERT ON audit_log
             WHEN NEW.event_type = 'AGENT_NODE_BOUND'
             BEGIN
                 SELECT RAISE(ABORT, 'audit unavailable');
             END",
        )
        .execute(db.pool())
        .await
        .unwrap();

        assert!(registry
            .bind_agent_to_node(&agent.id, &node.id)
            .await
            .is_err());
        let binding_count: (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM agent_node_bindings WHERE agent_id = ?")
                .bind(&agent.id)
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert_eq!(binding_count.0, 0);
    }
}
