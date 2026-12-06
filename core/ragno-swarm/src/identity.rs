//! Client per il contratto ZINGA v1 descritto da ALE; nessun successo offline.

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
    #[error("configurazione o richiesta non valida")]
    Invalid,
    #[error("richiesta rifiutata da ZINGA")]
    Rejected,
    #[error("ZINGA non disponibile")]
    Unavailable,
    #[error("timeout ZINGA")]
    Timeout,
    #[error("risposta ZINGA non valida")]
    Protocol,
    #[error("orologio o generatore casuale non disponibile")]
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    kind: String,
    name: String,
}

/// Il trasporto deve autenticare ZINGA e cifrare richiesta e risposta.
pub trait Transport {
    fn exchange<'a>(
        &'a self,
        frame: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Error>> + Send + 'a>>;
}

/// SSH non interattivo con pinning esplicito; non legge configurazione SSH utente.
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
            if !matches!(self.host.octets()[0], 2 | 3)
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
    Revoke {
        credential: &'a str,
        nonce: &'a str,
        signature: &'a str,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    credential: String,
    expires_at: i64,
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
        replacement: Option<Replacement>,
    },
    Rejected,
    Revoked,
}

struct Credential {
    bytes: Zeroizing<[u8; 32]>,
    expires_at: i64,
}

enum Authorization {
    Granted(Option<Credential>),
    Rejected,
}

pub struct Client<T> {
    transport: T,
    key: SigningKey,
    identity: Identity,
    credential: Option<Credential>,
    revocation_only: bool,
    timeout: Duration,
}

impl<T: Transport> Client<T> {
    /// La chiave applicativa e distinta da quella SSH e viene fornita dal chiamante.
    pub fn new(transport: T, key: SigningKey, timeout: Duration) -> Result<Self, Error> {
        if timeout.is_zero() {
            return Err(Error::Invalid);
        }
        Ok(Self {
            transport,
            key,
            identity: Identity {
                kind: "node".into(),
                name: "ragno".into(),
            },
            credential: None,
            revocation_only: false,
            timeout,
        })
    }

    async fn exchange(&self, request: &Request<'_>) -> Result<Response, Error> {
        let mut frame = Zeroizing::new(serde_json::to_vec(request).map_err(|_| Error::Invalid)?);
        frame.push(b'\n');
        if frame.len() > MAX_FRAME {
            return Err(Error::Invalid);
        }
        let response = Zeroizing::new(
            timeout(self.timeout, self.transport.exchange(&frame))
                .await
                .map_err(|_| Error::Timeout)??,
        );
        if response.len() > MAX_FRAME
            || response.last() != Some(&b'\n')
            || response[..response.len().saturating_sub(1)].contains(&b'\n')
        {
            return Err(Error::Protocol);
        }
        serde_json::from_slice(&response).map_err(|_| Error::Protocol)
    }

    pub async fn authenticate(&mut self) -> Result<(), Error> {
        self.credential = None;
        self.revocation_only = false;
        let (nonce, expires_at) = match self
            .exchange(&Request::Challenge {
                identity: &self.identity,
            })
            .await?
        {
            Response::Challenge {
                identity,
                nonce,
                expires_at,
            } if identity == self.identity => (nonce, expires_at),
            Response::Rejected => return Err(Error::Rejected),
            _ => return Err(Error::Protocol),
        };
        valid_expiry(expires_at, 300)?;
        let nonce_bytes = decode::<32>(&nonce)?;
        let mut message = b"identity-broker/challenge/v1\0".to_vec();
        append(&mut message, self.identity.kind.as_bytes())?;
        append(&mut message, self.identity.name.as_bytes())?;
        message.extend_from_slice(&nonce_bytes);
        message.extend_from_slice(&expires_at.to_be_bytes());
        let signature = hex::encode(self.key.sign(&message).to_bytes());
        let response = self
            .exchange(&Request::Authenticate {
                identity: &self.identity,
                nonce: &nonce,
                expires_at,
                signature: &signature,
            })
            .await?;
        match response {
            Response::Issued {
                credential,
                expires_at,
            } => {
                self.credential = Some(credential_from(credential, expires_at)?);
                Ok(())
            }
            Response::Rejected => Err(Error::Rejected),
            _ => Err(Error::Protocol),
        }
    }

