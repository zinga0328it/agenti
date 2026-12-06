use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};

const MAX_AUDIT_PAGE_SIZE: i64 = 1000;

fn validate_limit(limit: i64) -> Result<(), sqlx::Error> {
    if !(1..=MAX_AUDIT_PAGE_SIZE).contains(&limit) {
        return Err(sqlx::Error::Protocol(format!(
            "audit limit must be between 1 and {MAX_AUDIT_PAGE_SIZE}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: i64,
    pub timestamp: String,
    pub from_node: String,
    pub to_node: Option<String>,
    pub event_type: String,
    pub message_id: Option<String>,
    pub details: Option<String>,
}

/// Registro audit per tracciare tutte le comunicazioni
pub struct Audit {
    db: Database,
}

impl Audit {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Registra evento di audit
    pub async fn log_event(
        &self,
        from_node: String,
        to_node: Option<String>,
        event_type: String,
        message_id: Option<String>,
        details: Option<String>,
    ) -> Result<i64, sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "INSERT INTO audit_log (timestamp, from_node, to_node, event_type, message_id, details)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&now)
        .bind(&from_node)
        .bind(&to_node)
        .bind(&event_type)
        .bind(&message_id)
        .bind(&details)
        .execute(self.db.pool())
        .await?;

        Ok(result.last_insert_rowid())
    }

    /// Registra invio messaggio
    pub async fn log_message_sent(
        &self,
        from_node: String,
        to_node: String,
        message_id: String,
    ) -> Result<i64, sqlx::Error> {
        self.log_event(
            from_node,
            Some(to_node),
            "MESSAGE_SENT".to_string(),
            Some(message_id),
            None,
        )
        .await
    }

    /// Registra ricezione messaggio
    pub async fn log_message_received(
        &self,
        from_node: String,
        to_node: String,
        message_id: String,
    ) -> Result<i64, sqlx::Error> {
        self.log_event(
            from_node,
            Some(to_node),
            "MESSAGE_RECEIVED".to_string(),
            Some(message_id),
            None,
        )
        .await
    }

    /// Registra ACK messaggio
    pub async fn log_message_acked(
        &self,
        from_node: String,
        message_id: String,
    ) -> Result<i64, sqlx::Error> {
        self.log_event(
            from_node,
            None,
            "MESSAGE_ACKED".to_string(),
            Some(message_id),
            None,
        )
        .await
    }

    /// Registra tentativo duplicato
    pub async fn log_duplicate_message(
        &self,
        from_node: String,
        message_id: String,
    ) -> Result<i64, sqlx::Error> {
        self.log_event(
            from_node,
            None,
            "DUPLICATE_MESSAGE".to_string(),
            Some(message_id),
            None,
        )
        .await
    }

    /// Registra revoca credenziale
    pub async fn log_credential_revoked(
        &self,
        node: String,
        credential_id: String,
        reason: String,
    ) -> Result<i64, sqlx::Error> {
        self.log_event(
            node,
            None,
            "CREDENTIAL_REVOKED".to_string(),
            None,
            Some(format!("cred_id: {}, reason: {}", credential_id, reason)),
        )
        .await
    }

    /// Recupera evento per ID
    pub async fn get_entry(&self, id: i64) -> Result<Option<AuditEntry>, sqlx::Error> {
        sqlx::query_as::<_, (i64, String, String, Option<String>, String, Option<String>, Option<String>)>(
            "SELECT id, timestamp, from_node, to_node, event_type, message_id, details FROM audit_log WHERE id = ?"
        )
        .bind(id)
        .fetch_optional(self.db.pool())
        .await
        .map(|opt| {
            opt.map(|(id, timestamp, from_node, to_node, event_type, message_id, details)| {
                AuditEntry {
                    id,
                    timestamp,
                    from_node,
                    to_node,
                    event_type,
                    message_id,
                    details,
                }
            })
        })
    }

    /// Elenca log per nodo mittente
    pub async fn list_by_from_node(
        &self,
        node: &str,
        limit: i64,
    ) -> Result<Vec<AuditEntry>, sqlx::Error> {
        validate_limit(limit)?;

        sqlx::query_as::<
            _,
            (
                i64,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
            ),
        >(
            "SELECT id, timestamp, from_node, to_node, event_type, message_id, details
             FROM audit_log WHERE from_node = ? ORDER BY timestamp DESC LIMIT ?",
        )
        .bind(node)
        .bind(limit)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(
                    |(id, timestamp, from_node, to_node, event_type, message_id, details)| {
                        AuditEntry {
                            id,
                            timestamp,
                            from_node,
                            to_node,
                            event_type,
                            message_id,
                            details,
                        }
                    },
                )
                .collect()
        })
    }

    /// Elenca log per tipo evento
    pub async fn list_by_event_type(
        &self,
        event_type: &str,
        limit: i64,
    ) -> Result<Vec<AuditEntry>, sqlx::Error> {
        validate_limit(limit)?;

        sqlx::query_as::<
            _,
            (
                i64,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
            ),
        >(
            "SELECT id, timestamp, from_node, to_node, event_type, message_id, details
             FROM audit_log WHERE event_type = ? ORDER BY timestamp DESC LIMIT ?",
        )
        .bind(event_type)
        .bind(limit)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(
                    |(id, timestamp, from_node, to_node, event_type, message_id, details)| {
                        AuditEntry {
                            id,
                            timestamp,
                            from_node,
                            to_node,
                            event_type,
                            message_id,
                            details,
                        }
                    },
                )
                .collect()
        })
    }

    /// Elenca ultimi N log
    pub async fn list_recent(&self, limit: i64) -> Result<Vec<AuditEntry>, sqlx::Error> {
        validate_limit(limit)?;

        sqlx::query_as::<
            _,
            (
                i64,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
            ),
        >(
            "SELECT id, timestamp, from_node, to_node, event_type, message_id, details
             FROM audit_log ORDER BY timestamp DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(
                    |(id, timestamp, from_node, to_node, event_type, message_id, details)| {
                        AuditEntry {
                            id,
                            timestamp,
                            from_node,
                            to_node,
                            event_type,
                            message_id,
                            details,
                        }
                    },
                )
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Audit;
    use crate::Database;

    #[tokio::test]
    async fn audit_queries_reject_unbounded_limits() {
        let db = Database::in_memory().await.unwrap();
        db.init_schema().await.unwrap();
        let audit = Audit::new(db);

        assert!(audit.list_recent(0).await.is_err());
        assert!(audit.list_recent(-1).await.is_err());
        assert!(audit.list_recent(1001).await.is_err());
        assert!(audit.list_recent(1000).await.is_ok());
    }
}
