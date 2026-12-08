//! Proposed, fail-closed ALE client for the ZINGA identity broker.

mod aaa_lab_permit;
mod lab_permit;
pub use aaa_lab_permit::AaaLabPermit;
pub use lab_permit::LabPermit;

use ed25519_dalek::{Signer, SigningKey};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{future::Future, net::Ipv6Addr, path::PathBuf, pin::Pin, time::Duration};
use thiserror::Error;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};
use zeroize::Zeroizing;

const MAX_FRAME: usize = 128 * 1024;
const MAX_REQUEST: usize = 32 * 1024;
const LIFETIME: i64 = 12 * 60 * 60;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid configuration or request")]
    Invalid,
    #[error("ZINGA rejected the request")]
    Rejected,
    #[error("ZINGA rejected the AAA permit request")]
    AaaPermitRejected,
    #[error("ZINGA-issued AAA permit failed local verification")]
    InvalidAaaPermit,
    #[error("ZINGA unavailable or disconnected")]
    Unavailable,
    #[error("ZINGA response timed out")]
    Timeout,
    #[error("invalid ZINGA response")]
    Protocol,
    #[error("system clock or randomness unavailable")]
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub kind: Kind,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Node,
    Agent,
}

impl Identity {
    fn valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.len() <= 64
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    fn kind_str(&self) -> &'static str {
        match self.kind {
            Kind::Node => "node",
            Kind::Agent => "agent",
        }
    }
}

