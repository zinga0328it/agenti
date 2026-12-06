use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum MessageStatus {
    Pending,
    Sent,
    Acked,
    Failed,
    Duplicate,
}

impl std::fmt::Display for MessageStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::Sent => write!(f, "sent"),
            Self::Acked => write!(f, "acked"),
            Self::Failed => write!(f, "failed"),
            Self::Duplicate => write!(f, "duplicate"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub from_node_id: String,
    pub to_node_id: String,
    pub msg_type: String,
    pub payload: Option<String>,
    pub created_at: String,
    pub acked_at: Option<String>,
    pub status: String,
}

impl Message {
    pub fn new(from: String, to: String, msg_type: String, payload: Option<String>) -> Self {
        Self {
            id: format!("msg-{}", Uuid::new_v4()),
            from_node_id: from,
            to_node_id: to,
            msg_type,
            payload,
            created_at: Utc::now().to_rfc3339(),
            acked_at: None,
            status: MessageStatus::Pending.to_string(),
        }
    }
}

/// Broker per comunicazione tra agenti
pub struct Broker {
    db: Database,
}

impl Broker {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Invia messaggio (con deduplica)
    pub async fn send(&self, message: Message) -> Result<String, sqlx::Error> {
        for node_id in [&message.from_node_id, &message.to_node_id] {
            let node_exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM nodes WHERE id = ?")
                    .bind(node_id)
                    .fetch_optional(self.db.pool())
                    .await?;
            if node_exists.is_none() {
                return Err(sqlx::Error::RowNotFound);
            }
        }

        let result = sqlx::query(
            "INSERT OR IGNORE INTO messages (id, from_node_id, to_node_id, msg_type, payload, created_at, status)
             VALUES (?, ?, ?, ?, ?, ?, ?)"
        )
        .bind(&message.id)
        .bind(&message.from_node_id)
        .bind(&message.to_node_id)
        .bind(&message.msg_type)
        .bind(&message.payload)
        .bind(&message.created_at)
        .bind(MessageStatus::Sent.to_string())
        .execute(self.db.pool())
        .await?;

        if result.rows_affected() == 0 {
            Ok(format!("{}:duplicate", message.id))
        } else {
            Ok(message.id)
        }
    }

    /// Legge messaggio in sospeso per nodo destinatario
    pub async fn receive(&self, to_node_id: &str) -> Result<Option<Message>, sqlx::Error> {
        sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                String,
            ),
        >(
            "SELECT id, from_node_id, to_node_id, msg_type, payload, created_at, acked_at, status
             FROM messages WHERE to_node_id = ? AND status = ? ORDER BY created_at, id LIMIT 1",
        )
        .bind(to_node_id)
        .bind(MessageStatus::Sent.to_string())
        .fetch_optional(self.db.pool())
        .await
        .map(|opt| {
            opt.map(
                |(
                    id,
                    from_node_id,
                    to_node_id,
                    msg_type,
                    payload,
                    created_at,
                    acked_at,
                    status,
                )| {
                    Message {
                        id,
                        from_node_id,
                        to_node_id,
                        msg_type,
                        payload,
                        created_at,
                        acked_at,
                        status,
                    }
                },
            )
        })
    }

    /// ACK messaggio
    pub async fn ack(&self, message_id: &str) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result =
            sqlx::query("UPDATE messages SET status = ?, acked_at = ? WHERE id = ? AND status = ?")
                .bind(MessageStatus::Acked.to_string())
                .bind(&now)
                .bind(message_id)
                .bind(MessageStatus::Sent.to_string())
                .execute(self.db.pool())
                .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Marca messaggio come fallito
    pub async fn fail(&self, message_id: &str) -> Result<(), sqlx::Error> {
        let result =
            sqlx::query("UPDATE messages SET status = ? WHERE id = ? AND status IN (?, ?)")
                .bind(MessageStatus::Failed.to_string())
                .bind(message_id)
                .bind(MessageStatus::Pending.to_string())
                .bind(MessageStatus::Sent.to_string())
                .execute(self.db.pool())
                .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Elenca messaggi non processati
    pub async fn list_pending(&self, to_node_id: &str) -> Result<Vec<Message>, sqlx::Error> {
        sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                String,
            ),
        >(
            "SELECT id, from_node_id, to_node_id, msg_type, payload, created_at, acked_at, status
             FROM messages WHERE to_node_id = ? AND status IN (?, ?) ORDER BY created_at, id",
        )
        .bind(to_node_id)
        .bind(MessageStatus::Pending.to_string())
        .bind(MessageStatus::Sent.to_string())
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(
                    |(
                        id,
                        from_node_id,
                        to_node_id,
                        msg_type,
                        payload,
                        created_at,
                        acked_at,
                        status,
                    )| {
                        Message {
                            id,
                            from_node_id,
                            to_node_id,
                            msg_type,
                            payload,
                            created_at,
                            acked_at,
                            status,
                        }
                    },
                )
                .collect()
        })
    }
}
