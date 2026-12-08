//! Local identity broker. The embedding process is the administrative trust boundary.
//! No network transport, enrollment authorization, or secure key storage is provided.

pub mod aaa_lab_permit;

pub use aaa_lab_permit::AaaLabPermit;

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use rand::{rngs::OsRng, RngCore};
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use zeroize::Zeroizing;

const LIFETIME: i64 = 12 * 60 * 60;
const ROTATE_BEFORE: i64 = 60 * 60;
const CHALLENGE_LIFETIME: i64 = 5 * 60;
const GLOBAL_LIMIT: i64 = 120;
const NODE_LIMIT: i64 = 30;
const RATE_WINDOW: i64 = 60;
const BLOCK_TIME: i64 = 60;
const MAX_DB_PAGES: i64 = 16_384;
const AUDIT_LIMIT: i64 = 1_024;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid identity or public key")]
    InvalidIdentity,
    #[error("authentication rejected")]
    Rejected,
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("system clock is before the Unix epoch or out of range")]
    Clock,
    #[error("operating system randomness unavailable")]
    Randomness,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Node,
    Agent,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Agent => "agent",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub kind: Kind,
    pub name: String,
}

impl Identity {
    pub fn new(kind: Kind, name: &str) -> Result<Self, Error> {
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(Error::InvalidIdentity);
        }
        Ok(Self {
            kind,
            name: name.to_owned(),
        })
    }

    fn validate(&self) -> Result<(), Error> {
        Self::new(self.kind, &self.name).map(|_| ())
    }
}

/// A bearer secret. Never log or persist the bytes; transmit only over a secure channel.
pub struct Credential(Zeroizing<[u8; 32]>);

impl Credential {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential([REDACTED])")
    }
}

#[derive(Debug)]
pub struct IssuedCredential {
    pub credential: Credential,
    pub expires_at: i64,
}

#[derive(Clone, Debug)]
pub struct Challenge {
    pub identity: Identity,
    pub nonce: [u8; 32],
    pub expires_at: i64,
}

/// Signed bytes for enrollment authentication; domain separation prevents cross-protocol reuse.
pub fn challenge_message(challenge: &Challenge) -> Vec<u8> {
    let mut message = b"identity-broker/challenge/v1\0".to_vec();
    append(&mut message, challenge.identity.kind.as_str().as_bytes());
    append(&mut message, challenge.identity.name.as_bytes());
    message.extend_from_slice(&challenge.nonce);
    message.extend_from_slice(&challenge.expires_at.to_be_bytes());
    message
}

/// Bind the signature to the credential, unique nonce, and complete canonical ALE request.
pub fn request_message(credential: &Credential, nonce: &[u8; 32], request: &[u8]) -> Vec<u8> {
    let mut message = b"identity-broker/request/v1\0".to_vec();
    message.extend_from_slice(&Sha256::digest(credential.as_bytes()));
    message.extend_from_slice(nonce);
    message.extend_from_slice(&Sha256::digest(request));
    message
}

fn append(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u64).to_be_bytes());
    out.extend_from_slice(value);
}

fn now() -> Result<i64, Error> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Clock)?
        .as_secs();
    i64::try_from(seconds).map_err(|_| Error::Clock)
}

fn random_bytes() -> Result<[u8; 32], Error> {
    let mut bytes = [0; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| Error::Randomness)?;
    Ok(bytes)
}

fn audit(
    tx: &Transaction<'_>,
    time: i64,
    event: &str,
    identity: Option<&Identity>,
) -> Result<(), Error> {
    tx.execute(
        "INSERT INTO audit (at, event, kind, name) VALUES (?1, ?2, ?3, ?4)",
        params![
            time,
            event,
            identity.map(|i| i.kind.as_str()),
            identity.map(|i| i.name.as_str())
        ],
    )?;
    tx.execute(
        "DELETE FROM audit WHERE id <= (SELECT id FROM audit ORDER BY id DESC LIMIT 1 OFFSET ?1)",
        [AUDIT_LIMIT],
    )?;
    Ok(())
}