    pub(crate) async fn authorize(&mut self, request: &[u8]) -> Result<(), Error> {
        if self.revocation_only {
            return Err(Error::Rejected);
        }
        let credential = self.credential.take().ok_or(Error::Rejected)?;
        let result = self.authorize_inner(&credential, request).await;
        match result {
            Ok(Authorization::Granted(replacement)) => {
                self.credential = Some(replacement.unwrap_or(credential));
                Ok(())
            }
            Ok(Authorization::Rejected) => {
                self.credential = Some(credential);
                self.revocation_only = true;
                Err(Error::Rejected)
            }
            Err(error) => Err(error),
        }
    }

    async fn authorize_inner(
        &self,
        credential: &Credential,
        request: &[u8],
    ) -> Result<Authorization, Error> {
        valid_expiry(credential.expires_at, LIFETIME)?;
        if request.len() > MAX_REQUEST {
            return Err(Error::Invalid);
        }
        let mut nonce = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::System)?;
        let mut message = b"identity-broker/request/v1\0".to_vec();
        message.extend_from_slice(&Sha256::digest(credential.bytes.as_ref()));
        message.extend_from_slice(&nonce);
        message.extend_from_slice(&Sha256::digest(request));
        let signature = hex::encode(self.key.sign(&message).to_bytes());
        let credential_hex = Zeroizing::new(hex::encode(credential.bytes.as_ref()));
        let nonce_hex = hex::encode(nonce);
        let request_hex = Zeroizing::new(hex::encode(request));
        match self
            .exchange(&Request::Authorize {
                credential: &credential_hex,
                nonce: &nonce_hex,
                request: &request_hex,
                signature: &signature,
            })
            .await?
        {
            Response::Authorized {
                identity,
                replacement,
            } if identity == self.identity => replacement
                .map(|r| credential_from(r.credential, r.expires_at))
                .transpose()
                .map(Authorization::Granted),
            Response::Rejected => Ok(Authorization::Rejected),
            _ => Err(Error::Protocol),
        }
    }

    /// Dopo un errore l'esito remoto e incerto; non ripetere automaticamente.
    pub async fn revoke(&mut self) -> Result<(), Error> {
        let credential = self.credential.take().ok_or(Error::Rejected)?;
        valid_expiry(credential.expires_at, LIFETIME)?;
        let request = canonical_request("zinga", "revoke_credential", b"", b"")?;
        let mut nonce = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| Error::System)?;
        let mut message = b"identity-broker/request/v1\0".to_vec();
        message.extend_from_slice(&Sha256::digest(credential.bytes.as_ref()));
        message.extend_from_slice(&nonce);
        message.extend_from_slice(&Sha256::digest(&request));
        let signature = hex::encode(self.key.sign(&message).to_bytes());
        let credential_hex = Zeroizing::new(hex::encode(credential.bytes.as_ref()));
        let nonce_hex = hex::encode(nonce);
        match self
            .exchange(&Request::Revoke {
                credential: &credential_hex,
                nonce: &nonce_hex,
                signature: &signature,
            })
            .await?
        {
            Response::Revoked => Ok(()),
            Response::Rejected => Err(Error::Rejected),
            _ => Err(Error::Protocol),
        }
    }
}

fn now() -> Result<i64, Error> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::System)?
        .as_secs();
    i64::try_from(seconds).map_err(|_| Error::System)
}

fn valid_expiry(expires_at: i64, maximum: i64) -> Result<(), Error> {
    let remaining = expires_at.checked_sub(now()?).ok_or(Error::Protocol)?;
    if remaining <= 0 || remaining > maximum {
        return Err(Error::Protocol);
    }
    Ok(())
}

fn decode<const N: usize>(value: &str) -> Result<[u8; N], Error> {
    let mut result = [0; N];
    hex::decode_to_slice(value, &mut result).map_err(|_| Error::Protocol)?;
    Ok(result)
}

fn credential_from(value: String, expires_at: i64) -> Result<Credential, Error> {
    let value = Zeroizing::new(value);
    valid_expiry(expires_at, LIFETIME)?;
    Ok(Credential {
        bytes: Zeroizing::new(decode(&value)?),
        expires_at,
    })
}

fn append(out: &mut Vec<u8>, value: &[u8]) -> Result<(), Error> {
    if value.len() > MAX_REQUEST || out.len() + 8 + value.len() > MAX_REQUEST {
        return Err(Error::Invalid);
    }
    out.extend_from_slice(&(value.len() as u64).to_be_bytes());
    out.extend_from_slice(value);
    Ok(())
}

pub(crate) fn canonical_request(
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
        append(&mut out, field)?;
    }
    Ok(out)
}
