use crate::Database;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credential {
    pub id: String,
    pub secret_hash: String,
    pub created_at: String,
    pub rotated_at: Option<String>,
    pub revoked_at: Option<String>,
    pub revocation_reason: Option<String>,
}

impl Credential {
    pub fn new(secret_hash: String) -> Self {
        Self {
            id: format!("cred-{}", Uuid::new_v4()),
            secret_hash,
            created_at: Utc::now().to_rfc3339(),
            rotated_at: None,
            revoked_at: None,
            revocation_reason: None,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.revoked_at.is_none()
    }

    pub fn is_expired(&self) -> bool {
        self.revoked_at.is_some()
    }
}

/// Provider d'identità — interfaccia verso gestore ZINGA (futuro)
/// Attualmente stub, in futuro comunicherà con ZINGA per rotazione ogni 12 ore
pub struct IdentityProvider {
    db: Database,
}

impl IdentityProvider {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Crea nuova credenziale
    /// In futuro, coordinerà con ZINGA
    pub async fn create_credential(&self, secret_hash: String) -> Result<Credential, sqlx::Error> {
        let cred = Credential::new(secret_hash);

        sqlx::query(
            "INSERT INTO credentials (id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason)
             VALUES (?, ?, ?, ?, ?, ?)"
        )
        .bind(&cred.id)
        .bind(&cred.secret_hash)
        .bind(&cred.created_at)
        .bind(&cred.rotated_at)
        .bind(&cred.revoked_at)
        .bind(&cred.revocation_reason)
        .execute(self.db.pool())
        .await?;

        Ok(cred)
    }

    /// Recupera credenziale per ID
    pub async fn get_credential(&self, cred_id: &str) -> Result<Option<Credential>, sqlx::Error> {
        sqlx::query_as::<_, (String, String, String, Option<String>, Option<String>, Option<String>)>(
            "SELECT id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason FROM credentials WHERE id = ?"
        )
        .bind(cred_id)
        .fetch_optional(self.db.pool())
        .await
        .map(|opt| {
            opt.map(|(id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason)| {
                Credential {
                    id,
                    secret_hash,
                    created_at,
                    rotated_at,
                    revoked_at,
                    revocation_reason,
                }
            })
        })
    }

    /// Revoca credenziale
    pub async fn revoke_credential(
        &self,
        cred_id: &str,
        reason: String,
    ) -> Result<(), sqlx::Error> {
        let now = Utc::now().to_rfc3339();

        let result = sqlx::query(
            "UPDATE credentials SET revoked_at = ?, revocation_reason = ?
             WHERE id = ? AND revoked_at IS NULL",
        )
        .bind(&now)
        .bind(&reason)
        .bind(cred_id)
        .execute(self.db.pool())
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }

    /// Verifica se credenziale è valida (non revocata)
    pub async fn is_valid(&self, cred_id: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_as::<_, (Option<String>,)>("SELECT revoked_at FROM credentials WHERE id = ?")
            .bind(cred_id)
            .fetch_optional(self.db.pool())
            .await
            .map(|opt| {
                opt.map(|(revoked_at,)| revoked_at.is_none())
                    .unwrap_or(false)
            })
    }

    /// Ruota credenziale (simula rotazione ZINGA ogni 12 ore)
    /// La rotazione revoca la credenziale precedente e crea quella nuova
    pub async fn rotate_credential(&self, cred_id: &str) -> Result<Credential, sqlx::Error> {
        let now = Utc::now().to_rfc3339();
        let new_credential = Credential::new(format!("hash_rotated_{}", uuid::Uuid::new_v4()));
        let mut transaction = self.db.pool().begin().await?;

        let update = sqlx::query(
            "UPDATE credentials SET rotated_at = ?, revoked_at = ?, revocation_reason = ?
             WHERE id = ? AND revoked_at IS NULL",
        )
        .bind(&now)
        .bind(&now)
        .bind("rotated")
        .bind(cred_id)
        .execute(&mut *transaction)
        .await?;

        if update.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        sqlx::query(
            "INSERT INTO credentials (id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason)
             VALUES (?, ?, ?, ?, ?, ?)"
        )
        .bind(&new_credential.id)
        .bind(&new_credential.secret_hash)
        .bind(&new_credential.created_at)
        .bind(&new_credential.rotated_at)
        .bind(&new_credential.revoked_at)
        .bind(&new_credential.revocation_reason)
        .execute(&mut *transaction)
        .await?;

        transaction.commit().await?;
        Ok(new_credential)
    }

    /// Elenca credenziali valide (non revocate)
    pub async fn list_valid_credentials(&self) -> Result<Vec<Credential>, sqlx::Error> {
        sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            ),
        >(
            "SELECT id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason
             FROM credentials WHERE revoked_at IS NULL",
        )
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(
                    |(id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason)| {
                        Credential {
                            id,
                            secret_hash,
                            created_at,
                            rotated_at,
                            revoked_at,
                            revocation_reason,
                        }
                    },
                )
                .collect()
        })
    }

    /// Elenca credenziali revocate
    pub async fn list_revoked_credentials(&self) -> Result<Vec<Credential>, sqlx::Error> {
        sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            ),
        >(
            "SELECT id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason
             FROM credentials WHERE revoked_at IS NOT NULL",
        )
        .fetch_all(self.db.pool())
        .await
        .map(|rows| {
            rows.into_iter()
                .map(
                    |(id, secret_hash, created_at, rotated_at, revoked_at, revocation_reason)| {
                        Credential {
                            id,
                            secret_hash,
                            created_at,
                            rotated_at,
                            revoked_at,
                            revocation_reason,
                        }
                    },
                )
                .collect()
        })
    }
}