fn rate_limit(tx: &Transaction<'_>, scope: &str, time: i64, limit: i64) -> Result<bool, Error> {
    let row: Option<(i64, i64, i64)> = tx
        .query_row(
            "SELECT window_start, count, blocked_until FROM rate_limits WHERE scope=?1",
            [scope],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (start, count, blocked) = row.unwrap_or((time, 0, 0));
    if time < start {
        return Err(Error::Clock);
    }
    if time < blocked {
        return Ok(false);
    }
    let (start, count) = if time - start >= RATE_WINDOW || blocked != 0 {
        (time, 0)
    } else {
        (start, count)
    };
    let denied = count >= limit;
    let blocked_until = if denied {
        time.checked_add(BLOCK_TIME).ok_or(Error::Clock)?
    } else {
        0
    };
    tx.execute(
        "INSERT INTO rate_limits(scope, window_start, count, blocked_until) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(scope) DO UPDATE SET window_start=excluded.window_start,
             count=excluded.count, blocked_until=excluded.blocked_until",
        params![scope, start, count + i64::from(!denied), blocked_until],
    )?;
    if denied {
        audit(tx, time, "rate_blocked", None)?;
    }
    Ok(!denied)
}

fn node_rate_limit(tx: &Transaction<'_>, identity: &Identity, time: i64) -> Result<bool, Error> {
    if identity.kind != Kind::Node {
        return Ok(true);
    }
    rate_limit(tx, &format!("node:{}", identity.name), time, NODE_LIMIT)
}

fn issue(tx: &Transaction<'_>, identity: &Identity, time: i64) -> Result<IssuedCredential, Error> {
    let credential = Credential::from_bytes(random_bytes()?);
    let digest = Sha256::digest(credential.as_bytes());
    let expires_at = time.checked_add(LIFETIME).ok_or(Error::Clock)?;
    tx.execute(
        "INSERT INTO credentials (digest, kind, name, expires_at, revoked) VALUES (?1, ?2, ?3, ?4, 0)",
        params![digest.as_slice(), identity.kind.as_str(), identity.name, expires_at],
    )?;
    Ok(IssuedCredential {
        credential,
        expires_at,
    })
}

pub struct Broker {
    db: Connection,
}

impl Broker {
    /// Open a broker database in a directory protected by the embedding application.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, Error> {
        let db = Connection::open(path)?;
        Self::configure(&db)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS identities (
                 kind TEXT NOT NULL, name TEXT NOT NULL, public_key BLOB NOT NULL,
                 revoked INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(kind, name));
             CREATE TABLE IF NOT EXISTS challenges (
                 nonce BLOB PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL,
                 expires_at INTEGER NOT NULL,
                 FOREIGN KEY(kind, name) REFERENCES identities(kind, name));
             CREATE TABLE IF NOT EXISTS credentials (
                 digest BLOB PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL,
                 expires_at INTEGER NOT NULL, revoked INTEGER NOT NULL,
                 FOREIGN KEY(kind, name) REFERENCES identities(kind, name));
             CREATE TABLE IF NOT EXISTS used_nonces (
                 digest BLOB NOT NULL, nonce BLOB NOT NULL,
                 PRIMARY KEY(digest, nonce), FOREIGN KEY(digest) REFERENCES credentials(digest));
             CREATE TABLE IF NOT EXISTS aaa_permit_nonces (
                 nonce BLOB PRIMARY KEY, sender TEXT NOT NULL, recipient TEXT NOT NULL,
                 specialist TEXT NOT NULL, operation TEXT NOT NULL,
                 payload_sha256 BLOB NOT NULL, issued_at INTEGER NOT NULL,
                 expires_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS audit (
                 id INTEGER PRIMARY KEY, at INTEGER NOT NULL, event TEXT NOT NULL,
                 kind TEXT, name TEXT);
             CREATE TABLE IF NOT EXISTS rate_limits (
                 scope TEXT PRIMARY KEY, window_start INTEGER NOT NULL,
                 count INTEGER NOT NULL, blocked_until INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS challenges_expiry ON challenges(expires_at);
             CREATE INDEX IF NOT EXISTS credentials_expiry ON credentials(expires_at);",
        )?;
        Ok(Self { db })
    }

    /// Open an existing broker database without creating a database or schema.
    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self, Error> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::configure(&db)?;
        Ok(Self { db })
    }

    fn configure(db: &Connection) -> Result<(), Error> {
        db.busy_timeout(Duration::from_secs(2))?;
        let max_pages: i64 =
            db.query_row(&format!("PRAGMA max_page_count={MAX_DB_PAGES}"), [], |r| {
                r.get(0)
            })?;
        if max_pages > MAX_DB_PAGES {
            return Err(Error::Database(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
                None,
            )));
        }
        db.execute_batch("PRAGMA foreign_keys=ON;")?;
        Ok(())
    }

    /// Admission for one wire process, before reading untrusted input.
    pub fn admit_wire_request(&mut self) -> Result<(), Error> {
        self.admit_wire_at(now()?)
    }

    fn admit_wire_at(&mut self, time: i64) -> Result<(), Error> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let allowed = rate_limit(&tx, "global", time, GLOBAL_LIMIT)?;
        if allowed {
            tx.execute(
                "DELETE FROM challenges WHERE nonce IN
                 (SELECT nonce FROM challenges WHERE expires_at<=?1 LIMIT 128)",
                [time],
            )?;
            tx.execute(
                "DELETE FROM used_nonces WHERE digest IN
                 (SELECT digest FROM credentials WHERE expires_at<=?1 LIMIT 128)",
                [time],
            )?;
            tx.execute(
                "DELETE FROM credentials WHERE digest IN
                 (SELECT digest FROM credentials WHERE expires_at<=?1 LIMIT 128)",
                [time],
            )?;
        }
        tx.commit()?;
        if allowed {
            Ok(())
        } else {
            Err(Error::Rejected)
        }
    }

    /// Administrative operation: caller must authorize enrollment out of band.
    pub fn register(&mut self, identity: &Identity, public_key: [u8; 32]) -> Result<(), Error> {
        identity.validate()?;
        let key = VerifyingKey::from_bytes(&public_key).map_err(|_| Error::InvalidIdentity)?;
        if key.is_weak() {
            return Err(Error::InvalidIdentity);
        }
        let time = now()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO identities(kind, name, public_key) VALUES (?1, ?2, ?3)",
            params![identity.kind.as_str(), identity.name, public_key.as_slice()],
        )?;
        audit(&tx, time, "registered", Some(identity))?;
        tx.commit()?;
        Ok(())
    }

    pub fn challenge(&mut self, identity: &Identity) -> Result<Challenge, Error> {
        self.challenge_at(identity, now()?)
    }

    fn challenge_at(&mut self, identity: &Identity, time: i64) -> Result<Challenge, Error> {
        identity.validate()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM identities WHERE kind=?1 AND name=?2 AND revoked=0)",
            params![identity.kind.as_str(), identity.name],
            |r| r.get(0),
        )?;
        if !exists {
            audit(&tx, time, "challenge_rejected", None)?;
            tx.commit()?;
            return Err(Error::Rejected);
        }
        let challenge = Challenge {
            identity: identity.clone(),
            nonce: random_bytes()?,
            expires_at: time.checked_add(CHALLENGE_LIFETIME).ok_or(Error::Clock)?,
        };
        tx.execute(
            "INSERT INTO challenges(nonce, kind, name, expires_at) VALUES (?1, ?2, ?3, ?4)",
            params![
                challenge.nonce.as_slice(),
                identity.kind.as_str(),
                identity.name,
                challenge.expires_at
            ],
        )?;
        audit(&tx, time, "challenge_issued", None)?;
        tx.commit()?;
        Ok(challenge)
    }

    pub fn authenticate(
        &mut self,
        challenge: &Challenge,
        signature: &[u8; 64],
    ) -> Result<IssuedCredential, Error> {
        self.authenticate_at(challenge, signature, now()?)
    }

    fn authenticate_at(
        &mut self,
        challenge: &Challenge,
        signature: &[u8; 64],
        time: i64,
    ) -> Result<IssuedCredential, Error> {
        challenge.identity.validate()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let key: Option<Vec<u8>> = tx.query_row(
            "SELECT i.public_key FROM identities i JOIN challenges c ON c.kind=i.kind AND c.name=i.name
             WHERE c.nonce=?1 AND c.kind=?2 AND c.name=?3 AND c.expires_at=?4 AND c.expires_at>?5 AND i.revoked=0",
            params![challenge.nonce.as_slice(), challenge.identity.kind.as_str(), challenge.identity.name, challenge.expires_at, time],
            |r| r.get(0),
        ).optional()?;
        let valid = key
            .as_deref()
            .and_then(|k| <[u8; 32]>::try_from(k).ok())
            .and_then(|k| VerifyingKey::from_bytes(&k).ok())
            .is_some_and(|k| {
                k.verify_strict(
                    &challenge_message(challenge),
                    &Signature::from_bytes(signature),
                )
                .is_ok()
            });
        if !valid {
            audit(&tx, time, "authentication_rejected", None)?;
            tx.commit()?;
            return Err(Error::Rejected);
        }
        tx.execute(
            "DELETE FROM challenges WHERE nonce=?1",
            params![challenge.nonce.as_slice()],
        )?;
        if !node_rate_limit(&tx, &challenge.identity, time)? {
            tx.commit()?;
            return Err(Error::Rejected);
        }
        let issued = issue(&tx, &challenge.identity, time)?;
        audit(&tx, time, "authenticated", Some(&challenge.identity))?;
        tx.commit()?;
        Ok(issued)
    }

    /// ALE ingress: verify proof of possession and atomically consume a request nonce.
    /// The caller must pass the complete, canonical operation and payload as `request`.
    /// A returned replacement must be delivered securely; the old credential is revoked.
    pub fn authorize_request(
        &mut self,
        credential: &Credential,
        nonce: [u8; 32],
        request: &[u8],
        signature: &[u8; 64],
    ) -> Result<Authorization, Error> {
        self.authorize_at(credential, nonce, request, signature, now()?)
    }

    /// Authenticate and revoke only the presented credential in one serialized transaction.
    /// If this request rotates the credential, the replacement is revoked before commit too.
    pub fn revoke_authenticated_credential(
        &mut self,
        credential: &Credential,
        nonce: [u8; 32],
        signature: &[u8; 64],
    ) -> Result<Identity, Error> {
        self.revoke_authenticated_credential_at(credential, nonce, signature, now()?)
    }

    fn revoke_authenticated_credential_at(
        &mut self,
        credential: &Credential,
        nonce: [u8; 32],
        signature: &[u8; 64],
        time: i64,
    ) -> Result<Identity, Error> {
        let request = canonical_request("zinga", "revoke_credential", &[], &[]);
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let authorization = match authorize_tx(&tx, credential, nonce, &request, signature, time) {
            Ok(authorization) => authorization,
            Err(Error::Rejected) => {
                tx.commit()?;
                return Err(Error::Rejected);
            }
            Err(error) => return Err(error),
        };
        let target = authorization
            .replacement
            .as_ref()
            .map(|replacement| &replacement.credential)
            .unwrap_or(credential);
        let digest = Sha256::digest(target.as_bytes());
        let count = tx.execute(
            "UPDATE credentials SET revoked=1 WHERE digest=?1 AND revoked=0",
            params![digest.as_slice()],
        )?;
        if count != 1 {
            return Err(Error::Rejected);
        }
        audit(
            &tx,
            time,
            "credential_revoked",
            Some(&authorization.identity),
        )?;
        tx.commit()?;
        Ok(authorization.identity)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn audit_aaa_wire_event(&mut self, event: &str) -> Result<(), Error> {
        let time = now()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        audit(&tx, time, event, None)?;
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn authorize_aaa_lab_permit(
        &mut self,
        credential: &Credential,
        nonce: [u8; 32],
        specialist: &str,
        operation: &str,
        payload: &[u8],
        signature: &[u8; 64],
        signing_key: &SigningKey,
    ) -> Result<AaaLabAuthorization, Error> {
        self.authorize_aaa_lab_permit_at(
            credential,
            nonce,
            specialist,
            operation,
            payload,
            signature,
            signing_key,
            now()?,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn authorize_aaa_lab_permit_at(
        &mut self,
        credential: &Credential,
        nonce: [u8; 32],
        specialist: &str,
        operation: &str,
        payload: &[u8],
        signature: &[u8; 64],
        signing_key: &SigningKey,
        time: i64,
    ) -> Result<AaaLabAuthorization, Error> {
        let valid_scope = matches!(
            (specialist, operation),
            ("aaa-hardware", "hardware")
                | ("aaa-services", "services")
                | ("aaa-postgresql", "postgresql")
                | ("aaa-python", "python")
                | ("aaa-yggdrasil", "yggdrasil")
                | ("aaa-backup", "backup")
                | ("aaa-security", "security")
                | ("aaa-application", "application")
        );
        if !valid_scope || payload.is_empty() || payload.len() > 8192 {
            let tx = self
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            audit(&tx, time, "aaa_lab_permit_scope_rejected", None)?;
            tx.commit()?;
            return Err(Error::Rejected);
        }

        let request = canonical_request("aaa", "execute_aaa_check", specialist.as_bytes(), payload);
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let authorization = authorize_tx(&tx, credential, nonce, &request, signature, time)?;
        if authorization.identity.kind != Kind::Node || authorization.identity.name != "ale" {
            tx.rollback()?;
            return Err(Error::Rejected);
        }

        let permit_nonce = random_bytes()?;
        let permit_nonce_hex = hex::encode(permit_nonce);
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO aaa_permit_nonces(nonce,sender,recipient,specialist,operation,payload_sha256,issued_at,expires_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                permit_nonce.as_slice(),
                "node:ale",
                "aaa",
                specialist,
                operation,
                Sha256::digest(payload).as_slice(),
                time,
                time.checked_add(aaa_lab_permit::PERMIT_LIFETIME).ok_or(Error::Clock)?,
            ],
        )?;
        if inserted != 1 {
            tx.rollback()?;
            return Err(Error::Rejected);
        }
        let permit = aaa_lab_permit::sign_permit(
            signing_key,
            "node:ale",
            "aaa",
            specialist,
            operation,
            payload,
            permit_nonce,
            time,
        )
        .ok_or(Error::Rejected)?;
        if permit_nonce_hex.len() != 64 {
            tx.rollback()?;
            return Err(Error::Rejected);
        }
        audit(
            &tx,
            time,
            "aaa_lab_permit_issued",
            Some(&authorization.identity),
        )?;
        tx.commit()?;
        Ok(AaaLabAuthorization {
            identity: authorization.identity,
            permit,
            replacement: authorization.replacement,
        })
    }

    fn authorize_at(
        &mut self,
        credential: &Credential,
        nonce: [u8; 32],
        request: &[u8],
        signature: &[u8; 64],
        time: i64,
    ) -> Result<Authorization, Error> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = authorize_tx(&tx, credential, nonce, request, signature, time);
        if result.is_ok() || matches!(&result, Err(Error::Rejected)) {
            tx.commit()?;
        } else {
            tx.rollback()?;
        }
        result
    }

    /// Administrative operation; revocation takes effect on the next serialized check.
    pub fn revoke_identity(&mut self, identity: &Identity) -> Result<(), Error> {
        identity.validate()?;
        let time = now()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = tx.execute(
            "UPDATE identities SET revoked=1 WHERE kind=?1 AND name=?2 AND revoked=0",
            params![identity.kind.as_str(), identity.name],
        )?;
        if count == 0 {
            audit(&tx, time, "revocation_rejected", Some(identity))?;
            tx.commit()?;
            return Err(Error::Rejected);
        }
        tx.execute(
            "UPDATE credentials SET revoked=1 WHERE kind=?1 AND name=?2",
            params![identity.kind.as_str(), identity.name],
        )?;
        tx.execute(
            "DELETE FROM challenges WHERE kind=?1 AND name=?2",
            params![identity.kind.as_str(), identity.name],
        )?;
        audit(&tx, time, "identity_revoked", Some(identity))?;
        tx.commit()?;
        Ok(())
    }

    /// Administrative operation, scoped to one credential.
    pub fn revoke_credential(&mut self, credential: &Credential) -> Result<(), Error> {
        let time = now()?;
        let digest = Sha256::digest(credential.as_bytes());
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = tx.execute(
            "UPDATE credentials SET revoked=1 WHERE digest=?1 AND revoked=0",
            params![digest.as_slice()],
        )?;
        audit(
            &tx,
            time,
            if count == 0 {
                "revocation_rejected"
            } else {
                "credential_revoked"
            },
            None,
        )?;
        tx.commit()?;
        if count == 0 {
            Err(Error::Rejected)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug)]
pub struct Authorization {
    pub identity: Identity,
    pub replacement: Option<IssuedCredential>,
}

#[derive(Debug)]
pub struct AaaLabAuthorization {
    pub identity: Identity,
    pub permit: AaaLabPermit,
    pub replacement: Option<IssuedCredential>,
}

fn canonical_request(recipient: &str, operation: &str, context: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut request = b"ale/request/v1\0".to_vec();
    append(&mut request, recipient.as_bytes());
    append(&mut request, operation.as_bytes());
    append(&mut request, context);
    append(&mut request, payload);
    request
}

fn authorize_tx(
    tx: &Transaction<'_>,
    credential: &Credential,
    nonce: [u8; 32],
    request: &[u8],
    signature: &[u8; 64],
    time: i64,
) -> Result<Authorization, Error> {
    let digest = Sha256::digest(credential.as_bytes());
    let row: Option<(String, String, Vec<u8>, i64)> = tx
        .query_row(
            "SELECT c.kind, c.name, i.public_key, c.expires_at FROM credentials c
             JOIN identities i ON i.kind=c.kind AND i.name=c.name
             WHERE c.digest=?1 AND c.revoked=0 AND c.expires_at>?2 AND i.revoked=0",
            params![digest.as_slice(), time],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let parsed = row.and_then(|(kind, name, key, expires)| {
        let kind = match kind.as_str() {
            "node" => Kind::Node,
            "agent" => Kind::Agent,
            _ => return None,
        };
        let key = VerifyingKey::from_bytes(&<[u8; 32]>::try_from(key.as_slice()).ok()?).ok()?;
        Some((Identity { kind, name }, key, expires))
    });
    let Some((identity, key, expires_at)) = parsed else {
        audit(tx, time, "request_rejected", None)?;
        return Err(Error::Rejected);
    };
    if key
        .verify_strict(
            &request_message(credential, &nonce, request),
            &Signature::from_bytes(signature),
        )
        .is_err()
    {
        audit(tx, time, "request_rejected", None)?;
        return Err(Error::Rejected);
    }
    let inserted = tx.execute(
        "INSERT OR IGNORE INTO used_nonces(digest, nonce) VALUES (?1, ?2)",
        params![digest.as_slice(), nonce.as_slice()],
    )?;
    if inserted == 0 {
        audit(tx, time, "replay_rejected", None)?;
        return Err(Error::Rejected);
    }
    if !node_rate_limit(tx, &identity, time)? {
        return Err(Error::Rejected);
    }
    let replacement = if expires_at - time <= ROTATE_BEFORE {
        tx.execute(
            "UPDATE credentials SET revoked=1 WHERE digest=?1",
            params![digest.as_slice()],
        )?;
        let replacement = issue(tx, &identity, time)?;
        audit(tx, time, "credential_rotated", Some(&identity))?;
        Some(replacement)
    } else {
        None
    };
    audit(tx, time, "request_authorized", Some(&identity))?;
    Ok(Authorization {
        identity,
        replacement,
    })
}

#[cfg(test)]
mod tests;
