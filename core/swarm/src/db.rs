use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use std::path::Path;

/// Gestore database SQLite
#[derive(Clone)]
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    /// Crea pool di connessioni SQLite
    pub async fn new(db_path: &Path) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .create_if_missing(true)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await?;

        Ok(Self { pool })
    }

    /// Crea pool in-memory per test
    pub async fn in_memory() -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::new()
            .filename(":memory:")
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;

        Ok(Self { pool })
    }

    /// Restituisce reference al pool
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Inizializza schema database
    pub async fn init_schema(&self) -> Result<(), sqlx::Error> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS nodes (
                id TEXT PRIMARY KEY,
                role TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS agents (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                role TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(project_id) REFERENCES projects(id)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS agent_node_bindings (
                agent_id TEXT PRIMARY KEY NOT NULL,
                node_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(agent_id) REFERENCES agents(id),
                FOREIGN KEY(node_id) REFERENCES nodes(id)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                from_node_id TEXT NOT NULL,
                to_node_id TEXT NOT NULL,
                msg_type TEXT NOT NULL,
                payload TEXT,
                created_at TEXT NOT NULL,
                acked_at TEXT,
                status TEXT NOT NULL,
                FOREIGN KEY(from_node_id) REFERENCES nodes(id),
                FOREIGN KEY(to_node_id) REFERENCES nodes(id)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS message_outbox (
                message_id TEXT PRIMARY KEY,
                from_node_id TEXT NOT NULL,
                from_database TEXT NOT NULL,
                to_node_id TEXT NOT NULL,
                to_database TEXT NOT NULL,
                msg_type TEXT NOT NULL CHECK(msg_type IN ('TASK', 'STATUS', 'RESULT', 'ERROR')),
                payload TEXT CHECK(payload IS NULL OR length(payload) <= 16384),
                created_at TEXT NOT NULL,
                status TEXT NOT NULL CHECK(status IN ('sent', 'acked')),
                delivered_at TEXT NOT NULL,
                acked_at TEXT
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS message_inbox (
                message_id TEXT PRIMARY KEY,
                from_node_id TEXT NOT NULL,
                from_database TEXT NOT NULL,
                to_node_id TEXT NOT NULL,
                to_database TEXT NOT NULL,
                msg_type TEXT NOT NULL CHECK(msg_type IN ('TASK', 'STATUS', 'RESULT', 'ERROR')),
                payload TEXT CHECK(payload IS NULL OR length(payload) <= 16384),
                created_at TEXT NOT NULL,
                status TEXT NOT NULL CHECK(status IN ('sent', 'acked')),
                acked_at TEXT,
                FOREIGN KEY(message_id) REFERENCES message_outbox(message_id)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE INDEX IF NOT EXISTS message_inbox_recipient_status_created
             ON message_inbox(to_node_id, status, created_at, message_id)",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                agent_id TEXT NOT NULL,
                state TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(agent_id) REFERENCES agents(id)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS ragno_dispatches (
                job_id TEXT PRIMARY KEY,
                agent_id TEXT NOT NULL,
                node_id TEXT NOT NULL,
                status TEXT NOT NULL,
                worker_id TEXT,
                worker_status TEXT,
                worker_error TEXT,
                revocation TEXT,
                started_at TEXT NOT NULL,
                completed_at TEXT,
                FOREIGN KEY(job_id) REFERENCES jobs(id),
                FOREIGN KEY(agent_id) REFERENCES agents(id),
                FOREIGN KEY(node_id) REFERENCES nodes(id)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS lab_dispatches (
                job_id TEXT PRIMARY KEY,
                agent_id TEXT NOT NULL,
                node_id TEXT NOT NULL,
                payload_sha256 TEXT NOT NULL,
                status TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                FOREIGN KEY(job_id) REFERENCES jobs(id),
                FOREIGN KEY(agent_id) REFERENCES agents(id),
                FOREIGN KEY(node_id) REFERENCES nodes(id)
            )",
        )
        .execute(&self.pool)
        .await?;

        self.ensure_job_results_schema().await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS audit_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp TEXT NOT NULL,
                from_node TEXT NOT NULL,
                to_node TEXT,
                event_type TEXT NOT NULL,
                message_id TEXT,
                details TEXT
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS locks (
                id TEXT PRIMARY KEY,
                owner_id TEXT NOT NULL,
                acquired_at TEXT NOT NULL,
                ttl_seconds INTEGER NOT NULL,
                released_at TEXT
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS credentials (
                id TEXT PRIMARY KEY,
                secret_hash TEXT NOT NULL,
                created_at TEXT NOT NULL,
                rotated_at TEXT,
                revoked_at TEXT,
                revocation_reason TEXT
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS proposals (
                id TEXT NOT NULL,
                revision INTEGER NOT NULL CHECK(revision > 0),
                fingerprint TEXT NOT NULL,
                content TEXT NOT NULL,
                state TEXT NOT NULL CHECK(state IN ('pending', 'approved', 'rejected', 'revision_requested')),
                created_at INTEGER NOT NULL,
                expires_at INTEGER,
                PRIMARY KEY(id, revision)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS proposal_decisions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                proposal_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                fingerprint TEXT NOT NULL,
                decision TEXT NOT NULL CHECK(decision IN ('approved', 'rejected', 'revision_requested')),
                operator TEXT NOT NULL,
                reason TEXT NOT NULL,
                decided_at INTEGER NOT NULL,
                expires_at INTEGER,
                UNIQUE(proposal_id, revision),
                FOREIGN KEY(proposal_id, revision) REFERENCES proposals(id, revision)
            )",
        )
        .execute(&self.pool)
        .await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS signed_proposal_decisions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                proposal_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                fingerprint TEXT NOT NULL,
                decision TEXT NOT NULL CHECK(decision IN ('approved', 'rejected', 'revision_requested')),
                operator TEXT NOT NULL,
                reason TEXT NOT NULL,
                decided_at INTEGER NOT NULL,
                expires_at INTEGER,
                environment TEXT NOT NULL,
                signature BLOB NOT NULL CHECK(length(signature) = 64),
                UNIQUE(proposal_id, revision),
                FOREIGN KEY(proposal_id, revision) REFERENCES proposals(id, revision)
            )",
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn ensure_job_results_schema(&self) -> Result<(), sqlx::Error> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS job_results (
                job_id TEXT PRIMARY KEY,
                executor TEXT NOT NULL CHECK(executor IN ('ragno_lab')),
                result_json TEXT NOT NULL CHECK(length(result_json) <= 65536),
                recorded_at TEXT NOT NULL,
                FOREIGN KEY(job_id) REFERENCES jobs(id)
            )",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Database;

    #[tokio::test]
    async fn additive_schema_migration_preserves_existing_records() {
        let db = Database::in_memory().await.unwrap();
        sqlx::query(
            "CREATE TABLE nodes (
                id TEXT PRIMARY KEY,
                role TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
        )
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL
            )",
        )
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE agents (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                role TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(project_id) REFERENCES projects(id)
            )",
        )
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query("INSERT INTO nodes VALUES ('node-1', 'RAGNO', '2026-01-01')")
            .execute(db.pool())
            .await
            .unwrap();
        sqlx::query("INSERT INTO projects VALUES ('project-1', 'legacy', '2026-01-01')")
            .execute(db.pool())
            .await
            .unwrap();
        sqlx::query("INSERT INTO agents VALUES ('agent-1', 'project-1', 'apache2', '2026-01-01')")
            .execute(db.pool())
            .await
            .unwrap();

        db.init_schema().await.unwrap();
        db.init_schema().await.unwrap();

        let preserved: (String, String, String) =
            sqlx::query_as("SELECT id, project_id, role FROM agents WHERE id = 'agent-1'")
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert_eq!(
            preserved,
            (
                "agent-1".to_string(),
                "project-1".to_string(),
                "apache2".to_string()
            )
        );
        let table_count: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM sqlite_master
             WHERE type = 'table' AND name = 'agent_node_bindings'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(table_count.0, 1);
        let proposal_tables: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
             AND name IN ('proposals', 'proposal_decisions', 'signed_proposal_decisions')",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(proposal_tables, 3);
    }
}
