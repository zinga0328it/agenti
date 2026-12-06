use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lock {
    pub id: String,
    pub owner_id: String,
    pub acquired_at: String,
    pub ttl_seconds: i32,
    pub released_at: Option<String>,
}

impl Lock {
    pub fn new(owner_id: String, ttl_seconds: i32) -> Self {
        Self {
            id: format!("lock-{}", Uuid::new_v4()),
            owner_id,
            acquired_at: Utc::now().to_rfc3339(),
            ttl_seconds,
            released_at: None,
        }
    }

    pub fn is_expired(&self) -> bool {
        if self.released_at.is_some() {
            return true;
        }

        let Ok(acquired) = chrono::DateTime::parse_from_rfc3339(&self.acquired_at) else {
            return true;
        };
        let acquired = acquired.with_timezone(&chrono::Utc);

        let now = Utc::now();
        let elapsed = now.signed_duration_since(acquired);

        elapsed.num_seconds() >= i64::from(self.ttl_seconds)
    }
}

/// Gestore lock per prevenire conflitti e race condition
pub struct LockManager {
    db: Database,
}

impl LockManager {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Acquisisce lock
    pub async fn acquire(&self, owner_id: String, ttl_seconds: i32) -> Result<Lock, sqlx::Error> {
        if owner_id.trim().is_empty() {
            return Err(sqlx::Error::Protocol(
                "lock owner_id must not be empty".to_string(),
            ));
        }
        if ttl_seconds <= 0 {
            return Err(sqlx::Error::Protocol(
                "lock ttl_seconds must be positive".to_string(),
            ));
        }

        let lock = Lock::new(owner_id, ttl_seconds);

        sqlx::query(
            "INSERT INTO locks (id, owner_id, acquired_at, ttl_seconds, released_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&lock.id)
        .bind(&lock.owner_id)
        .bind(&lock.acquired_at)
        .bind(lock.ttl_seconds)
        .bind(&lock.released_at)
        .execute(self.db.pool())
        .await?;

        Ok(lock)
    }

    /// Verifica se lock è valido (non scaduto, non rilasciato)
    pub async fn is_valid(&self, lock_id: &str) -> Result<bool, sqlx::Error> {
        let lock = sqlx::query_as::<_, (String, String, String, i32, Option<String>)>(
            "SELECT id, owner_id, acquired_at, ttl_seconds, released_at FROM locks WHERE id = ?",
        )
        .bind(lock_id)
        .fetch_optional(self.db.pool())
        .await?;

        Ok(lock
            .map(|(_, _, acquired_at, ttl_seconds, released_at)| {
                if released_at.is_some() {
                    return false;
                }

                let lock = Lock {
                    id: String::new(),
                    owner_id: String::new(),
                    acquired_at,
                    ttl_seconds,
                    released_at,
                };
                !lock.is_expired()
            })
            .unwrap_or(false))
    }

    /// Rilascia lock
    pub async fn release(&self, lock_id: &str, owner_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "UPDATE locks SET released_at = ? WHERE id = ? AND owner_id = ? AND released_at IS NULL",
        )
            .bind(&now)
            .bind(lock_id)
            .bind(owner_id)
            .execute(self.db.pool())
            .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Forza rilascio lock (admin, es. dopo scadenza TTL)
    pub async fn force_release(&self, lock_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result =
            sqlx::query("UPDATE locks SET released_at = ? WHERE id = ? AND released_at IS NULL")
                .bind(&now)
                .bind(lock_id)
                .execute(self.db.pool())
                .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Recupera lock per ID
    pub async fn get_lock(&self, lock_id: &str) -> Result<Option<Lock>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, i32, Option<String>)>(
            "SELECT id, owner_id, acquired_at, ttl_seconds, released_at FROM locks WHERE id = ?",
        )
        .bind(lock_id)
        .fetch_optional(self.db.pool())
        .await
        .map(|opt| {
            opt.map(
                |(id, owner_id, acquired_at, ttl_seconds, released_at)| Lock {
                    id,
                    owner_id,
                    acquired_at,
                    ttl_seconds,
                    released_at,
                },
            )
        })
    }

    /// Elenca lock attivi (non scaduti)
    pub async fn list_active_locks(&self) -> Result<Vec<Lock>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, i32, Option<String>)>(
            "SELECT id, owner_id, acquired_at, ttl_seconds, released_at FROM locks WHERE released_at IS NULL"
        )
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .filter_map(|(id, owner_id, acquired_at, ttl_seconds, released_at)| {
                    let lock = Lock {
                        id,
                        owner_id,
                        acquired_at,
                        ttl_seconds,
                        released_at,
                    };

                    if !lock.is_expired() {
                        Some(lock)
                    } else {
                        None
                    }
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Lock, LockManager};
    use crate::Database;

    #[test]
    fn malformed_lock_timestamp_is_expired() {
        let lock = Lock {
            id: "lock-1".to_string(),
            owner_id: "agent-1".to_string(),
            acquired_at: "invalid".to_string(),
            ttl_seconds: 60,
            released_at: None,
        };

        assert!(lock.is_expired());
    }

    #[tokio::test]
    async fn invalid_ttl_and_unauthorized_release_are_rejected() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let manager = LockManager::new(db);

        assert!(manager.acquire("agent-1".to_string(), 0).await.is_err());
        let lock = manager.acquire("agent-1".to_string(), 60).await.unwrap();
        assert!(manager.release(&lock.id, "agent-2").await.is_err());
        manager.release(&lock.id, "agent-1").await.unwrap();
        assert!(manager.release(&lock.id, "agent-1").await.is_err());
    }
}
