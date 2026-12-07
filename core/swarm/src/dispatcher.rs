use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum JobState {
    Pending,
    Assigned,
    Running,
    Done,
    Failed,
}

impl std::fmt::Display for JobState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::Assigned => write!(f, "assigned"),
            Self::Running => write!(f, "running"),
            Self::Done => write!(f, "done"),
            Self::Failed => write!(f, "failed"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub agent_id: String,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
}

impl Job {
    pub fn new(agent_id: String) -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            id: format!("job-{}", Uuid::new_v4()),
            agent_id,
            state: JobState::Pending.to_string(),
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

/// Dispatcher per distribuzione incarichi agli agenti
pub struct Dispatcher {
    db: Database,
}

impl Dispatcher {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Crea nuovo job
    pub async fn create_job(&self, agent_id: String) -> Result<Job, sqlx::Error> {
        let agent_exists: Option<(String,)> = sqlx::query_as("SELECT id FROM agents WHERE id = ?")
            .bind(&agent_id)
            .fetch_optional(self.db.pool())
            .await?;
        if agent_exists.is_none() {
            return Err(sqlx::Error::RowNotFound);
        }

        let job = Job::new(agent_id);

        sqlx::query(
            "INSERT INTO jobs (id, agent_id, state, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&job.id)
        .bind(&job.agent_id)
        .bind(&job.state)
        .bind(&job.created_at)
        .bind(&job.updated_at)
        .execute(self.db.pool())
        .await?;

        Ok(job)
    }

    /// Recupera job per ID
    pub async fn get_job(&self, job_id: &str) -> Result<Option<Job>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, String, String)>(
            "SELECT id, agent_id, state, created_at, updated_at FROM jobs WHERE id = ?",
        )
        .bind(job_id)
        .fetch_optional(self.db.pool())
        .await
        .map(|opt| {
            opt.map(|(id, agent_id, state, created_at, updated_at)| Job {
                id,
                agent_id,
                state,
                created_at,
                updated_at,
            })
        })
    }

    /// Assegna job ad agente (transizione: pending -> assigned)
    pub async fn assign_job(&self, job_id: &str, agent_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "UPDATE jobs SET state = ?, updated_at = ? WHERE id = ? AND agent_id = ? AND state = ? AND NOT EXISTS (
    SELECT 1 FROM lab_dispatches
    WHERE job_id=jobs.id
)",
        )
        .bind(JobState::Assigned.to_string())
        .bind(&now)
        .bind(job_id)
        .bind(agent_id)
        .bind(JobState::Pending.to_string())
        .execute(self.db.pool())
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Marca job come in esecuzione
    pub async fn start_job(&self, job_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "UPDATE jobs SET state = ?, updated_at = ? WHERE id = ? AND state = ? AND NOT EXISTS (
    SELECT 1 FROM lab_dispatches
    WHERE job_id=jobs.id
)",
        )
        .bind(JobState::Running.to_string())
        .bind(&now)
        .bind(job_id)
        .bind(JobState::Assigned.to_string())
        .execute(self.db.pool())
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Marca job come completato
    pub async fn complete_job(&self, job_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "UPDATE jobs SET state = ?, updated_at = ? WHERE id = ? AND state = ? AND NOT EXISTS (
    SELECT 1 FROM lab_dispatches
    WHERE job_id=jobs.id
)",
        )
        .bind(JobState::Done.to_string())
        .bind(&now)
        .bind(job_id)
        .bind(JobState::Running.to_string())
        .execute(self.db.pool())
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Marca job come fallito
    pub async fn fail_job(&self, job_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "UPDATE jobs SET state = ?, updated_at = ? WHERE id = ? AND state IN (?, ?, ?) AND NOT EXISTS (
    SELECT 1 FROM lab_dispatches
    WHERE job_id=jobs.id
)",
        )
        .bind(JobState::Failed.to_string())
        .bind(&now)
        .bind(job_id)
        .bind(JobState::Pending.to_string())
        .bind(JobState::Assigned.to_string())
        .bind(JobState::Running.to_string())
        .execute(self.db.pool())
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Elenca job per agente
    pub async fn list_jobs_for_agent(&self, agent_id: &str) -> Result<Vec<Job>, sqlx::Error> {
        let agent_exists: Option<(String,)> = sqlx::query_as("SELECT id FROM agents WHERE id = ?")
            .bind(agent_id)
            .fetch_optional(self.db.pool())
            .await?;
        if agent_exists.is_none() {
            return Err(sqlx::Error::RowNotFound);
        }

        sqlx::query_as::<_, (String, String, String, String, String)>(
            "SELECT id, agent_id, state, created_at, updated_at FROM jobs WHERE agent_id = ? ORDER BY created_at DESC"
        )
        .bind(agent_id)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(id, agent_id, state, created_at, updated_at)| Job {
                    id,
                    agent_id,
                    state,
                    created_at,
                    updated_at,
                })
                .collect()
        })
    }

    /// Elenca job in uno stato specifico
    pub async fn list_jobs_by_state(&self, state: &str) -> Result<Vec<Job>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, String, String)>(
            "SELECT id, agent_id, state, created_at, updated_at FROM jobs WHERE state = ? ORDER BY created_at"
        )
        .bind(state)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|(id, agent_id, state, created_at, updated_at)| Job {
                    id,
                    agent_id,
                    state,
                    created_at,
                    updated_at,
                })
                .collect()
        })
    }
}