/// Secret is kept in memory only, erased on drop and never included in Debug.
pub struct Credential {
    bytes: Zeroizing<[u8; 32]>,
    pub expires_at: i64,
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("secret", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Complete operation bytes: the receiver must execute exactly these fields and bytes.
pub fn canonical_request(
    recipient: &str,
    operation: &str,
    context: &[u8],
    payload: &[u8],
) -> Result<Vec<u8>, Error> {
    if recipient.is_empty() || operation.is_empty() {
        return Err(Error::Invalid);
    }
    let mut out = b"ale/request/v1\0".to_vec();
    for field in [recipient.as_bytes(), operation.as_bytes(), context, payload] {
        if field.len() > MAX_REQUEST || out.len() + 8 + field.len() > MAX_REQUEST {
            return Err(Error::Invalid);
        }
        out.extend_from_slice(&(field.len() as u64).to_be_bytes());
        out.extend_from_slice(field);
    }
    Ok(out)
}

/// Implementations must provide an authenticated encrypted channel to ZINGA.
pub trait Transport {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>>;
}

/// OpenSSH connection using a pinned host key and an explicitly provisioned key.
pub struct SshTransport {
    pub host: Ipv6Addr,
    pub port: u16,
    pub user: String,
    pub identity_file: PathBuf,
    pub known_hosts: PathBuf,
    pub timeout: Duration,
}

impl Transport for SshTransport {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>> {
        Box::pin(async move {
            if !(self.host.octets()[0] == 2 || self.host.octets()[0] == 3)
                || self.port == 0
                || self.user.is_empty()
                || !self
                    .user
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                || !self.identity_file.is_absolute()
                || !self.known_hosts.is_absolute()
                || self
                    .known_hosts
                    .to_str()
                    .is_none_or(|p| p.chars().any(char::is_whitespace))
                || self.timeout.is_zero()
                || frame.len() > MAX_FRAME
            {
                return Err(Error::Invalid);
            }
            timeout(self.timeout, async {
                let mut child = Command::new("ssh")
                    .arg("-F")
                    .arg("/dev/null")
                    .args([
                        "-T",
                        "-6",
                        "-o",
                        "BatchMode=yes",
                        "-o",
                        "IdentitiesOnly=yes",
                        "-o",
                        "IdentityAgent=none",
                        "-o",
                        "StrictHostKeyChecking=yes",
                        "-o",
                        "GlobalKnownHostsFile=/dev/null",
                        "-o",
                        "UpdateHostKeys=no",
                        "-o",
                        "PubkeyAcceptedAlgorithms=ssh-ed25519",
                        "-o",
                        "HostKeyAlgorithms=ssh-ed25519",
                        "-o",
                        "ForwardAgent=no",
                        "-o",
                        "ClearAllForwardings=yes",
                    ])
                    .arg("-o")
                    .arg(format!("UserKnownHostsFile={}", self.known_hosts.display()))
                    .arg("-i")
                    .arg(&self.identity_file)
                    .arg("-p")
                    .arg(self.port.to_string())
                    .arg("-l")
                    .arg(&self.user)
                    .arg(self.host.to_string())
                    .arg("zinga-identity-v1")
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .spawn()
                    .map_err(|_| Error::Unavailable)?;
                let mut stdin = child.stdin.take().ok_or(Error::Unavailable)?;
                stdin
                    .write_all(frame)
                    .await
                    .map_err(|_| Error::Unavailable)?;
                stdin.shutdown().await.map_err(|_| Error::Unavailable)?;
                drop(stdin);
                let stdout = child.stdout.take().ok_or(Error::Unavailable)?;
                let mut result = Vec::new();
                stdout
                    .take((MAX_FRAME + 1) as u64)
                    .read_to_end(&mut result)
                    .await
                    .map_err(|_| Error::Unavailable)?;
                if result.len() > MAX_FRAME {
                    return Err(Error::Protocol);
                }
                if !child
                    .wait()
                    .await
                    .map_err(|_| Error::Unavailable)?
                    .success()
                {
                    return Err(Error::Unavailable);
                }
                Ok(result)
            })
            .await
            .map_err(|_| Error::Timeout)?
        })
    }
}

#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request<'a> {
    Challenge {
        identity: &'a Identity,
    },
    Authenticate {
        identity: &'a Identity,
        nonce: &'a str,
        expires_at: i64,
        signature: &'a str,
    },
    Authorize {
        credential: &'a str,
        nonce: &'a str,
        request: &'a str,
        signature: &'a str,
    },
    LabPermit {
        credential: &'a str,
        nonce: &'a str,
        job: &'a str,
        signature: &'a str,
    },
    AaaLabPermit {
        credential: &'a str,
        nonce: &'a str,
        specialist: &'a str,
        operation: &'a str,
        payload: &'a str,
        signature: &'a str,
    },
    Revoke {
        credential: &'a str,
        nonce: &'a str,
        signature: &'a str,
    },
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
enum Response {
    Challenge {
        identity: Identity,
        nonce: String,
        expires_at: i64,
    },
    Issued {
        credential: String,
        expires_at: i64,
    },
    Authorized {
        identity: Identity,
        replacement: Option<Issued>,
    },
    Rejected,
    LabPermitIssued {
        identity: Identity,
        permit: LabPermit,
        replacement: Option<Issued>,
    },
    AaaLabPermitIssued {
        identity: Identity,
        permit: AaaLabPermit,
        replacement: Option<Issued>,
    },
    Revoked,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issued {
    credential: String,
    expires_at: i64,
}

fn time() -> Result<i64, Error> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::System)?
        .as_secs();
    i64::try_from(seconds).map_err(|_| Error::System)
}

fn decode<const N: usize>(value: &str) -> Result<[u8; N], Error> {
    let mut out = [0; N];
    hex::decode_to_slice(value, &mut out).map_err(|_| Error::Protocol)?;
    Ok(out)
}

fn issued(value: Issued) -> Result<Credential, Error> {
    let secret = Zeroizing::new(value.credential);
    let now = time()?;
    if value.expires_at <= now || value.expires_at > now + LIFETIME {
        return Err(Error::Protocol);
    }
    Ok(Credential {
        bytes: Zeroizing::new(decode(&secret)?),
        expires_at: value.expires_at,
    })
}

fn append(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

pub struct Client<T> {
    transport: T,
    identity: Identity,
    key: SigningKey,
    credential: Option<Credential>,
    timeout: Duration,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T, identity: Identity, key: SigningKey) -> Result<Self, Error> {
        if !identity.valid() {
            return Err(Error::Invalid);
        }
        Ok(Self {
            transport,
            identity,
            key,
            credential: None,
            timeout: Duration::from_secs(10),
        })
    }

    pub fn with_timeout(mut self, duration: Duration) -> Result<Self, Error> {
        if duration.is_zero() {
            return Err(Error::Invalid);
        }
        self.timeout = duration;
        Ok(self)
    }

    async fn exchange(&self, request: Request<'_>) -> Result<Response, Error> {
        let mut frame = Zeroizing::new(serde_json::to_vec(&request).map_err(|_| Error::Invalid)?);
        frame.push(b'\n');
        if frame.len() > MAX_FRAME {
            return Err(Error::Invalid);
        }
        let response = Zeroizing::new(
            timeout(self.timeout, self.transport.exchange(&frame))
                .await
                .map_err(|_| Error::Timeout)??,
        );
        if response.len() > MAX_FRAME || !response.ends_with(b"\n") {
            return Err(Error::Protocol);
        }
        serde_json::from_slice(&response).map_err(|_| Error::Protocol)
    }

    /// Authenticate afresh. Failure discards any previous credential.
    pub async fn authenticate(&mut self) -> Result<(), Error> {
        self.credential = None;
        let Response::Challenge {
            identity,
            nonce,
            expires_at,
        } = self
            .exchange(Request::Challenge {
                identity: &self.identity,
            })
            .await?
        else {
            return Err(Error::Rejected);
        };
        let now = time()?;
        if identity != self.identity || expires_at <= now || expires_at > now + 300 {
            return Err(Error::Protocol);
        }
        let nonce_bytes: [u8; 32] = decode(&nonce)?;
        let mut message = b"identity-broker/challenge/v1\0".to_vec();
        append(&mut message, identity.kind_str().as_bytes());
        append(&mut message, identity.name.as_bytes());
        message.extend_from_slice(&nonce_bytes);
        message.extend_from_slice(&expires_at.to_be_bytes());
        let signature = hex::encode(self.key.sign(&message).to_bytes());
        match self
            .exchange(Request::Authenticate {
                identity: &identity,
                nonce: &nonce,
                expires_at,
                signature: &signature,
            })
            .await?
        {
            Response::Issued {
                credential,
                expires_at,
            } => {
                self.credential = Some(issued(Issued {
                    credential,
                    expires_at,
                })?);
                Ok(())
            }
            Response::Rejected => Err(Error::Rejected),
            _ => Err(Error::Protocol),
        }
    }

    /// Every call is checked remotely; no cached grant survives disconnection or revocation.
    /// No automatic retry: a lost response may have consumed the nonce or rotated the secret.
    pub async fn authorize(&mut self, request: &[u8]) -> Result<(), Error> {
        if request.is_empty()
            || request.len() > MAX_REQUEST
            || request == canonical_request("zinga", "revoke_credential", b"", b"")?
        {
            return Err(Error::Invalid);
        }
        let credential = self.credential.take().ok_or(Error::Rejected)?;
        if credential.expires_at <= time()? {
            return Err(Error::Rejected);
        }
        let mut nonce = [0; 32];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::System)?;
        let mut message = b"identity-broker/request/v1\0".to_vec();
        message.extend_from_slice(&Sha256::digest(credential.bytes.as_ref()));
        message.extend_from_slice(&nonce);
        message.extend_from_slice(&Sha256::digest(request));
        let signature = hex::encode(self.key.sign(&message).to_bytes());
        let secret = Zeroizing::new(hex::encode(credential.bytes.as_ref()));
        let nonce = hex::encode(nonce);
        let request = hex::encode(request);
        match self
            .exchange(Request::Authorize {
                credential: &secret,
                nonce: &nonce,
                request: &request,
                signature: &signature,
            })
            .await?
        {
            Response::Authorized {
                identity,
                replacement,
            } if identity == self.identity => {
                self.credential = Some(match replacement {
                    Some(value) => issued(value)?,
                    None => credential,
                });
                Ok(())
            }
            Response::Rejected => Err(Error::Rejected),
            _ => Err(Error::Protocol),
        }
    }

