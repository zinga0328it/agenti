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
        })
    }

    /// Elenca agenti per progetto
    pub async fn list_agents(&self, project_id: &str) -> Result<Vec<Agent>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT id, project_id, role, created_at FROM agents WHERE project_id = ?",
        )
        .bind(project_id)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(id, project_id, role, created_at)| Agent {
                    id,
                    project_id,
                    role,
                    created_at,
                })
                .collect()
        })
    }
}