    /// Ask ZINGA to revoke this credential. On error the remote outcome is unknown.
    pub async fn revoke(&mut self) -> Result<(), Error> {
        let credential = self.credential.take().ok_or(Error::Rejected)?;
        if credential.expires_at <= time()? {
            return Err(Error::Rejected);
        }
        let request = canonical_request("zinga", "revoke_credential", b"", b"")?;
        let mut nonce = [0; 32];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::System)?;
        let mut message = b"identity-broker/request/v1\0".to_vec();
        message.extend_from_slice(&Sha256::digest(credential.bytes.as_ref()));
        message.extend_from_slice(&nonce);
        message.extend_from_slice(&Sha256::digest(&request));
        let signature = hex::encode(self.key.sign(&message).to_bytes());
        let secret = Zeroizing::new(hex::encode(credential.bytes.as_ref()));
        let nonce = hex::encode(nonce);
        match self
            .exchange(Request::Revoke {
                credential: &secret,
                nonce: &nonce,
                signature: &signature,
            })
            .await?
        {
            Response::Revoked => Ok(()),
            Response::Rejected => Err(Error::Rejected),
            _ => Err(Error::Protocol),
        }
    }

    /// Discard locally; administrative revocation must be performed on ZINGA.
    pub fn forget(&mut self) {
        self.credential = None;
    }
}
